import { marked } from "marked";
import { escapeHtml } from "./html.ts";

const CODE = /(```[\s\S]*?```|~~~[\s\S]*?~~~|`[^`\n]*`)/;

/** Whether pasted text uses Markdown syntax or TeX math delimiters rather than plain prose. */
export function looksLikeMarkdown(text: string): boolean {
  return /^#{1,6} \S|^\s*[-*+] \S|^\s*\d+\. \S|^```|\]\(https?:|\*\*\S|^> |\$\$[\s\S]+?\$\$|\\\[[\s\S]+?\\\]|\\\([\s\S]+?\\\)|\\begin\{(equation|align|aligned|gather|cases)\*?\}/m.test(text);
}

// marked knows nothing of TeX, so math is lifted out before it can mangle the backslashes.
function liftMath(source: string): string {
  return source
    .split(CODE)
    .map((part, index) => {
      if (index % 2 === 1) return part;
      return part
        .replace(/\$\$([\s\S]+?)\$\$/g, (_, tex: string) => `\n\n<div class="math">${escapeHtml(tex.trim())}</div>\n\n`)
        .replace(/\\\[([\s\S]+?)\\\]/g, (_, tex: string) => `\n\n<div class="math">${escapeHtml(tex.trim())}</div>\n\n`)
        .replace(/(\\begin\{(equation|align|aligned|gather|multline|cases)\*?\}[\s\S]+?\\end\{\2\*?\})/g, (whole) => `\n\n<div class="math">${escapeHtml(whole.trim())}</div>\n\n`)
        .replace(/\\\(([^]*?)\\\)/g, (whole, tex: string) => (tex.includes("\n\n") ? whole : `<span class="math">${escapeHtml(tex.trim())}</span>`))
        .replace(/(?<![\\$\w])\$(?=\S)([^$\n]+?)(?<=\S)\$(?![\d\w])/g, (_, tex: string) => `<span class="math">${escapeHtml(tex)}</span>`);
    })
    .join("");
}

// Turns [^name] references and their definitions into the footnote markup kstack reads.
function liftFootnotes(source: string): { body: string; notes: string } {
  const definitions = new Map<string, string>();
  const kept: string[] = [];
  let current: string | null = null;
  let fenced = false;
  for (const line of source.split("\n")) {
    if (/^(```|~~~)/.test(line)) fenced = !fenced;
    const start = fenced ? null : line.match(/^\[\^([^\]\s]+)\]:\s?(.*)$/);
    if (start) {
      current = start[1];
      definitions.set(current, start[2]);
    } else if (current !== null && /^( {2,}|\t)\S/.test(line)) {
      definitions.set(current, `${definitions.get(current)}\n${line.trim()}`);
    } else if (current !== null && line.trim() === "") {
      definitions.set(current, `${definitions.get(current)}\n`);
    } else {
      current = null;
      kept.push(line);
    }
  }
  if (definitions.size === 0) return { body: source, notes: "" };

  const order: string[] = [];
  const body = kept
    .join("\n")
    .split(CODE)
    .map((part, index) => {
      if (index % 2 === 1) return part;
      return part.replace(/\[\^([^\]\s]+)\]/g, (whole, name: string) => {
        if (!definitions.has(name)) return whole;
        if (!order.includes(name)) order.push(name);
        const number = order.indexOf(name) + 1;
        return `<a class="footnote-anchor" href="#footnote-${number}">${number}</a>`;
      });
    })
    .join("");
  const notes = order
    .map((name, index) => {
      const content = marked.parse(liftMath((definitions.get(name) ?? "").trim()), { async: false, gfm: true });
      return `<div class="footnote"><a id="footnote-${index + 1}" class="footnote-number">${index + 1}</a><div class="footnote-content">${content}</div></div>`;
    })
    .join("\n");
  return { body, notes };
}

/** Markdown to the HTML the reader understands, including $math$ and [^footnotes]. */
export function markdownToHtml(source: string): string {
  const text = source.replace(/\r\n?/g, "\n").replace(/^---\n[\s\S]*?\n---\n/, "");
  const { body, notes } = liftFootnotes(text);
  const html = marked.parse(liftMath(body), { async: false, gfm: true });
  return notes ? `${html}\n${notes}` : html;
}
