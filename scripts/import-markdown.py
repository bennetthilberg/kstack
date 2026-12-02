#!/usr/bin/env python3
# /// script
# dependencies = ["markdown-it-py==4.0.0", "mdit-py-plugins==0.5.0", "Pillow"]
# ///
"""Build an offline kstack article from Markdown with dollar-delimited TeX."""

import argparse
import hashlib
import json
import re
import subprocess
import tempfile
from pathlib import Path

from markdown_it import MarkdownIt
from markdown_it.tree import SyntaxTreeNode
from mdit_py_plugins.dollarmath import dollarmath_plugin
from PIL import Image, ImageOps

TEX_START = r"""
\documentclass{article}
\usepackage{amsmath,amssymb}
\pagestyle{empty}
\newbox\equationbox
\newcommand{\kstackformula}[1]{%
  \setbox\equationbox=\hbox{\fontsize{12}{14}\selectfont #1}%
  \typeout{KSTACK:\the\wd\equationbox,\the\ht\equationbox,\the\dp\equationbox}%
  \shipout\vbox{\offinterlineskip\kern 1pt\hbox{\kern 1pt\box\equationbox}}%
}
\begin{document}
\hoffset=-1in\voffset=-1in
"""

PIXELS_PER_POINT = 288 / 72.27
BASE_SIZE = 22 / 48
DISPLAY_WIDTH = 530


def typeset(formulas, scratch):
    if not formulas:
        return {}
    source = scratch / "equations.tex"
    lines = []
    for display, expression in formulas:
        mode = r"\displaystyle " if display else ""
        lines.append(r"\kstackformula{$" + mode + expression + "$}")
    source.write_text(TEX_START + "\n".join(lines) + "\n\\end{document}\n")
    subprocess.run(
        ["tectonic", "--untrusted", "--keep-logs", "--chatter", "minimal", source.name],
        cwd=scratch, check=True, timeout=180,
    )
    metrics = re.findall(
        r"^KSTACK:([\d.]+)pt,([\d.]+)pt,([\d.]+)pt$",
        (scratch / "equations.log").read_text(), re.MULTILINE,
    )
    if len(metrics) != len(formulas):
        raise ValueError("TeX did not return dimensions for every equation")
    max_width = max(float(width) for width, _, _ in metrics)
    max_height = max(float(height) + float(depth) for _, height, depth in metrics)
    if max_width > 600 or max_height > 780:
        raise ValueError("An equation is too large to render. Add line breaks to it.")
    subprocess.run(
        ["pdftoppm", "-gray", "-png", "-r", "288", "-W",
         str(round((max_width + 8) * PIXELS_PER_POINT)), "-H",
         str(round((max_height + 8) * PIXELS_PER_POINT)),
         "equations.pdf", "formula"],
        cwd=scratch, check=True, timeout=90,
    )
    pages = sorted(scratch.glob("formula-*.png"), key=lambda path: int(path.stem.split("-")[-1]))
    if len(pages) != len(formulas):
        raise ValueError("The number of rendered equations does not match the source")
    results = {}
    for formula, page, (_, ascent, _) in zip(formulas, pages, metrics, strict=True):
        with Image.open(page) as image:
            image = image.convert("L")
        box = ImageOps.invert(image).getbbox()
        if box is None:
            raise ValueError(f"TeX produced a blank equation: {formula[1]}")
        left, top, right, bottom = box
        top = max(0, top - 1)
        bitmap = image.crop((max(0, left - 1), top, right + 1, bottom + 1))
        baseline = round((1 + float(ascent)) * PIXELS_PER_POINT) - top
        results[formula] = (bitmap, baseline)
        page.unlink()
    return results


def wrap_display(expression):
    # Break only at top-level operators so fractions and annotations stay together.
    terms = []
    depth = 0
    previous = 0
    for token in re.finditer(r"\\[A-Za-z]+|\\.|[{}=+]", expression):
        operator = token.group()
        if operator == "{":
            depth += 1
        elif operator == "}":
            depth -= 1
        elif depth == 0 and operator in ("=", "+", r"\times"):
            if token.start() > previous:
                terms.append(expression[previous:token.start()].strip())
                previous = token.start()
    terms.append(expression[previous:].strip())
    if len(terms) == 1:
        return expression
    # Keep the first equality together where possible.
    if len(terms) > 2 and terms[1].startswith("="):
        terms[:2] = [" ".join(terms[:2])]
    return r"\begin{aligned}" + r"\\&\qquad ".join(["&" + terms[0], *terms[1:]]) + r"\end{aligned}"


