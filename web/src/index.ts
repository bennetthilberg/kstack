import { countWords } from "./html.ts";
import { IngestWorkflow, publicUrl } from "./ingest.ts";
import { markdownToHtml } from "./markdown.ts";
import { mathCacheKey, renderMathCached } from "./math.ts";
import { appPage, extractMathExpressions, loginPage, readPage } from "./pages.ts";
import { newChallenge, PasskeyError, register, registrationOptions, verifyLogin } from "./passkey.ts";
import { deleteArticle, saveArticle, type Env } from "./store.ts";

export { IngestWorkflow };

const COOKIE = "__Host-ks";
const SESSION_DAYS = 90;
const MAX_BODY = 2_000_000;
const MAX_TEXT = 400_000;
const STALE_JOB = 45 * 60 * 1000;

type Who = "site" | "agent" | "kindle";

const encoder = new TextEncoder();

function json(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" },
  });
}

function fail(message: string, status: number): Response {
  return json({ error: message }, status);
}

function page(html: string, nonce: string, status = 200, images = false): Response {
  return new Response(html, {
    status,
    headers: {
      "content-type": "text/html; charset=utf-8",
      "cache-control": "no-store",
      "content-security-policy": [
        "default-src 'none'",
        `script-src 'nonce-${nonce}'`,
        `style-src 'nonce-${nonce}'`,
        "style-src-attr 'unsafe-inline'",
        "connect-src 'self'",
        "form-action 'self'",
        "base-uri 'none'",
        "frame-ancestors 'none'",
        images ? "img-src https: data:" : "img-src 'none'",
      ].join("; "),
      // Not "no-referrer": that makes browsers send `Origin: null` on our own form posts, which sameOrigin() rejects.
      "referrer-policy": "same-origin",
      "x-content-type-options": "nosniff",
    },
  });
}

function makeNonce(): string {
  return btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
}

// Hash both sides first so the comparison leaks neither length nor content.
async function same(a: string, b: string): Promise<boolean> {
  if (!a || !b) return false;
  const [left, right] = await Promise.all([
    crypto.subtle.digest("SHA-256", encoder.encode(a)),
    crypto.subtle.digest("SHA-256", encoder.encode(b)),
  ]);
  return crypto.subtle.timingSafeEqual(left, right);
}

