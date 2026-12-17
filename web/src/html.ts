// HTML handling for the import pipeline. Two jobs:
//   reduce()   shrinks a fetched web page to its text-bearing markup before the model sees it.
//   sanitize() restricts formatted output to the tags kstack's reader understands.
// Both use the runtime's streaming HTMLRewriter, so large pages cost little CPU.

const STRUCTURE = new Set([
  "p", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "blockquote", "pre", "code",
  "em", "i", "strong", "b", "a", "img", "figure", "figcaption", "hr", "br",
  "table", "thead", "tbody", "tr", "th", "td", "sup", "sub",
]);

const DISCARD = new Set([
  "script", "style", "noscript", "iframe", "svg", "form", "button", "input", "select", "textarea",
  "template", "object", "embed", "link", "meta", "head", "title", "video", "audio", "canvas",
  "nav", "dialog", "footer", "aside", "math",
]);

const BLOCK_WRAPPERS = new Set([
  "div", "section", "article", "main", "header", "dd", "dt", "dl", "details", "summary", "center",
]);

// Classes that carry meaning for the Kindle reader's parser.
const CLASSES = new Set([
  "math", "latex-rendered", "latex-inline", "pullquote", "footnote", "footnote-content", "footnote-anchor", "footnote-number",
]);

const MATH_JUNK_CLASSES = new Set([
  "MathJax", "MathJax_Display", "MathJax_Preview", "MJX_Assistive_MathML", "katex-html",
]);

export type PageMeta = { title: string; author: string; site: string; published: string };

export type Reduced = { html: string; text: string; meta: PageMeta; articleWords: number };

export function decodeEntities(text: string): string {
  return text
    .replace(/&#x([0-9a-f]+);/gi, (_, hex) => safeCodePoint(parseInt(hex, 16)))
    .replace(/&#(\d+);/g, (_, dec) => safeCodePoint(parseInt(dec, 10)))
    .replace(/&nbsp;/g, " ")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&amp;/g, "&");
}

function safeCodePoint(code: number): string {
  return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
}

export function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** The readable text of an HTML fragment, for word counts and comparisons. */
export function textOf(html: string): string {
  // Include display-math expressions in text comparisons so formatting math never looks like dropped words.
  const expanded = html.replace(/<div class="latex-rendered" data-attrs="([^"]*)"><\/div>/g, (_, attrs: string) => {
    try {
      const expr = (JSON.parse(decodeEntities(attrs)) as { persistentExpression?: string }).persistentExpression ?? "";
      return ` ${expr} `;
    } catch {
      return " ";
    }
  });
  return decodeEntities(expanded.replace(/<[^>]*>/g, " ")).replace(/\s+/g, " ").trim();
}

export function countWords(text: string): number {
  return text ? text.split(/\s+/).filter(Boolean).length : 0;
}

function absolute(value: string | null, base: string | null): string | null {
  if (!value) return null;
  try {
    const url = base ? new URL(value.trim(), base) : new URL(value.trim());
    return url.protocol === "http:" || url.protocol === "https:" ? url.href : null;
  } catch {
    return null;
  }
}

function bestImage(element: Element): string | null {
  const candidates = ["data-src", "data-lazy-src", "data-original", "src"];
  for (const name of candidates) {
    const value = element.getAttribute(name);
    if (value && !value.startsWith("data:")) return value;
  }
  // Take the largest entry of a srcset.
  const srcset = element.getAttribute("srcset") ?? element.getAttribute("data-srcset");
  if (!srcset) return null;
  let best: string | null = null;
  let bestWidth = -1;
  for (const part of srcset.split(",")) {
    const [url, size] = part.trim().split(/\s+/);
    const width = size ? parseFloat(size) : 0;
    if (url && width > bestWidth) {
      best = url;
      bestWidth = width;
    }
  }
  return best;
}

function clearAttributes(element: Element, keep: Record<string, string | null>) {
  for (const [name] of [...element.attributes]) element.removeAttribute(name);
  for (const [name, value] of Object.entries(keep)) {
    if (value !== null) element.setAttribute(name, value);
  }
}

