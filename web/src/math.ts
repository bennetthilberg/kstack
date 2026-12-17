import { mathjax } from "mathjax-full/js/mathjax.js";
import { TeX } from "mathjax-full/js/input/tex.js";
import { SVG } from "mathjax-full/js/output/svg.js";
import { liteAdaptor } from "mathjax-full/js/adaptors/liteAdaptor.js";
import { RegisterHTMLHandler } from "mathjax-full/js/handlers/html.js";
import { AllPackages } from "mathjax-full/js/input/tex/AllPackages.js";

export type RenderedMath = {
  svg: string;
  widthEm: number;
  heightEm: number;
  ascentEm: number;
};

type MathDoc = {
  convert(tex: string, options: { display: boolean }): unknown;
};

// Exclude dynamic loaders that cannot fetch external files inside a Worker.
const PACKAGES = AllPackages.filter((pkg) => pkg !== "autoload" && pkg !== "require" && pkg !== "configmacros");

let adaptor: ReturnType<typeof liteAdaptor> | null = null;
let doc: MathDoc | null = null;

function engine(): { adaptor: ReturnType<typeof liteAdaptor>; doc: MathDoc } {
  if (!adaptor || !doc) {
    adaptor = liteAdaptor();
    RegisterHTMLHandler(adaptor);
    const tex = new TeX({ packages: PACKAGES });
    const svg = new SVG({ fontCache: "local" });
    doc = mathjax.document("", { InputJax: tex, OutputJax: svg }) as unknown as MathDoc;
  }
  return { adaptor, doc };
}

function parseSvg(raw: string): RenderedMath | null {
  // Greedy on purpose: MathJax nests <svg> elements (e.g. for stretchy \underbrace),
  // so the first </svg> may close an inner one and truncate the document.
  const match = raw.match(/<svg\b[\s\S]*<\/svg>/);
  if (!match) return null;
  let svg = match[0];
  const vb = svg.match(/viewBox="([-\d.]+)\s+([-\d.]+)\s+([-\d.]+)\s+([-\d.]+)"/);
  if (!vb) return null;
  const minX = Number(vb[1]);
  let minY = Number(vb[2]);
  const vbW = Number(vb[3]);
  let vbH = Number(vb[4]);
  if (!Number.isFinite(vbW) || !Number.isFinite(vbH) || vbW <= 0 || vbH <= 0) return null;

  // Keep baseline at or below the top edge so ascent is never negative.
  if (minY > 0) {
    vbH += minY;
    minY = 0;
    svg = svg.replace(/viewBox="[^"]*"/, `viewBox="${minX} ${minY} ${vbW} ${vbH}"`);
  }

  return {
    svg,
    widthEm: vbW / 1000,
    heightEm: vbH / 1000,
    ascentEm: -minY / 1000,
  };
}

function convertOnce(tex: string, display: boolean): { rendered: RenderedMath; hasError: boolean } | null {
  const { adaptor: html, doc: mj } = engine();
  try {
    const node = mj.convert(tex, { display });
    const raw = html.innerHTML(node as Parameters<typeof html.innerHTML>[0]);
    const rendered = parseSvg(raw);
    if (!rendered) return null;
    const hasError = raw.includes('data-mml-node="merror"');
    return { rendered, hasError };
  } catch {
    return null;
  }
}

const ALREADY_MULTILINE =
  /\\\\|\\begin\{(aligned|align\*?|array|cases|dcases|gather\*?|split|multiline|multline\*?|eqnarray\*?|p?b?B?v?V?matrix)\}/;

const BREAK_TOKENS =
  /\\left\b|\\right\b|\\text\{(?:[^{}]|\{[^{}]*\})*\}|\\(?:not\\rightarrow|not\\to|implies|iff|Rightarrow|Leftrightarrow|rightarrow|leftarrow|leftrightarrow|to|equiv|approx|sim|leq|geq|le|ge|neq|ne|land|lor|times|cdot)\b|\\&\\&|\\\||\\.|[{}=+-]/g;

const SPLIT_OPS = new Set([
  "=", "+", "-", "\\times", "\\cdot", "\\equiv", "\\approx", "\\sim",
  "\\le", "\\ge", "\\leq", "\\geq", "\\ne", "\\neq",
  "\\iff", "\\implies", "\\Rightarrow", "\\Leftrightarrow", "\\rightarrow", "\\to", "\\not\\rightarrow", "\\not\\to",
  "\\land", "\\lor", "\\&\\&", "\\|",
]);

function wrapLongTextRun(content: string, maxChars: number, prefix = "", suffix = ""): string {
  const words = content.trim().split(/\s+/).filter(Boolean);
  if (words.length <= 2) return `${prefix}\\text{${content}}${suffix}`;
  const lines: string[] = [];
  let line = "";
  for (const word of words) {
    if (line && line.length + 1 + word.length > maxChars) {
      lines.push(line);
      line = word;
    } else {
      line = line ? `${line} ${word}` : word;
    }
  }
  if (line) lines.push(line);
  if (lines.length <= 1) return `${prefix}\\text{${content}}${suffix}`;
  lines[0] = `${prefix}${lines[0]}`;
  lines[lines.length - 1] = `${lines[lines.length - 1]}${suffix}`;
  return `\\begin{array}[t]{@{}l@{}}${lines.map((l) => `\\text{${l}}`).join(" \\\\ ")}\\end{array}`;
}

