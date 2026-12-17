import { WorkflowEntrypoint, type WorkflowEvent, type WorkflowStep } from "cloudflare:workers";
import { NonRetryableError } from "cloudflare:workflows";
import { format, FormatError, type Formatted } from "./format.ts";
import { countWords, overlap, plainTextToHtml, reduce, sanitize, textOf, unmatched } from "./html.ts";
import { looksLikeMarkdown, markdownToHtml } from "./markdown.ts";
import { saveArticle, setJob, type Env, type IngestParams } from "./store.ts";

const USER_AGENT =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";
const MAX_PAGE = 5 * 1024 * 1024;
const MAX_SOURCE = 700_000;

type Work = { url: string; html: string; text: string; hints: string; articleWords: number; thin: boolean };

export function publicUrl(value: string): URL | null {
  try {
    const url = new URL(value.trim());
    const host = url.hostname;
    const literal = /^[\d.]+$/.test(host) || host.includes(":");
    if (!/^https?:$/.test(url.protocol) || literal || !host.includes(".") || /\.(local|internal|lan)$/i.test(host) || url.username || url.password) {
      return null;
    }
    return url;
  } catch {
    return null;
  }
}

async function readLimited(response: Response): Promise<string> {
  const reader = response.body?.getReader();
  if (!reader) return "";
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > MAX_PAGE) {
      await reader.cancel();
      throw new NonRetryableError("The page is larger than 5 MB.");
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  const charset = response.headers.get("content-type")?.match(/charset=([\w-]+)/i)?.[1] ?? "utf-8";
  try {
    return new TextDecoder(charset).decode(bytes);
  } catch {
    return new TextDecoder().decode(bytes);
  }
}

async function fetchPage(address: string): Promise<Work> {
  const thin: Work = { url: address, html: "", text: "", hints: "", articleWords: 0, thin: true };
  let response: Response;
  try {
    response = await fetch(address, {
      headers: { "user-agent": USER_AGENT, accept: "text/html,application/xhtml+xml;q=0.9,*/*;q=0.5", "accept-language": "en" },
      redirect: "follow",
      signal: AbortSignal.timeout(20_000),
    });
  } catch {
    return thin;
  }
  const final = publicUrl(response.url || address);
  if (!final) throw new NonRetryableError("The link redirects somewhere that is not a public web page.");
  const type = response.headers.get("content-type") ?? "";
  if (/application\/pdf/i.test(type)) throw new NonRetryableError("PDF links are not supported yet. Paste the text instead.");
  if (!response.ok || !/html|xml|text\/plain/i.test(type)) return { ...thin, url: final.href };
  const page = await readLimited(response);
  if (/text\/plain/i.test(type)) {
    const html = plainTextToHtml(page);
    return { url: final.href, html, text: textOf(html), hints: "", articleWords: 0, thin: countWords(page) < 150 };
  }
  const reduced = await reduce(page, final.href);
  const hints = [
    reduced.meta.title && `Page title: ${reduced.meta.title}`,
    reduced.meta.author && `Author metadata: ${reduced.meta.author}`,
    reduced.meta.site && `Site name: ${reduced.meta.site}`,
    reduced.meta.published && `Published: ${reduced.meta.published}`,
  ].filter(Boolean);
  return {
    url: final.href,
    html: reduced.html,
    text: reduced.text,
    hints: hints.length ? `\n${hints.join("\n")}` : "",
    articleWords: reduced.articleWords,
    // Pages that render in the browser arrive nearly empty.
    thin: countWords(reduced.text) < 150,
  };
}

function retryable(error: unknown): never {
  if (error instanceof FormatError && !error.retryable) throw new NonRetryableError(error.message);
  throw error;
}

export class IngestWorkflow extends WorkflowEntrypoint<Env, IngestParams> {
  async run(event: WorkflowEvent<IngestParams>, step: WorkflowStep) {
    const job = event.payload.job;
    try {
      const outcome = await this.ingest(job, step);
      await step.do("mark done", () => setJob(this.env, job, "done", outcome.detail, outcome.id));
    } catch (error) {
      const message = error instanceof Error ? error.message : "The import failed.";
      await step.do("mark failed", () => setJob(this.env, job, "failed", message));
    }
  }