async function rewrite(html: string, rewriter: HTMLRewriter): Promise<string> {
  return rewriter.transform(new Response(html, { headers: { "content-type": "text/html; charset=utf-8" } })).text();
}

function extractTexAnnotation(fragment: string): string {
  const annotation = fragment.match(/<annotation\b[^>]*encoding=["']application\/x-tex["'][^>]*>([\s\S]*?)<\/annotation>/i);
  if (annotation) return decodeEntities(annotation[1]).trim();
  const alttext = fragment.match(/<math\b[^>]*alttext=["']([^"']+)["']/i);
  if (alttext) return decodeEntities(alttext[1]).trim();
  return "";
}

function extractSubstackTex(attrs: string): string {
  try {
    return ((JSON.parse(decodeEntities(attrs)) as { persistentExpression?: string }).persistentExpression ?? "").trim();
  } catch {
    return "";
  }
}

/**
 * Lift standard web math markup (KaTeX, MathJax, MediaWiki/MathML, Substack) into
 * simple <div class="math"> / <span class="math"> tags before HTMLRewriter strips
 * <script>, <math>, <svg>, aria-hidden, and data-* attributes.
 */
export function liftPageMath(page: string): string {
  return page
    // Substack display and inline LaTeX blocks (attribute-order independent)
    .replace(/<(div|span)\b([^>]*)>([\s\S]*?)<\/\1>/gi, (whole, tag: string, attrs: string) => {
      const isDisplay = /\bclass=["'][^"']*\blatex-rendered\b[^"']*["']/i.test(attrs);
      const isInline = !isDisplay && /\bclass=["'][^"']*\blatex-inline\b[^"']*["']/i.test(attrs);
      if (!isDisplay && !isInline) return whole;
      const data = attrs.match(/\bdata-attrs=["']([^"']*)["']/i)?.[1];
      const tex = data ? extractSubstackTex(data) : "";
      if (!tex) return whole;
      return isDisplay ? `<div class="math">${escapeHtml(tex)}</div>` : `<span class="math">${escapeHtml(tex)}</span>`;
    })
    // MathJax v2 <script type="math/tex">
    .replace(/<script\b[^>]*\btype=["']math\/tex([^"']*)["'][^>]*>([\s\S]*?)<\/script>/gi, (_, params: string, body: string) => {
      const tex = body.trim();
      if (!tex) return "";
      const display = /mode\s*=\s*display/i.test(params);
      return display ? `<div class="math">${escapeHtml(tex)}</div>` : `<span class="math">${escapeHtml(tex)}</span>`;
    })
    // KaTeX display wrappers (contains <math>...</math> inside .katex-mathml)
    .replace(/<span\b[^>]*\bclass=["'][^"']*\bkatex-display\b[^"']*["'][^>]*>[\s\S]*?<math\b[^>]*>[\s\S]*?<\/math>/gi, (whole) => {
      const tex = extractTexAnnotation(whole);
      return tex ? `<div class="math">${escapeHtml(tex)}</div>` : whole;
    })
    // MathJax v3/v4 containers
    .replace(/<mjx-container\b([^>]*)>([\s\S]*?)<\/mjx-container>/gi, (whole, attrs: string, inner: string) => {
      const tex = extractTexAnnotation(inner);
      if (!tex) return whole;
      const display = /\bdisplay\s*=\s*["']?true\b/i.test(attrs);
      return display ? `<div class="math">${escapeHtml(tex)}</div>` : `<span class="math">${escapeHtml(tex)}</span>`;
    })
    // Generic MathML with TeX annotation or alttext (KaTeX inline, Wikipedia, ArXiv, Pandoc)
    .replace(/<math\b([^>]*)>([\s\S]*?)<\/math>/gi, (whole, attrs: string, inner: string) => {
      const tex = extractTexAnnotation(`<math${attrs}>${inner}</math>`);
      if (!tex) return whole;
      const display = /\bdisplay\s*=\s*["']?block\b/i.test(attrs);
      return display ? `<div class="math">${escapeHtml(tex)}</div>` : `<span class="math">${escapeHtml(tex)}</span>`;
    });
}

/** Strip a fetched page down to content markup with absolute links, and read its metadata. */
export async function reduce(page: string, baseUrl: string): Promise<Reduced> {
  const prepared = liftPageMath(page);
  const meta: PageMeta = { title: "", author: "", site: "", published: "" };
  let titleText = "";
  let articleDepth = 0;
  let articleText = "";

  const rewriter = new HTMLRewriter()
    .on("meta", {
      element(element) {
        const key = (element.getAttribute("property") ?? element.getAttribute("name") ?? "").toLowerCase();
        const content = element.getAttribute("content") ?? "";
        if (!content) return;
        if (key === "og:title" || (key === "twitter:title" && !meta.title)) meta.title = content;
        else if (key === "author" || key === "article:author" || key === "parsely-author") meta.author ||= content;
        else if (key === "og:site_name") meta.site = content;
        else if (key === "article:published_time" || key === "date" || key === "parsely-pub-date") meta.published ||= content;
      },
    })
    .on("title", {
      text(chunk) {
        titleText += chunk.text;
        chunk.remove();
      },
    })
    .on("article", {
      element(element) {
        articleDepth += 1;
        element.onEndTag(() => {
          articleDepth -= 1;
        });
      },
    })
    .on("*", {
      element(element) {
        const tag = element.tagName.toLowerCase();
        if (tag === "head" || tag === "title") {
          // Their children are read by the handlers above, so unwrap instead of dropping.
          element.removeAndKeepContent();
          return;
        }
        const classList = (element.getAttribute("class") ?? "").split(/\s+/);
        if ((tag === "div" || tag === "span") && classList.includes("math")) {
          clearAttributes(element, { class: "math" });
          return;
        }
        if (
          DISCARD.has(tag)
          || element.getAttribute("aria-hidden") === "true"
          || element.hasAttribute("hidden")
          || classList.some((name) => MATH_JUNK_CLASSES.has(name))
        ) {
          element.remove();
          return;
        }
        if (tag === "img") {
          const src = absolute(bestImage(element), baseUrl);
          if (!src) {
            element.remove();
            return;
          }
          clearAttributes(element, { src, alt: element.getAttribute("alt") });
          return;
        }
        if (tag === "a") {
          clearAttributes(element, { href: absolute(element.getAttribute("href"), baseUrl) });
          return;
        }
        if (STRUCTURE.has(tag)) {
          clearAttributes(element, {});
          return;
        }
        if (BLOCK_WRAPPERS.has(tag)) element.after("\n");
        element.removeAndKeepContent();
      },
      text(chunk) {
        if (articleDepth > 0) articleText += chunk.text;
      },
    })
    .onDocument({
      comments(comment) {
        comment.remove();
      },
    });

  const output = (await rewrite(prepared, rewriter))
    .replace(/<!doctype[^>]*>/gi, "")
    .replace(/[ \t\r\f\v]+/g, " ")
    .replace(/\n\s*\n+/g, "\n")
    .trim();
  meta.title ||= decodeEntities(titleText).replace(/\s+/g, " ").trim();
  meta.title = decodeEntities(meta.title);
  meta.author = decodeEntities(meta.author);
  meta.site = decodeEntities(meta.site);
  return {
    html: output,
    text: textOf(output),
    meta,
    articleWords: countWords(decodeEntities(articleText).replace(/\s+/g, " ").trim()),
  };
}

function mathElement(tag: string, source: string): string {
  const expression = decodeEntities(source.replace(/<[^>]*>/g, "")).trim();
  if (!expression) return "";
  const attrs = escapeHtml(JSON.stringify({ persistentExpression: expression }));
  return tag === "div"
    ? `<div class="latex-rendered" data-attrs="${attrs}"></div>`
    : `<span class="latex-inline" data-attrs="${attrs}">${escapeHtml(expression)}</span>`;
}

/** Keep only the markup the Kindle reader renders. Safe to show in a browser. */
export async function sanitize(html: string): Promise<string> {
  // Normalize any incoming Substack/KaTeX/MathML math nodes into <div|span class="math"> first.
  const prepared = liftPageMath(html);
  const rewriter = new HTMLRewriter()
    .on("*", {
      element(element) {
        const tag = element.tagName.toLowerCase();
        if (DISCARD.has(tag) && tag !== "footer" && tag !== "aside") {
          element.remove();
          return;
        }
        const kept = (element.getAttribute("class") ?? "").split(/\s+/).filter((name) => CLASSES.has(name));
        const className = kept.length ? kept.join(" ") : null;
        if (tag === "img") {
          const src = absolute(element.getAttribute("src"), null);
          if (!src) {
            element.remove();
            return;
          }
          clearAttributes(element, { src: src.replace(/^http:/, "https:"), alt: element.getAttribute("alt") });
          return;
        }
        if (tag === "a") {
          const raw = (element.getAttribute("href") ?? "").trim();
          const id = element.getAttribute("id");
          const href = /^#footnote(-anchor)?-\d+$/.test(raw) ? raw : /^mailto:/i.test(raw) ? raw : absolute(raw, null);
          clearAttributes(element, {
            href,
            class: className,
            id: id && /^footnote(-anchor)?-\d+$/.test(id) ? id : null,
          });
          return;
        }
        if (tag === "ol") {
          const start = element.getAttribute("start");
          clearAttributes(element, { start: start && /^\d+$/.test(start) ? start : null });
          return;
        }
        if (STRUCTURE.has(tag)) {
          clearAttributes(element, {});
          return;
        }
        if ((tag === "div" || tag === "span") && className) {
          clearAttributes(element, { class: className });
          return;
        }
        if (BLOCK_WRAPPERS.has(tag)) element.after("\n");
        element.removeAndKeepContent();
      },
    })
    .onDocument({
      comments(comment) {
        comment.remove();
      },
    });
  const clean = await rewrite(prepared, rewriter);
  return clean
    .replace(/<!doctype[^>]*>/gi, "")
    .replace(/<(div|span) class="math">([\s\S]*?)<\/\1>/g, (_, tag, body) => mathElement(tag, body))
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/** Turn pasted plain text into paragraphs without changing a word. */
export function plainTextToHtml(text: string): string {
  return text
    .replace(/\r\n?/g, "\n")
    .split(/\n\s*\n+/)
    .map((block) => block.trim())
    .filter(Boolean)
    .map((block) => `<p>${escapeHtml(block).replace(/\n/g, "<br>")}</p>`)
    .join("\n");
}

// Words as a reader would count them: case, punctuation, and a hyphen left by a line wrap do not matter.
function words(text: string): string[] {
  return text
    .normalize("NFKC")
    .replace(/(\p{L})-\s+(\p{Ll})/gu, "$1$2")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s]/gu, "")
    .split(/\s+/)
    .filter(Boolean);
}

function shingles(text: string, size: number): string[] {
  const list = words(text);
  const result: string[] = [];
  for (let index = 0; index + size <= list.length; index += 1) {
    result.push(list.slice(index, index + size).join(" "));
  }
  return result;
}

/** The share of `candidate`'s runs of `size` words that also occur in `reference`. */
export function overlap(candidate: string, reference: string, size = 5): number {
  const runs = shingles(candidate, size);
  if (runs.length === 0) return 1;
  const known = new Set(shingles(reference, size));
  let found = 0;
  for (const run of runs) if (known.has(run)) found += 1;
  return found / runs.length;
}

/** How many of `candidate`'s words have no counterpart in `reference`, counting repeats. */
export function unmatched(candidate: string, reference: string): { count: number; total: number } {
  const available = new Map<string, number>();
  for (const word of words(reference)) available.set(word, (available.get(word) ?? 0) + 1);
  const list = words(candidate);
  let count = 0;
  for (const word of list) {
    const left = available.get(word) ?? 0;
    if (left > 0) available.set(word, left - 1);
    else count += 1;
  }
  return { count, total: list.length };
}