async function sign(env: Env, value: string): Promise<string> {
  const key = await crypto.subtle.importKey("raw", encoder.encode(env.SESSION_KEY), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const mac = new Uint8Array(await crypto.subtle.sign("HMAC", key, encoder.encode(value)));
  return btoa(String.fromCharCode(...mac)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function sessionCookie(env: Env): Promise<string> {
  const expires = Date.now() + SESSION_DAYS * 86_400_000;
  return `${COOKIE}=${expires}.${await sign(env, `session:${expires}`)}; Path=/; Max-Age=${SESSION_DAYS * 86_400}; HttpOnly; Secure; SameSite=Lax`;
}

async function hasSession(request: Request, env: Env): Promise<boolean> {
  if (!env.SESSION_KEY) return false;
  const match = (request.headers.get("cookie") ?? "").match(new RegExp(`(?:^|;\\s*)${COOKIE}=(\\d+)\\.([\\w-]+)`));
  if (!match || Number(match[1]) < Date.now()) return false;
  return same(match[2], await sign(env, `session:${match[1]}`));
}

async function identify(request: Request, env: Env): Promise<Who | null> {
  const bearer = (request.headers.get("authorization") ?? "").match(/^Bearer\s+(\S+)$/i)?.[1];
  if (bearer) {
    if (await same(bearer, env.AGENT_TOKEN)) return "agent";
    if (await same(bearer, env.KINDLE_TOKEN)) return "kindle";
    return null;
  }
  return (await hasSession(request, env)) ? "site" : null;
}

// A browser sends Origin on every cross-site write, so a mismatch means another site is driving the request.
function sameOrigin(request: Request): boolean {
  const origin = request.headers.get("origin");
  return origin === null ? request.headers.get("sec-fetch-site") !== "cross-site" : origin === new URL(request.url).origin;
}

async function readJson(request: Request): Promise<Record<string, unknown> | Response> {
  if (!(request.headers.get("content-type") ?? "").includes("application/json")) return fail("Send JSON.", 415);
  const body = await request.text();
  if (body.length > MAX_BODY) return fail("That is too large.", 413);
  try {
    const data: unknown = JSON.parse(body);
    if (typeof data === "object" && data !== null && !Array.isArray(data)) return data as Record<string, unknown>;
  } catch {
    // Fall through to the error below.
  }
  return fail("The request body is not a JSON object.", 400);
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

async function login(request: Request, env: Env): Promise<Response> {
  const nonce = makeNonce();
  if (!sameOrigin(request)) return page(loginPage(nonce, "Try again from this page."), nonce, 403);
  if (!env.SITE_PASSWORD || !env.SESSION_KEY) return page(loginPage(nonce, "The site has no password set yet."), nonce, 503);
  const now = Date.now();
  const recent = await env.DB.prepare("SELECT COUNT(*) AS n FROM logins WHERE at > ?").bind(now - 15 * 60_000).first<{ n: number }>();
  if ((recent?.n ?? 0) >= 8) return page(loginPage(nonce, "Too many wrong passwords. Wait fifteen minutes."), nonce, 429);
  const form = await request.formData().catch(() => null);
  const password = form?.get("password");
  if (typeof password !== "string" || !(await same(password, env.SITE_PASSWORD))) {
    await env.DB.batch([
      env.DB.prepare("INSERT INTO logins (at) VALUES (?)").bind(now),
      env.DB.prepare("DELETE FROM logins WHERE at < ?").bind(now - 86_400_000),
    ]);
    return page(loginPage(nonce, "That password is not right."), nonce, 401);
  }
  return new Response(null, { status: 303, headers: { location: "/", "set-cookie": await sessionCookie(env) } });
}

async function submit(request: Request, env: Env): Promise<Response> {
  const body = await readJson(request);
  if (body instanceof Response) return body;
  const input = (text(body.input) || text(body.url) || text(body.text)).trim();
  if (!input) return fail("Paste a link or some text.", 400);
  const single = !/\s/.test(input);
  const url = single ? publicUrl(/^[\w-]+(\.[\w-]+)+(\/|$)/.test(input) ? `https://${input}` : input) : null;
  if (single && !url) return fail("That does not look like a public link.", 400);
  if (!url && countWords(input) < 20) return fail("That is too short to be an article. Paste a link or the full text.", 400);
  if (input.length > MAX_TEXT) return fail("That is too long to format in one piece.", 413);

  const id = crypto.randomUUID();
  const now = Date.now();
  await env.DB.batch([
    env.DB.prepare("INSERT INTO jobs (id, kind, input, status, detail, created_at, updated_at) VALUES (?, ?, ?, 'queued', '', ?, ?)")
      .bind(id, url ? "url" : "text", url ? url.href : input, now, now),
    env.DB.prepare("DELETE FROM jobs WHERE created_at < ?").bind(now - 14 * 86_400_000),
  ]);
  await env.INGEST.create({ id, params: { job: id } });
  return json({ job: id }, 202);
}

type JobRow = { id: string; kind: string; label: string; status: string; detail: string; article_id: string | null; updated_at: number };

async function jobs(env: Env, all: boolean): Promise<JobRow[]> {
  const rows = await env.DB.prepare(
    `SELECT id, kind, substr(input, 1, 140) AS label, status, detail, article_id, updated_at FROM jobs
     ${all ? "" : "WHERE status != 'done'"} ORDER BY created_at DESC LIMIT 30`,
  ).all<JobRow>();
  const now = Date.now();
  return rows.results.map((row) => {
    const label = row.label.replace(/\s+/g, " ").trim();
    // A workflow that died without reporting should not spin forever.
    const stale = row.status !== "done" && row.status !== "failed" && row.updated_at < now - STALE_JOB;
    return { ...row, label, ...(stale ? { status: "failed", detail: "This import stopped without finishing. Try it again." } : {}) };
  });
}

const LIST = "SELECT id, title, subtitle, author, publication, url, date, words, added_at, source, note FROM articles WHERE deleted = 0 ORDER BY added_at DESC LIMIT 500";

async function createArticle(request: Request, env: Env): Promise<Response> {
  const body = await readJson(request);
  if (body instanceof Response) return body;
  const markdown = text(body.markdown);
  const html = text(body.html) || (markdown ? markdownToHtml(markdown) : "");
  if (!html.trim()) return fail("Send the article as `markdown` or `html`.", 400);
  if (!text(body.title).trim()) return fail("Send a `title`.", 400);
  const url = text(body.url).trim();
  if (url && !publicUrl(url)) return fail("`url` must be a public http(s) link.", 400);
  const date = text(body.date).trim();
  if (date && !/^\d{4}-\d{2}-\d{2}$/.test(date)) return fail("`date` must look like 2026-01-31.", 400);
  try {
    const saved = await saveArticle(env, {
      title: text(body.title),
      subtitle: text(body.subtitle),
      author: text(body.author),
      publication: text(body.publication) || (url ? new URL(url).hostname.replace(/^www\./, "") : "Added by agent"),
      url,
      date,
      html,
      source: "agent",
    });
    return json({ ...saved, preview: `${new URL(request.url).origin}/read/${saved.id}` }, saved.replaced ? 200 : 201);
  } catch (error) {
    return fail(error instanceof Error ? error.message : "The article could not be saved.", 400);
  }
}

async function feed(url: URL, env: Env): Promise<Response> {
  const after = Number(url.searchParams.get("after") ?? "0");
  const limit = Math.min(Math.max(Number(url.searchParams.get("limit") ?? "5") || 5, 1), 20);
  if (!Number.isSafeInteger(after) || after < 0) return fail("`after` must be a revision number.", 400);
  const rows = await env.DB.prepare(
    `SELECT id, rev, deleted, title, subtitle, author, publication, url, date, words, html, added_at
     FROM articles WHERE rev > ? ORDER BY rev ASC LIMIT ?`,
  ).bind(after, limit + 1).all<Record<string, unknown>>();
  const items = rows.results.slice(0, limit).map((row) => ({ ...row, deleted: row.deleted === 1 }));
  const last = items.at(-1) as { rev?: number } | undefined;
  return json({ rev: last?.rev ?? after, more: rows.results.length > limit, items });
}

async function passkeys(request: Request, env: Env, url: URL): Promise<Response> {
  const method = request.method;
  const path = url.pathname;
  if (method === "GET" && path === "/api/passkeys") {
    const rows = await env.DB.prepare("SELECT id, name, created_at, last_used FROM passkeys ORDER BY created_at").all();
    return json({ passkeys: rows.results });
  }
  if (method === "POST" && path === "/api/passkeys/options") return json(await registrationOptions(env));
  if (method === "POST" && path === "/api/passkeys") {
    const body = await readJson(request);
    if (body instanceof Response) return body;
    try {
      return json(await register(env, body, url.origin, url.hostname), 201);
    } catch (error) {
      if (error instanceof PasskeyError) return fail(error.message, 400);
      throw error;
    }
  }
  const id = path.match(/^\/api\/passkeys\/([\w-]{1,1024})$/)?.[1];
  if (method === "DELETE" && id) {
    await env.DB.prepare("DELETE FROM passkeys WHERE id = ?").bind(id).run();
    return json({ ok: true });
  }
  return fail("Not found.", 404);
}

async function passkeyLogin(request: Request, env: Env, url: URL): Promise<Response> {
  if (!sameOrigin(request)) return fail("Not allowed.", 403);
  if (!env.SESSION_KEY) return fail("The site is not set up yet.", 503);
  if (url.pathname === "/passkey/options") return json({ challenge: await newChallenge(env, "login"), rpId: url.hostname });
  const body = await readJson(request);
  if (body instanceof Response) return body;
  try {
    await verifyLogin(env, body, url.origin, url.hostname);
  } catch (error) {
    if (error instanceof PasskeyError) return fail(error.message, 401);
    throw error;
  }
  const response = json({ ok: true });
  response.headers.set("set-cookie", await sessionCookie(env));
  return response;
}

async function mathEndpoint(url: URL, env: Env): Promise<Response> {
  const tex = (url.searchParams.get("tex") ?? "").trim();
  if (!tex) return fail("Send `tex`.", 400);
  if (tex.length > 4000) return fail("The math expression is too long.", 413);
  const display = url.searchParams.get("display") === "1" || url.searchParams.get("display") === "true";
  const maxEmRaw = Number(url.searchParams.get("max_em") ?? "0");
  const maxEm = Number.isFinite(maxEmRaw) && maxEmRaw > 0 ? Math.min(Math.round(maxEmRaw), 200) : 0;
  const rendered = await renderMathCached(env.DB, tex, display, maxEm);
  if (!rendered) return fail("Could not render expression.", 422);
  return new Response(
    JSON.stringify({
      svg: rendered.svg,
      width_em: rendered.widthEm,
      height_em: rendered.heightEm,
      ascent_em: rendered.ascentEm,
    }),
    {
      status: 200,
      headers: {
        "content-type": "application/json; charset=utf-8",
        "cache-control": "private, max-age=31536000, immutable",
      },
    },
  );
}

async function lookupCachedMath(env: Env, html: string): Promise<Map<string, string>> {
  const result = new Map<string, string>();
  const items = extractMathExpressions(html);
  if (items.length === 0) return result;
  const keyed = await Promise.all(
    items.map(async (item) => ({ ...item, key: await mathCacheKey(item.tex, item.display, 0) })),
  );
  const uniqueKeys = [...new Set(keyed.map((k) => k.key))].slice(0, 90);
  if (uniqueKeys.length === 0) return result;
  try {
    const placeholders = uniqueKeys.map(() => "?").join(", ");
    const rows = await env.DB.prepare(`SELECT key, svg FROM math_cache WHERE key IN (${placeholders})`)
      .bind(...uniqueKeys)
      .all<{ key: string; svg: string }>();
    const byKey = new Map(rows.results.map((row) => [row.key, row.svg]));
    for (const item of keyed) {
      const svg = byKey.get(item.key);
      if (svg) result.set(`${item.display ? "1" : "0"}:${item.tex}`, svg);
    }
  } catch {
    // Table may not exist yet; client script will hydrate.
  }
  return result;
}

async function api(request: Request, env: Env, url: URL): Promise<Response> {
  const who = await identify(request, env);
  if (!who) return fail("Not signed in.", 401);
  const method = request.method;
  const path = url.pathname;
  if (who === "kindle") {
    // The Kindle's token can only read the feed and render math.
    if (method === "GET" && path === "/api/feed") return feed(url, env);
    if (method === "GET" && path === "/api/math") return mathEndpoint(url, env);
    return fail("Not allowed.", 403);
  }
  if (method !== "GET" && who === "site" && !sameOrigin(request)) return fail("Not allowed.", 403);

  const article = path.match(/^\/api\/articles\/(\d{1,20})$/)?.[1];
  const job = path.match(/^\/api\/jobs\/([\w-]{1,64})$/)?.[1];
  if (method === "GET" && path === "/api/math") return mathEndpoint(url, env);
  if (method === "GET" && path === "/api/state") {
    const [pending, list] = await Promise.all([jobs(env, false), env.DB.prepare(LIST).all()]);
    return json({ jobs: pending, articles: list.results });
  }
  if (method === "POST" && path === "/api/submit") return submit(request, env);
  if (method === "GET" && path === "/api/jobs") return json({ jobs: await jobs(env, true) });
  if (method === "GET" && job) {
    const found = (await jobs(env, true)).find((row) => row.id === job);
    return found ? json(found) : fail("No such import.", 404);
  }
  if (method === "DELETE" && job) {
    await env.DB.prepare("DELETE FROM jobs WHERE id = ? AND status != 'done'").bind(job).run();
    return json({ ok: true });
  }
  if (method === "GET" && path === "/api/articles") return json({ articles: (await env.DB.prepare(LIST).all()).results });
  if (method === "POST" && path === "/api/articles") return createArticle(request, env);
  if (method === "GET" && article) {
    const row = await env.DB.prepare(
      "SELECT id, title, subtitle, author, publication, url, date, words, html, added_at FROM articles WHERE id = ? AND deleted = 0",
    ).bind(article).first();
    return row ? json(row) : fail("No such article.", 404);
  }
  if (method === "DELETE" && article) {
    return (await deleteArticle(env, article)) ? json({ ok: true }) : fail("No such article.", 404);
  }
  if (method === "GET" && path === "/api/feed") return feed(url, env);
  if (path.startsWith("/api/passkeys")) {
    // Only a person signed in on the site may change how the site is signed in to.
    return who === "site" ? passkeys(request, env, url) : fail("Not allowed.", 403);
  }
  return fail("Not found.", 404);
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname;
    try {
      if (path === "/robots.txt") return new Response("User-agent: *\nDisallow: /\n", { headers: { "content-type": "text/plain" } });
      if (path.startsWith("/api/")) return await api(request, env, url);
      if (path === "/login" && request.method === "POST") return await login(request, env);
      if ((path === "/passkey/options" || path === "/passkey/login") && request.method === "POST") return await passkeyLogin(request, env, url);
      if (path === "/logout" && request.method === "POST") {
        if (!sameOrigin(request)) return new Response("Not allowed.", { status: 403 });
        return new Response(null, {
          status: 303,
          headers: { location: "/", "set-cookie": `${COOKIE}=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Lax` },
        });
      }
      if (request.method !== "GET" && request.method !== "HEAD") return new Response("Not found.", { status: 404 });

      const nonce = makeNonce();
      const signedIn = await hasSession(request, env);
      if (path === "/") return page(signedIn ? appPage(nonce) : loginPage(nonce, ""), nonce);
      const id = path.match(/^\/read\/(\d{1,20})$/)?.[1];
      if (id) {
        if (!signedIn) return new Response(null, { status: 303, headers: { location: "/" } });
        const row = await env.DB.prepare(
          "SELECT title, subtitle, author, publication, url, date, words, html FROM articles WHERE id = ? AND deleted = 0",
        ).bind(id).first<{ title: string; subtitle: string; author: string; publication: string; url: string; date: string; words: number; html: string }>();
        if (row) {
          const cachedMath = await lookupCachedMath(env, row.html);
          return page(readPage(nonce, row, cachedMath), nonce, 200, true);
        }
      }
      return new Response("Not found.", { status: 404 });
    } catch (error) {
      console.error("request failed", path, error instanceof Error ? error.message : error);
      return path.startsWith("/api/") ? fail("The server hit an error.", 500) : new Response("The server hit an error.", { status: 500 });
    }
  },
} satisfies ExportedHandler<Env>;
