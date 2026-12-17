import { countWords, sanitize, textOf } from "./html.ts";

export type Env = {
  DB: D1Database;
  INGEST: Workflow<IngestParams>;
  ANTHROPIC_API_KEY: string;
  SITE_PASSWORD: string;
  SESSION_KEY: string;
  KINDLE_TOKEN: string;
  AGENT_TOKEN: string;
};

export type IngestParams = { job: string };

export type Draft = {
  title: string;
  subtitle?: string;
  author?: string;
  publication?: string;
  url?: string;
  date?: string;
  html: string;
  source: string;
  /** Something the owner should know about this import, shown beside it on the site. */
  note?: string;
};

export type Stored = { id: string; title: string; words: number; replaced: boolean };

const MAX_HTML = 1_500_000;

// kstack treats ids at or above 2^63 as local documents. Deriving the id from the URL,
// or from the content when there is no URL, makes a repeat import replace the first.
export async function articleId(key: string): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(key)));
  let value = 0n;
  for (const byte of digest.slice(0, 8)) value = (value << 8n) | BigInt(byte);
  return (value | (1n << 63n)).toString();
}

async function nextRevision(db: D1Database): Promise<number> {
  const row = await db
    .prepare("INSERT INTO counter (name, value) VALUES ('rev', 1) ON CONFLICT(name) DO UPDATE SET value = value + 1 RETURNING value")
    .first<{ value: number }>();
  if (!row) throw new Error("The revision counter did not update.");
  return row.value;
}

function clip(value: string | undefined, limit: number): string {
  return (value ?? "").replace(/\s+/g, " ").trim().slice(0, limit);
}

export async function saveArticle(env: Env, draft: Draft): Promise<Stored> {
  const html = await sanitize(draft.html);
  const words = countWords(textOf(html));
  if (words === 0) throw new Error("The article has no text.");
  if (html.length > MAX_HTML) throw new Error("The article is too large to store.");
  const title = clip(draft.title, 300) || "Untitled";
  const url = clip(draft.url, 2000);
  const id = await articleId(url || `${title}\n${html}`);
  const existing = await env.DB.prepare("SELECT added_at, deleted FROM articles WHERE id = ?").bind(id).first<{ added_at: number; deleted: number }>();
  const now = Date.now();
  // A repeat import keeps its place in the list unless it had been deleted.
  const added = existing && !existing.deleted ? existing.added_at : now;
  const rev = await nextRevision(env.DB);
  await env.DB.prepare(
    `INSERT INTO articles (id, rev, title, subtitle, author, publication, url, date, words, html, added_at, deleted, source, note)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)
     ON CONFLICT(id) DO UPDATE SET rev = excluded.rev, title = excluded.title, subtitle = excluded.subtitle,
       author = excluded.author, publication = excluded.publication, url = excluded.url, date = excluded.date,
       words = excluded.words, html = excluded.html, added_at = excluded.added_at, deleted = 0, source = excluded.source, note = excluded.note`,
  )
    .bind(id, rev, title, clip(draft.subtitle, 500), clip(draft.author, 200), clip(draft.publication, 200), url,
      clip(draft.date, 40), words, html, added, draft.source, clip(draft.note, 300))
    .run();
  return { id, title, words, replaced: Boolean(existing && !existing.deleted) };
}

export async function deleteArticle(env: Env, id: string): Promise<boolean> {
  const rev = await nextRevision(env.DB);
  // Keep a tombstone so the Kindle learns to remove its copy.
  const result = await env.DB.prepare("UPDATE articles SET deleted = 1, html = '', rev = ? WHERE id = ? AND deleted = 0").bind(rev, id).run();
  return result.meta.changes > 0;
}

export async function setJob(env: Env, job: string, status: string, detail: string, article: string | null = null) {
  await env.DB.prepare("UPDATE jobs SET status = ?, detail = ?, article_id = COALESCE(?, article_id), updated_at = ? WHERE id = ?")
    .bind(status, detail.slice(0, 500), article, Date.now(), job)
    .run();
}
