import assert from "node:assert/strict";
import { test } from "node:test";
import { parseReply } from "../src/format.ts";
import { liftPageMath, overlap, plainTextToHtml, unmatched } from "../src/html.ts";
import { looksLikeMarkdown, markdownToHtml } from "../src/markdown.ts";
import { renderMath, wrapDisplayTex } from "../src/math.ts";

const original = `On Keeping a Notebook
by A. Example

Most people who keep notebooks will tell you the same thing: the notebook is
not for remem-
bering. It is for noticing. The cost is small -- perhaps ten minutes a day.`;

test("fixing a wrapped hyphen and moving the title out is not a loss", () => {
  const formatted = "On Keeping a Notebook A. Example Most people who keep notebooks will tell you the same thing: the notebook is not for remembering. It is for noticing. The cost is small — perhaps ten minutes a day.";
  assert.equal(unmatched(original, formatted).count, 1); // only "by"
  assert.equal(unmatched(formatted, original).count, 0);
  assert.equal(overlap("the notebook is not for remembering. It is for noticing.", original, 3), 1);
});

test("a summary or added commentary is caught", () => {
  const summary = "On Keeping a Notebook. The author says notebooks are for noticing and cost little.";
  const lost = unmatched(original, summary);
  assert.ok(lost.count > lost.total * 0.5);
  const padded = `${original} Here is my summary of the key points you asked for today.`;
  assert.ok(unmatched(padded, original).count >= 8);
});

test("a reordered paraphrase fails the run check even with the same words", () => {
  const shuffled = original.replace("remem-\nbering", "remembering").split(/\s+/).reverse().join(" ");
  assert.equal(unmatched(shuffled, original).count, 0);
  assert.ok(overlap(shuffled, original, 3) < 0.2);
});

test("plain text becomes escaped paragraphs", () => {
  assert.equal(plainTextToHtml("a < b\nline two\n\n\nnext & last"), "<p>a &lt; b<br>line two</p>\n<p>next &amp; last</p>");
});

test("markdown detection", () => {
  assert.ok(looksLikeMarkdown("## Heading\n\ntext"));
  assert.ok(looksLikeMarkdown("see [this](https://example.com)"));
  assert.ok(!looksLikeMarkdown("Just a paragraph.\n\nAnd another, costing $5 * 2."));
});

test("markdown math is lifted out, prices and code are left alone", () => {
  const html = markdownToHtml("Euler: $e^{i\\pi} + 1 = 0$, costs $5 and $10.\n\n$$\na < b\n$$\n\n`$x$` and\n\n```\n$y$ [^1]\n```\n");
  assert.match(html, /<span class="math">e\^\{i\\pi\} \+ 1 = 0<\/span>/);
  assert.match(html, /costs \$5 and \$10\./);
  assert.match(html, /<div class="math">a &lt; b<\/div>/);
  assert.match(html, /<code>\$x\$<\/code>/);
  assert.match(html, /\$y\$ \[\^1\]/);
});

test("markdown footnotes are numbered in order of first use", () => {
  const html = markdownToHtml("One.[^b] Two.[^a] Again.[^b] Missing.[^zzz]\n\n[^a]: Note A.\n[^b]: Note **B**.\n    More B.\n");
  assert.match(html, /One\.<a class="footnote-anchor" href="#footnote-1">1<\/a> Two\.<a class="footnote-anchor" href="#footnote-2">2<\/a> Again\.<a class="footnote-anchor" href="#footnote-1">1<\/a>/);
  assert.match(html, /Missing\.\[\^zzz\]/);
  assert.match(html, /<a id="footnote-1" class="footnote-number">1<\/a><div class="footnote-content"><p>Note <strong>B<\/strong>\.\nMore B\.<\/p>/);
  assert.ok(html.indexOf('id="footnote-1"') < html.indexOf('id="footnote-2"'));
});

test("front matter is dropped", () => {
  assert.equal(markdownToHtml("---\ntitle: x\n---\nBody").trim(), "<p>Body</p>");
});