  private async ingest(job: string, step: WorkflowStep): Promise<{ id: string; detail: string }> {
    const row = await step.do("load", async () => {
      const found = await this.env.DB.prepare("SELECT kind, input FROM jobs WHERE id = ?").bind(job).first<{ kind: string; input: string }>();
      if (!found) throw new NonRetryableError("The import request is missing.");
      return { kind: found.kind, size: found.input.length, url: found.kind === "url" ? found.input : "" };
    });

    if (row.kind === "url") {
      await step.do("fetch", { retries: { limit: 2, delay: "5 seconds", backoff: "linear" }, timeout: "1 minute" }, async () => {
        await setJob(this.env, job, "working", "Fetching the page");
        const work = await fetchPage(row.url);
        if (work.html.length > MAX_SOURCE) throw new NonRetryableError("The page is too long to format.");
        // Step results are capped at 1 MiB, so the page text waits in the database.
        await this.env.DB.prepare("UPDATE jobs SET work = ? WHERE id = ?").bind(JSON.stringify(work), job).run();
        return { thin: work.thin };
      });
    }

    return step.do("format", { retries: { limit: 2, delay: "20 seconds", backoff: "exponential" }, timeout: "20 minutes" }, async () => {
      await setJob(this.env, job, "working", "Formatting the article");
      const stored = await this.env.DB.prepare("SELECT kind, input, work FROM jobs WHERE id = ?").bind(job).first<{ kind: string; input: string; work: string | null }>();
      if (!stored) throw new NonRetryableError("The import request is missing.");
      const key = this.env.ANTHROPIC_API_KEY;
      if (!key) throw new NonRetryableError("The Anthropic API key is not set.");

      let formatted: Formatted;
      let note = "";
      let url = "";
      if (stored.kind === "url") {
        const work = JSON.parse(stored.work ?? "{}") as Work;
        url = work.url || stored.input;
        if (work.thin) {
          // Let the model fetch pages we could not read, such as ones a site serves only to browsers.
          formatted = await format(key, { kind: "fetch", url }).catch(retryable);
          note = "Read through the fallback fetcher, so images may be missing.";
        } else {
          formatted = await format(key, { kind: "page", url, html: work.html, hints: work.hints }).catch(retryable);
          const text = textOf(await sanitize(formatted.html));
          if (overlap(text, work.text) < 0.8) {
            throw new NonRetryableError("The formatter's text did not match the page, so nothing was saved.");
          }
          if (work.articleWords > 300 && countWords(text) < work.articleWords * 0.7) {
            note = `Check this one: it has ${countWords(text)} words and the page's article area has ${work.articleWords}.`;
          }
        }
      } else {
        // Compare against the text a reader would see, so Markdown syntax does not count as lost words.
        const plain = /<(p|div|br|h\d|li)\b[^>]*>/i.test(stored.input)
          ? stored.input
          : looksLikeMarkdown(stored.input)
            ? markdownToHtml(stored.input)
            : plainTextToHtml(stored.input);
        const original = textOf(await sanitize(plain));
        // The title and byline usually move out of the body, so count them as kept.
        // A few words of slack covers a dropped "by" or a joined hyphenation.
        const faithful = async (candidate: Formatted) => {
          const body = textOf(await sanitize(candidate.html));
          const text = `${candidate.title} ${candidate.subtitle} ${candidate.author} ${body}`;
          const lost = unmatched(original, text);
          const added = unmatched(text, original);
          const slack = (total: number) => Math.max(6, total * 0.03);
          return lost.count <= slack(lost.total) && added.count <= slack(added.total) && overlap(body, original, 3) >= 0.85;
        };
        formatted = await format(key, { kind: "text", text: stored.input }).catch(retryable);
        if (!(await faithful(formatted))) {
          formatted = await format(key, { kind: "text", text: stored.input },
            "Your last attempt changed or dropped text. Carry over every word exactly.").catch(retryable);
          if (!(await faithful(formatted))) {
            // Never trade the user's words for nicer markup.
            formatted = { ...formatted, html: plain };
            note = "Saved with basic formatting because the formatter kept changing the text.";
          }
        }
      }

      const saved = await saveArticle(this.env, {
        title: formatted.title,
        subtitle: formatted.subtitle,
        author: formatted.author,
        publication: formatted.publication || (url ? new URL(url).hostname.replace(/^www\./, "") : "Pasted text"),
        date: formatted.date,
        url,
        html: formatted.html,
        source: stored.kind,
        note,
      });
      await this.env.DB.prepare("UPDATE jobs SET work = NULL WHERE id = ?").bind(job).run();
      return { id: saved.id, detail: saved.title };
    });
  }
}