def equation_assets(root, folder, article_id, scratch):
    occurrences = [(node.type == "math_block", node.content.strip())
                   for node in root.walk() if node.type in ("math_inline", "math_block")]
    formulas = list(dict.fromkeys(occurrences))
    rendered = typeset(formulas, scratch)
    wrapped = {key: (True, wrap_display(key[1])) for key in formulas
               if key[0] and rendered[key][0].width * BASE_SIZE > DISPLAY_WIDTH}
    if wrapped:
        expanded = typeset(list(dict.fromkeys(wrapped.values())), scratch)
        for key, alternate in wrapped.items():
            if expanded[alternate][0].width < rendered[key][0].width:
                rendered[key] = expanded[alternate]
    assets = {}
    for index, (key, (bitmap, baseline)) in enumerate(rendered.items()):
        name = f"math-{index:03}.png"
        bitmap.save(folder / name)
        assets[key] = dict(src=f"local:{article_id}/{name}", width=bitmap.width,
                           height=bitmap.height, baseline=max(0, baseline))
    print(f"Rendered {len(occurrences)} equations from {len(assets)} distinct formulas.")
    return assets


def span(text, **style):
    return dict(text=text, bold=False, italic=False, code=False, link=None,
                footnote=None) | style


def inline(node, assets, **style):
    if node.type in ("text", "code_inline"):
        return [span(node.content, **(style | {"code": True} if node.type == "code_inline" else style))]
    if node.type == "math_inline":
        expression = node.content.strip()
        return [span(expression, **style, equation=assets[False, expression])]
    if node.type in ("softbreak", "hardbreak"):
        return [span(" ", **style)]
    if node.type == "strong":
        style["bold"] = True
    elif node.type == "em":
        style["italic"] = True
    elif node.type == "link":
        style["link"] = node.attrs.get("href")
    elif node.type != "inline":
        raise ValueError(f"Unsupported inline Markdown: {node.type}")
    return [part for child in node.children for part in inline(child, assets, **style)]


def blocks(node, assets, depth=0):
    for child in node.children:
        kind = child.type
        if kind == "paragraph":
            yield {"Paragraph": inline(child.children[0], assets)}
        elif kind == "heading":
            yield {"Heading": [int(child.tag[1:]), inline(child.children[0], assets)]}
        elif kind == "hr":
            yield "Rule"
        elif kind == "math_block":
            math = assets[True, child.content.strip()]
            yield {"Image": dict(src=math["src"], width=max(1, round(math["width"] * BASE_SIZE)),
                                 height=max(1, round(math["height"] * BASE_SIZE)), caption=[], math=True)}
        elif kind in ("bullet_list", "ordered_list"):
            start = int(child.attrs.get("start", 1))
            for index, item in enumerate(child.children, start):
                marker = f"{index}." if kind == "ordered_list" else "•"
                for block in blocks(item, assets, depth + 1):
                    if "Paragraph" in block:
                        yield {"ListItem": dict(depth=depth, marker=marker, spans=block["Paragraph"])}
                        marker = ""
                    else:
                        yield block
        elif kind == "blockquote":
            for block in blocks(child, assets, depth):
                yield {"Quote": block["Paragraph"]} if "Paragraph" in block else block
        elif kind in ("fence", "code_block"):
            yield {"Code": child.content.rstrip("\n")}
        elif kind == "table":
            yield {"Table": [[inline(cell.children[0], assets) for cell in row.children]
                             for group in child.children for row in group.children]}
        else:
            raise ValueError(f"Unsupported block Markdown: {kind}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path, help="Directory to hold the new article folder")
    parser.add_argument("--title", required=True)
    parser.add_argument("--author", default="")
    args = parser.parse_args()

    data = args.source.read_bytes()
    source = data.decode("utf-8-sig")
    article_id = int.from_bytes(hashlib.sha256(data).digest()[:8], "big") | (1 << 63)
    args.output.mkdir(parents=True, exist_ok=True)
    dest = args.output / str(article_id)
    if dest.exists():
        parser.error(f"Article folder already exists: {dest}")
    markdown = MarkdownIt("commonmark").enable("table").use(dollarmath_plugin)
    root = SyntaxTreeNode(markdown.parse(source))
    with tempfile.TemporaryDirectory(prefix=".import-", dir=args.output) as work:
        work = Path(work)
        folder = work / "article"
        folder.mkdir()
        assets = equation_assets(root, folder, article_id, work)
        article = dict(id=article_id, title=args.title, subtitle="", publication="Local documents",
                       author=args.author, date="", url="", words=len(source.split()), cover=None,
                       blocks=list(blocks(root, assets)), footnotes={})
        (folder / "article.json").write_text(json.dumps(article, ensure_ascii=False))
        folder.rename(dest)
    print(dest)


if __name__ == "__main__":
    main()