test("the formatter's reply is split into metadata and body", () => {
  const reply = "<meta>\ntitle: A &amp; B\nsubtitle:\nauthor: Jo Smith\npublication: Example\ndate: 2026-01-31\n</meta>\n<article>\n<p>Hi</p>\n</article>";
  assert.deepEqual(parseReply(reply), { title: "A & B", subtitle: "", author: "Jo Smith", publication: "Example", date: "2026-01-31", html: "<p>Hi</p>" });
  assert.equal(parseReply("<meta>\ntitle: T\ndate: last week\n</meta><article><p>x</p></article>").date, "");
  assert.throws(() => parseReply("<none>It is a login page.</none>"), /login page/);
  assert.throws(() => parseReply("Sorry, I can't."), /did not return an article/);
});

test("liftPageMath extracts KaTeX, MathJax v2, MathML, and Substack math", () => {
  const katexDisplay = `<span class="katex-display"><span class="katex"><span class="katex-mathml"><math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><semantics><mrow></mrow><annotation encoding="application/x-tex">a^2 + b^2 = c^2</annotation></semantics></math></span><span class="katex-html" aria-hidden="true">a2+b2=c2</span></span></span>`;
  assert.match(liftPageMath(katexDisplay), /<div class="math">a\^2 \+ b\^2 = c\^2<\/div>/);

  const katexInline = `<span class="katex"><span class="katex-mathml"><math><semantics><annotation encoding="application/x-tex">\\Pr(G \\mid k)</annotation></semantics></math></span></span>`;
  assert.match(liftPageMath(katexInline), /<span class="math">\\Pr\(G \\mid k\)<\/span>/);

  const mjv2 = `<script type="math/tex; mode=display">E = mc^2</script> and <script type="math/tex">x &lt; y</script>`;
  assert.match(liftPageMath(mjv2), /<div class="math">E = mc\^2<\/div>/);
  assert.match(liftPageMath(mjv2), /<span class="math">x &amp;lt; y<\/span>/);

  const substack = `<span data-attrs="{&quot;persistentExpression&quot;:&quot;\\\\not\\\\rightarrow&quot;}" class="latex-inline">\\not\\rightarrow</span>`;
  assert.match(liftPageMath(substack), /<span class="math">\\not\\rightarrow<\/span>/);
});

test("renderMath produces SVG with baseline metrics and wraps wide display equations", () => {
  const inline = renderMath(String.raw`\Pr(P \mid \text{not-}G \,\&\, k) = 1`, false);
  assert.ok(inline);
  assert.match(inline.svg, /^<svg\b/);
  assert.ok(inline.widthEm > 5 && inline.heightEm > 0.5 && inline.ascentEm > 0.5);

  const arrow = renderMath(String.raw`\not\rightarrow`, false);
  assert.ok(arrow);
  assert.ok(arrow.ascentEm > arrow.heightEm * 0.5);

  const wideTex = String.raw`\text{not-}P \;=\; G \;\;\&\&\;\; (\text{some known good justifies God in permitting Bambi \& Sue})`;
  const unwrapped = renderMath(wideTex, true, 0);
  const wrapped = renderMath(wideTex, true, 22);
  assert.ok(unwrapped && wrapped);
  assert.ok(unwrapped.widthEm > 30);
  assert.ok(wrapped.widthEm < 22);
  assert.ok(wrapped.heightEm > unwrapped.heightEm);
  assert.match(wrapDisplayTex(wideTex, 22), /\\begin\{aligned\}/);
});

test("renderMath keeps the whole SVG when MathJax nests <svg> for stretchy braces", () => {
  const tex = String.raw`\underbrace{\frac{P(T \mid O, K)}{P(HI \mid O, K)}}_{\text{Posterior odds}} \;=\; \underbrace{\frac{P(T \mid K)}{P(HI \mid K)}}_{\text{Prior odds}}`;
  for (const display of [false, true]) {
    const rendered = renderMath(tex, display, display ? 22 : 0);
    assert.ok(rendered);
    const opens = rendered.svg.match(/<svg\b/g)?.length ?? 0;
    const closes = rendered.svg.match(/<\/svg>/g)?.length ?? 0;
    assert.ok(opens > 1, "expected MathJax to nest an <svg> for the brace");
    assert.equal(closes, opens);
    assert.match(rendered.svg, /<\/svg>$/);
  }
});