function wrapLongTextCommands(expression: string, maxChars: number): string {
  return expression.replace(/(\()?\s*\\text\{([^{}]+)\}\s*(\))?/g, (whole, open: string | undefined, body: string, close: string | undefined) => {
    const visible = body.replace(/\\(.)/g, "$1").trim();
    if (visible.length <= maxChars) return whole;
    if (open && close) return wrapLongTextRun(body, maxChars, "(", ")");
    return `${open ?? ""}${wrapLongTextRun(body, maxChars)}${close ?? ""}`;
  });
}

/** Break a wide single-line display equation into aligned lines so it stays legible on narrow screens. */
export function wrapDisplayTex(expression: string, maxWidthEm: number): string {
  if (ALREADY_MULTILINE.test(expression)) return expression;

  const maxChars = Math.max(20, Math.round(maxWidthEm * 1.6));
  const terms: string[] = [];
  let braceDepth = 0;
  let lrDepth = 0;
  let previous = 0;

  for (const match of expression.matchAll(BREAK_TOKENS)) {
    const token = match[0];
    const index = match.index ?? 0;
    if (token === "{") {
      braceDepth += 1;
    } else if (token === "}") {
      braceDepth = Math.max(0, braceDepth - 1);
    } else if (token === "\\left") {
      lrDepth += 1;
    } else if (token === "\\right") {
      lrDepth = Math.max(0, lrDepth - 1);
    } else if (braceDepth === 0 && lrDepth === 0 && SPLIT_OPS.has(token)) {
      if (index > previous) {
        const piece = expression.slice(previous, index).trim();
        if (piece) {
          terms.push(piece);
          previous = index;
        }
      }
    }
  }
  const tail = expression.slice(previous).trim();
  if (tail) terms.push(tail);

  if (terms.length <= 1) {
    return wrapLongTextCommands(expression, maxChars);
  }

  // Keep the first equality together (e.g. "not-P = G") when there are more terms after it.
  if (terms.length > 2 && /^(=|(\\equiv|\\approx|\\sim)\b)/.test(terms[1])) {
    terms.splice(0, 2, `${terms[0]} ${terms[1]}`);
  }

  const wrappedTerms = terms.map((term) => wrapLongTextCommands(term, maxChars));
  return `\\begin{aligned}&${wrappedTerms[0]} \\\\ ${wrappedTerms.slice(1).map((t) => `&\\quad ${t}`).join(" \\\\ ")}\\end{aligned}`;
}

/** Render a TeX expression into a self-contained SVG with exact baseline metrics. */
export function renderMath(tex: string, display: boolean, maxWidthEm = 0): RenderedMath | null {
  const trimmed = tex.trim();
  if (!trimmed) return null;
  const base = convertOnce(trimmed, display);
  if (!base) return null;

  if (display && maxWidthEm > 0 && base.rendered.widthEm > maxWidthEm) {
    const wrappedTex = wrapDisplayTex(trimmed, maxWidthEm);
    if (wrappedTex !== trimmed) {
      const alt = convertOnce(wrappedTex, true);
      if (alt && !alt.hasError && alt.rendered.widthEm < base.rendered.widthEm) {
        return alt.rendered;
      }
    }
  }
  return base.rendered;
}

export async function mathCacheKey(tex: string, display: boolean, maxWidthEm: number): Promise<string> {
  // v2: v1 cached truncated SVGs for equations with nested <svg> elements.
  const payload = `v2|${display ? "1" : "0"}|${maxWidthEm}|${tex.trim()}`;
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(payload)));
  return [...digest.slice(0, 16)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export async function renderMathCached(
  db: D1Database,
  tex: string,
  display: boolean,
  maxWidthEm = 0,
): Promise<RenderedMath | null> {
  const trimmed = tex.trim();
  if (!trimmed) return null;
  const key = await mathCacheKey(trimmed, display, maxWidthEm);
  try {
    const cached = await db
      .prepare("SELECT svg, width_em, height_em, ascent_em FROM math_cache WHERE key = ?")
      .bind(key)
      .first<{ svg: string; width_em: number; height_em: number; ascent_em: number }>();
    if (cached) {
      return {
        svg: cached.svg,
        widthEm: cached.width_em,
        heightEm: cached.height_em,
        ascentEm: cached.ascent_em,
      };
    }
  } catch {
    // Table may not exist yet in dev; fall through to compute.
  }
  const rendered = renderMath(trimmed, display, maxWidthEm);
  if (!rendered) return null;
  try {
    await db
      .prepare("INSERT OR REPLACE INTO math_cache (key, svg, width_em, height_em, ascent_em) VALUES (?, ?, ?, ?, ?)")
      .bind(key, rendered.svg, rendered.widthEm, rendered.heightEm, rendered.ascentEm)
      .run();
  } catch {
    // Cache write is best-effort.
  }
  return rendered;
}
