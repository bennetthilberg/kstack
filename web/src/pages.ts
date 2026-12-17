import { decodeEntities, escapeHtml } from "./html.ts";

const BRAND_ICON = `<svg class="brand-mark" width="22" height="22" viewBox="0 0 24 24" fill="none" aria-hidden="true">
  <rect width="24" height="24" rx="7" fill="currentColor"/>
  <path d="M7.5 8.25h9M7.5 12h6.5M7.5 15.75h4.5" stroke="var(--brand-stroke)" stroke-width="1.8" stroke-linecap="round"/>
  <circle cx="16.75" cy="15.75" r="2.1" fill="var(--accent)"/>
</svg>`;

const BASE_STYLE = `
:root {
  color-scheme: light dark;
  --bg: #f6f6f3;
  --surface: #ffffff;
  --surface-hover: #fafaf7;
  --surface-subtle: #efefe9;
  --border: rgba(17, 18, 16, 0.085);
  --border-strong: rgba(17, 18, 16, 0.16);
  --ink: #111210;
  --muted: #5c5f58;
  --subtle: #888b83;
  --accent: #ddf344;
  --accent-hover: #d1ea2e;
  --accent-ink: #111210;
  --brand-stroke: #ffffff;
  --emerald: #10b981;
  --emerald-soft: rgba(16, 185, 129, 0.12);
  --emerald-ink: #047857;
  --danger: #dc2626;
  --danger-soft: rgba(220, 38, 38, 0.09);
  --shadow-sm: 0 1px 2px rgba(17, 18, 16, 0.04);
  --shadow-card: 0 1px 2px rgba(17, 18, 16, 0.04), 0 10px 28px -14px rgba(17, 18, 16, 0.10);
  --shadow-focus: 0 0 0 3px rgba(221, 243, 68, 0.55), 0 12px 30px -12px rgba(17, 18, 16, 0.12);
  --sans: -apple-system, BlinkMacSystemFont, "Inter", "SF Pro Text", "Segoe UI", system-ui, sans-serif;
  --display: -apple-system, BlinkMacSystemFont, "Inter", "SF Pro Display", "Segoe UI", system-ui, sans-serif;
  --mono: ui-monospace, "SF Mono", "JetBrains Mono", Menlo, monospace;
  --serif: "Iowan Old Style", "Charter", "Palatino Linotype", Georgia, serif;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #0e0f0d;
    --surface: #161714;
    --surface-hover: #1c1d1a;
    --surface-subtle: #21231f;
    --border: rgba(255, 255, 255, 0.085);
    --border-strong: rgba(255, 255, 255, 0.17);
    --ink: #f3f4f0;
    --muted: #9fa39a;
    --subtle: #71756c;
    --accent: #dcf244;
    --accent-hover: #e6f765;
    --accent-ink: #111210;
    --brand-stroke: #111210;
    --emerald: #34d399;
    --emerald-soft: rgba(52, 211, 153, 0.14);
    --emerald-ink: #6ee7b7;
    --danger: #f87171;
    --danger-soft: rgba(248, 113, 113, 0.14);
    --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.3);
    --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.35), 0 14px 32px -14px rgba(0, 0, 0, 0.55);
    --shadow-focus: 0 0 0 3px rgba(220, 242, 68, 0.32), 0 14px 32px -12px rgba(0, 0, 0, 0.6);
  }
}
* { box-sizing: border-box; }
html { -webkit-text-size-adjust: 100%; }
body {
  margin: 0;
  background: var(--bg);
  color: var(--ink);
  font: 15px/1.55 var(--sans);
  -webkit-font-smoothing: antialiased;
  text-rendering: optimizeLegibility;
}
main {
  max-width: 44rem;
  margin: 0 auto;
  padding: 1.75rem 1.25rem 5rem;
}
header.topbar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 1rem;
  margin-bottom: 2.5rem;
}
.brand {
  display: inline-flex;
  align-items: center;
  gap: 0.55rem;
  text-decoration: none;
  color: var(--ink);
  font: 600 0.95rem/1 var(--display);
  letter-spacing: -0.02em;
}
.brand-mark { display: block; flex: none; }
a { color: inherit; }
button, input, textarea { font: inherit; color: inherit; }
button { cursor: pointer; }
.btn-primary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.45rem;
  background: var(--accent);
  color: var(--accent-ink);
  border: 0;
  border-radius: 999px;
  padding: 0.58rem 1.15rem;
  font-weight: 600;
  font-size: 0.875rem;
  letter-spacing: -0.01em;
  box-shadow: var(--shadow-sm);
  transition: background-color 140ms ease, transform 120ms ease, opacity 140ms ease;
}
.btn-primary:hover:not(:disabled) { background: var(--accent-hover); }
.btn-primary:active:not(:disabled) { transform: scale(0.985); }
.btn-primary:disabled, .btn-secondary:disabled { opacity: 0.45; cursor: default; }
.btn-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.4rem;
  background: var(--surface);
  color: var(--ink);
  border: 1px solid var(--border-strong);
  border-radius: 999px;
  padding: 0.48rem 1rem;
  font-weight: 500;
  font-size: 0.85rem;
  letter-spacing: -0.01em;
  transition: background-color 140ms ease, border-color 140ms ease;
}
.btn-secondary:hover:not(:disabled) { background: var(--surface-hover); border-color: var(--ink); }
.btn-ghost {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  background: transparent;
  color: var(--muted);
  border: 0;
  border-radius: 999px;
  padding: 0.38rem 0.72rem;
  font-size: 0.825rem;
  font-weight: 500;
  text-decoration: none;
  transition: background-color 140ms ease, color 140ms ease;
}
.btn-ghost:hover { background: var(--surface-subtle); color: var(--ink); }
.btn-danger-ghost { color: var(--danger); background: var(--danger-soft); }
.btn-danger-ghost:hover { color: var(--danger); background: var(--danger-soft); }
:focus-visible { outline: 2px solid var(--ink); outline-offset: 2px; }
`;

const APP_STYLE = `
.hero { margin-bottom: 1.4rem; }
h1 {
  font: 600 1.85rem/1.15 var(--display);
  letter-spacing: -0.03em;
  margin: 0 0 0.4rem;
}
.lede { color: var(--muted); font-size: 0.96rem; margin: 0; }
.composer {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 20px;
  box-shadow: var(--shadow-card);
  overflow: hidden;
  transition: border-color 160ms ease, box-shadow 160ms ease;
}
.composer:focus-within {
  border-color: var(--border-strong);
  box-shadow: var(--shadow-focus);
}
.composer textarea {
  width: 100%;
  min-height: 7.5rem;
  max-height: 55vh;
  border: 0;
  background: transparent;
  padding: 1.15rem 1.25rem 0.75rem;
  resize: none;
  line-height: 1.55;
  font-size: 0.96rem;
  display: block;
}
.composer textarea::placeholder { color: var(--subtle); }
.composer textarea:focus { outline: none; }
.composer-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.7rem 0.85rem 0.75rem 1.25rem;
  border-top: 1px solid var(--border);
  background: var(--surface-hover);
}
.composer-meta {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-width: 0;
  flex: 1;
}
.pill {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.2rem 0.6rem;
  border-radius: 999px;
  font-size: 0.75rem;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  background: var(--surface-subtle);
  color: var(--muted);
  white-space: nowrap;
}
.pill-live { background: var(--emerald-soft); color: var(--emerald-ink); }
.hint { color: var(--subtle); font-size: 0.8rem; }
.error { color: var(--danger); font-size: 0.825rem; font-weight: 500; }
.error:empty { display: none; }
.section { margin-top: 2.35rem; }
.section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 0.75rem;
  padding: 0 0.15rem;
}
.section-title {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  font: 600 0.8rem/1 var(--display);
  letter-spacing: 0.01em;
  color: var(--muted);
  margin: 0;
}
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 16px;
  box-shadow: var(--shadow-sm);
  overflow: hidden;
}
ul.list { list-style: none; margin: 0; padding: 0; }
ul.list li {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 0.2rem 1rem;
  align-items: center;
  padding: 0.95rem 1.15rem;
  border-bottom: 1px solid var(--border);
  transition: background-color 120ms ease;
}
ul.list li:last-child { border-bottom: 0; }
ul.list li:hover { background: var(--surface-hover); }
li .row-main { min-width: 0; display: flex; flex-direction: column; gap: 0.22rem; }
li .title {
  font-weight: 550;
  font-size: 0.96rem;
  line-height: 1.35;
  letter-spacing: -0.01em;
  text-decoration: none;
  overflow-wrap: anywhere;
  color: var(--ink);
}
li a.title:hover { text-decoration: underline; text-decoration-thickness: 1.5px; text-underline-offset: 0.16em; }
li .meta {
  color: var(--muted);
  font-size: 0.81rem;
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}
li .meta.failed { color: var(--danger); }
li .side { justify-self: end; }
.working .title { display: inline-flex; align-items: center; gap: 0.5rem; }
.working .title::before {
  content: "";
  width: 0.5rem;
  height: 0.5rem;
  border-radius: 50%;
  background: var(--emerald);
  flex: none;
  box-shadow: 0 0 0 3px var(--emerald-soft);
  animation: pulse 1.4s ease-in-out infinite;
}
@keyframes pulse { 0%, 100% { opacity: 0.4; transform: scale(0.92); } 50% { opacity: 1; transform: scale(1); } }
@media (prefers-reduced-motion: reduce) { .working .title::before { animation: none; } }
.empty {
  color: var(--muted);
  font-size: 0.9rem;
  padding: 1.6rem 1.25rem;
  margin: 0;
  text-align: center;
}
.keys-footer {
  display: flex;
  flex-direction: row-reverse;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.8rem 1.15rem;
  border-top: 1px solid var(--border);
  background: var(--surface-hover);
}
.keys-footer:first-child { border-top: 0; }
.login-shell {
  min-height: calc(100svh - 4rem);
  display: grid;
  place-items: center;
}
.login-card {
  width: 100%;
  max-width: 24rem;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 22px;
  padding: 2rem 1.75rem;
  box-shadow: var(--shadow-card);
}
.login-card .brand { margin-bottom: 1.4rem; }
.login-card h1 { font-size: 1.45rem; margin-bottom: 0.3rem; }
.login-card .lede { font-size: 0.9rem; margin-bottom: 1.4rem; }
.login-card .btn-primary, .login-card .btn-secondary { width: 100%; padding: 0.68rem 1rem; }
.login-divider {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  margin: 1.35rem 0;
  color: var(--subtle);
  font-size: 0.78rem;
}
.login-divider::before, .login-divider::after {
  content: "";
  flex: 1;
  height: 1px;
  background: var(--border);
}
.field-label {
  display: block;
  font-size: 0.8rem;
  font-weight: 500;
  color: var(--muted);
  margin-bottom: 0.4rem;
}
input[type=password] {
  width: 100%;
  background: var(--bg);
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  padding: 0.65rem 0.85rem;
  font-size: 0.95rem;
  transition: border-color 140ms ease, box-shadow 140ms ease;
}
input[type=password]:focus {
  outline: none;
  border-color: var(--ink);
  box-shadow: 0 0 0 3px rgba(221, 243, 68, 0.45);
}
.login-submit { margin-top: 0.85rem; }
.login-card .error { margin-top: 0.65rem; display: block; }
@media (max-width: 520px) {
  main { padding: 1.25rem 0.95rem 4rem; }
  h1 { font-size: 1.55rem; }
  .composer-bar { padding: 0.65rem 0.75rem 0.7rem 0.95rem; }
}
`;

const READ_STYLE = `
main { max-width: 44rem; }
header.topbar { margin-bottom: 2rem; }
.read-actions { display: flex; align-items: center; gap: 0.4rem; }
.article-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 22px;
  padding: 2.5rem 2.75rem 3rem;
  box-shadow: var(--shadow-card);
}
h1 {
  font: 650 2rem/1.18 var(--display);
  letter-spacing: -0.03em;
  margin: 0 0 0.6rem;
}
.subtitle { font-size: 1.12rem; line-height: 1.45; color: var(--muted); margin: 0 0 0.9rem; }
.byline {
  color: var(--muted);
  font-size: 0.85rem;
  font-variant-numeric: tabular-nums;
  padding-bottom: 1.4rem;
  border-bottom: 1px solid var(--border);
  margin-bottom: 1.9rem;
  overflow-wrap: anywhere;
}
article {
  font: 1.07rem/1.72 var(--serif);
  color: var(--ink);
  overflow-wrap: break-word;
}
article p { margin: 0 0 1.15em; }
article h2 {
  font: 600 1.38rem/1.28 var(--display);
  letter-spacing: -0.02em;
  margin: 2.2rem 0 0.7rem;
}
article h3 {
  font: 600 1.12rem/1.32 var(--display);
  letter-spacing: -0.015em;
  margin: 1.7rem 0 0.55rem;
}
article h4 {
  font: 600 1rem/1.35 var(--display);
  margin: 1.4rem 0 0.45rem;
}
article a { text-underline-offset: 0.18em; text-decoration-thickness: 1px; text-decoration-color: var(--border-strong); }
article a:hover { text-decoration-color: var(--ink); }
article img { max-width: 100%; height: auto; display: block; margin: 0 auto; border-radius: 10px; }
article figure { margin: 1.8rem 0; }
article figcaption { color: var(--muted); font: 0.84rem/1.45 var(--sans); text-align: center; margin-top: 0.6rem; }
article blockquote {
  margin: 1.4rem 0;
  padding: 0.15rem 0 0.15rem 1.15rem;
  border-left: 2.5px solid var(--border-strong);
  color: var(--muted);
}
article pre {
  overflow-x: auto;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 0.95rem 1.1rem;
  font: 0.83rem/1.55 var(--mono);
  margin: 1.4rem 0;
}
article code {
  font-family: var(--mono);
  font-size: 0.85em;
  background: var(--surface-subtle);
  padding: 0.12em 0.36em;
  border-radius: 5px;
}
article pre code { background: transparent; padding: 0; border-radius: 0; font-size: 1em; }
article table { border-collapse: collapse; width: 100%; font: 0.9rem/1.5 var(--sans); margin: 1.5rem 0; }
article th, article td { border: 1px solid var(--border); padding: 0.5rem 0.7rem; text-align: left; vertical-align: top; }
article th { background: var(--surface-hover); font-weight: 600; }
article hr { border: 0; border-top: 1px solid var(--border); margin: 2.2rem 0; }
article ul, article ol { padding-left: 1.45rem; margin: 0 0 1.15em; }
article li { margin-bottom: 0.42em; }
article .math-display {
  display: block;
  text-align: center;
  margin: 1.4rem 0;
  padding: 0.4rem 0;
  overflow-x: auto;
  overflow-y: hidden;
  max-width: 100%;
}
article .math-display svg { max-width: 100%; height: auto; display: inline-block; vertical-align: middle; }
article .math-inline { display: inline; }
article .math-inline svg { display: inline-block; max-width: 100%; }
article .math-fallback { font-family: var(--mono); font-size: 0.86em; color: var(--muted); }
article .footnote-anchor { font: 600 0.72em/1 var(--sans); vertical-align: super; text-decoration: none; margin-left: 0.1em; color: var(--muted); }
article .footnote { display: grid; grid-template-columns: 1.6rem 1fr; font: 0.88rem/1.55 var(--sans); color: var(--muted); }
article .footnote:first-of-type { border-top: 1px solid var(--border); margin-top: 2.5rem; padding-top: 1.1rem; }
article .footnote p { margin: 0 0 0.6rem; }
@media (max-width: 640px) {
  .article-card { padding: 1.5rem 1.25rem 2rem; border-radius: 16px; }
  h1 { font-size: 1.6rem; }
}
`;

function shell(title: string, nonce: string, style: string, body: string, script = ""): string {
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow">
<title>${escapeHtml(title)}</title>
<style nonce="${nonce}">${BASE_STYLE}${style}</style>
</head>
<body>
<main>
${body}
</main>
${script ? `<script nonce="${nonce}">${script}</script>` : ""}
</body>
</html>`;
}

const CODEC = `
function b64(buffer) {
  return btoa(String.fromCharCode(...new Uint8Array(buffer))).replace(/\\+/g, "-").replace(/\\//g, "_").replace(/=+$/, "");
}
function bytes(text) {
  return Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (char) => char.charCodeAt(0));
}
`;

const LOGIN_SCRIPT = `${CODEC}
const button = document.getElementById("passkey");
const problem = document.getElementById("passkey-problem");
async function post(path, body) {
  const response = await fetch(path, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body || {}) });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(data.error || "Something went wrong.");
  return data;
}
if (window.PublicKeyCredential) {
  document.getElementById("passkey-row").hidden = false;
  button.addEventListener("click", async () => {
    problem.textContent = "";
    button.disabled = true;
    try {
      const options = await post("/passkey/options");
      const credential = await navigator.credentials.get({
        publicKey: { challenge: bytes(options.challenge), rpId: options.rpId, userVerification: "required" },
      });
      const response = credential.response;
      await post("/passkey/login", {
        id: credential.id,
        clientDataJSON: b64(response.clientDataJSON),
        authenticatorData: b64(response.authenticatorData),
        signature: b64(response.signature),
      });
      location.replace("/");
    } catch (error) {
      if (error.name !== "NotAllowedError" && error.name !== "AbortError") problem.textContent = error.message;
    } finally {
      button.disabled = false;
    }
  });
}
`;

export function loginPage(nonce: string, error: string): string {
  return shell(
    "Sign in · kstack",
    nonce,
    APP_STYLE,
    `<div class="login-shell">
  <div class="login-card">
    <div class="brand">${BRAND_ICON}<span>kstack</span></div>
    <h1>Send to Kindle</h1>
    <p class="lede">Sign in to manage your reading queue.</p>
    <div id="passkey-row" hidden>
      <button id="passkey" class="btn-primary" type="button">Sign in with passkey</button>
      <span id="passkey-problem" class="error" role="alert"></span>
      <div class="login-divider">or password</div>
    </div>
    <form method="post" action="/login">
      <input type="text" name="username" value="kstack" autocomplete="username" hidden>
      <label class="field-label" for="password">Password</label>
      <input id="password" name="password" type="password" autocomplete="current-password" required autofocus>
      ${error ? `<span class="error" role="alert">${escapeHtml(error)}</span>` : ""}
      <div class="login-submit"><button class="btn-secondary" type="submit">Sign in</button></div>
    </form>
  </div>
</div>`,
    LOGIN_SCRIPT,
  );
}

const APP_SCRIPT = `${CODEC}
const form = document.getElementById("add");
const input = document.getElementById("input");
const send = document.getElementById("send");
const problem = document.getElementById("problem");
const statusPill = document.getElementById("input-status");
const jobsSection = document.getElementById("jobs-section");
const jobsList = document.getElementById("jobs");
const library = document.getElementById("library");
const countBadge = document.getElementById("library-count");
let timer = 0;
let shown = "";

function node(tag, className, text) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}

function day(ms) {
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function resizeInput() {
  input.style.height = "auto";
  input.style.height = Math.min(input.scrollHeight, window.innerHeight * 0.52) + "px";
  const value = input.value.trim();
  if (!value) {
    statusPill.className = "hint";
    statusPill.textContent = "⌘↵ to send";
    return;
  }
  const single = !/\\s/.test(value);
  if (single && (/^https?:\\/\\//i.test(value) || /^[\\w-]+(\\.[\\w-]+)+(\\/|$)/.test(value))) {
    statusPill.className = "pill pill-live";
    statusPill.textContent = "Link ready";
  } else {
    const words = value.split(/\\s+/).filter(Boolean).length;
    statusPill.className = "pill";
    statusPill.textContent = words.toLocaleString() + (words === 1 ? " word" : " words");
  }
}

async function call(path, options) {
  const response = await fetch(path, options);
  if (response.status === 401) { location.reload(); throw new Error("Signed out."); }
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(data.error || "Something went wrong.");
  return data;
}

function confirmRemove(button, onConfirm) {
  let resetTimer = 0;
  button.addEventListener("click", async () => {
    if (button.dataset.armed !== "1") {
      button.dataset.armed = "1";
      button.textContent = "Confirm remove";
      button.classList.add("btn-danger-ghost");
      resetTimer = setTimeout(() => {
        button.dataset.armed = "";
        button.textContent = "Remove";
        button.classList.remove("btn-danger-ghost");
      }, 4000);
      return;
    }
    clearTimeout(resetTimer);
    button.disabled = true;
    await onConfirm();
  });
}

function render(state) {
  const key = JSON.stringify(state);
  if (key === shown) return;
  shown = key;

  jobsList.replaceChildren();
  for (const job of state.jobs) {
    const item = node("li", job.status === "failed" ? "" : "working");
    const main = node("div", "row-main");
    main.append(node("span", "title", job.label));
    main.append(node("span", job.status === "failed" ? "meta failed" : "meta", job.status === "failed" ? job.detail : (job.detail || "Starting…")));
    item.append(main);
    if (job.status === "failed") {
      const side = node("span", "side");
      const dismiss = node("button", "btn-ghost", "Dismiss");
      dismiss.type = "button";
      dismiss.addEventListener("click", async () => { await call("/api/jobs/" + job.id, { method: "DELETE" }); refresh(); });
      side.append(dismiss);
      item.append(side);
    }
    jobsList.append(item);
  }
  jobsSection.hidden = state.jobs.length === 0;

  countBadge.textContent = String(state.articles.length);
  countBadge.hidden = state.articles.length === 0;
  library.replaceChildren();
  if (state.articles.length === 0) {
    library.append(node("p", "empty", "Nothing queued yet. Articles you add appear in Saved on your Kindle over Wi-Fi."));
  } else {
    for (const article of state.articles) {
      const item = node("li");
      const main = node("div", "row-main");
      const title = node("a", "title", article.title);
      title.href = "/read/" + article.id;
      const parts = [article.author, article.publication, article.words.toLocaleString() + " words", day(article.added_at)].filter(Boolean);
      main.append(title, node("span", "meta", parts.join(" · ")));
      if (article.note) main.append(node("span", "meta failed", article.note));
      const side = node("span", "side");
      const remove = node("button", "btn-ghost", "Remove");
      remove.type = "button";
      confirmRemove(remove, async () => {
        await call("/api/articles/" + article.id, { method: "DELETE" });
        refresh();
      });
      side.append(remove);
      item.append(main, side);
      library.append(item);
    }
  }
}

async function refresh() {
  clearTimeout(timer);
  try {
    const state = await call("/api/state");
    render(state);
    if (state.jobs.some((job) => job.status !== "failed")) timer = setTimeout(refresh, 2500);
  } catch {
    timer = setTimeout(refresh, 8000);
  }
}

input.addEventListener("input", () => {
  problem.textContent = "";
  resizeInput();
});
form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const value = input.value.trim();
  if (!value) return;
  send.disabled = true;
  problem.textContent = "";
  try {
    await call("/api/submit", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ input: value }) });
    input.value = "";
    resizeInput();
    refresh();
  } catch (error) {
    problem.textContent = error.message;
  } finally {
    send.disabled = false;
  }
});
input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) form.requestSubmit();
});
document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });
resizeInput();
refresh();

const keys = document.getElementById("keys");
const addKey = document.getElementById("add-key");
const keyProblem = document.getElementById("key-problem");

function deviceName() {
  const agent = navigator.userAgent;
  const device = /iPhone/.test(agent) ? "iPhone" : /iPad/.test(agent) ? "iPad" : /Android/.test(agent) ? "Android" : /Mac/.test(agent) ? "Mac" : /Windows/.test(agent) ? "Windows" : /Linux/.test(agent) ? "Linux" : "Device";
  const browser = /Edg\\//.test(agent) ? "Edge" : /Firefox\\//.test(agent) ? "Firefox" : /Chrome\\//.test(agent) ? "Chrome" : /Safari\\//.test(agent) ? "Safari" : "";
  return browser ? device + " · " + browser : device;
}

async function showKeys() {
  const data = await call("/api/passkeys");
  keys.replaceChildren();
  for (const key of data.passkeys) {
    const item = node("li");
    const main = node("div", "row-main");
    const used = key.last_used ? "last used " + day(key.last_used) : "not used yet";
    main.append(node("span", "title", key.name), node("span", "meta", "Added " + day(key.created_at) + " · " + used));
    const side = node("span", "side");
    const remove = node("button", "btn-ghost", "Remove");
    remove.type = "button";
    confirmRemove(remove, async () => {
      await call("/api/passkeys/" + key.id, { method: "DELETE" });
      showKeys();
    });
    side.append(remove);
    item.append(main, side);
    keys.append(item);
  }
}

if (window.PublicKeyCredential) {
  document.getElementById("keys-section").hidden = false;
  showKeys();
  addKey.addEventListener("click", async () => {
    keyProblem.textContent = "";
    addKey.disabled = true;
    try {
      const json = { method: "POST", headers: { "content-type": "application/json" } };
      const options = await call("/api/passkeys/options", { ...json, body: "{}" });
      const credential = await navigator.credentials.create({
        publicKey: {
          challenge: bytes(options.challenge),
          rp: { id: location.hostname, name: "kstack" },
          user: { id: new TextEncoder().encode("kstack-owner"), name: "kstack", displayName: "kstack" },
          pubKeyCredParams: [{ type: "public-key", alg: -7 }, { type: "public-key", alg: -257 }],
          authenticatorSelection: { residentKey: "required", userVerification: "required" },
          excludeCredentials: options.exclude.map((id) => ({ type: "public-key", id: bytes(id) })),
          attestation: "none",
        },
      });
      const response = credential.response;
      await call("/api/passkeys", { ...json, body: JSON.stringify({
        id: credential.id,
        clientDataJSON: b64(response.clientDataJSON),
        authenticatorData: b64(response.getAuthenticatorData()),
        publicKey: b64(response.getPublicKey()),
        alg: response.getPublicKeyAlgorithm(),
        name: deviceName(),
      }) });
      showKeys();
    } catch (error) {
      if (error.name === "InvalidStateError") keyProblem.textContent = "This device already has a passkey.";
      else if (error.name !== "NotAllowedError" && error.name !== "AbortError") keyProblem.textContent = error.message;
    } finally {
      addKey.disabled = false;
    }
  });
}
`;

export function appPage(nonce: string): string {
  return shell(
    "kstack",
    nonce,
    APP_STYLE,
    `<header class="topbar">
  <span class="brand">${BRAND_ICON}<span>kstack</span></span>
  <form method="post" action="/logout"><button class="btn-ghost" type="submit">Sign out</button></form>
</header>
<div class="hero">
  <h1>Send to Kindle</h1>
  <p class="lede">Paste a link or article text. Cleaned up and synced to Saved.</p>
</div>
<form id="add" class="composer">
  <textarea id="input" aria-label="A link or the text of an article" placeholder="Paste a URL or article text…" autofocus></textarea>
  <div class="composer-bar">
    <div class="composer-meta">
      <span id="input-status" class="hint">⌘↵ to send</span>
      <span id="problem" class="error" role="alert"></span>
    </div>
    <button id="send" class="btn-primary" type="submit">Add to Kindle <span aria-hidden="true">→</span></button>
  </div>
</form>
<section id="jobs-section" class="section" hidden>
  <div class="section-head"><h2 class="section-title">In progress</h2></div>
  <div class="card"><ul id="jobs" class="list"></ul></div>
</section>
<section class="section">
  <div class="section-head">
    <h2 class="section-title">On your Kindle <span id="library-count" class="pill" hidden></span></h2>
  </div>
  <div class="card"><ul id="library" class="list"></ul></div>
</section>
<section id="keys-section" class="section" hidden>
  <div class="section-head"><h2 class="section-title">Passkeys</h2></div>
  <div class="card">
    <ul id="keys" class="list"></ul>
    <div class="keys-footer">
      <button id="add-key" class="btn-secondary" type="button">Add passkey</button>
      <span id="key-problem" class="error" role="alert"></span>
    </div>
  </div>
</section>`,
    APP_SCRIPT,
  );
}

type Readable = { title: string; subtitle: string; author: string; publication: string; url: string; date: string; words: number; html: string };

const DISPLAY_MATH_RE = /<div class="latex-rendered" data-attrs="([^"]*)"><\/div>/g;
const INLINE_MATH_RE = /<span class="latex-inline" data-attrs="([^"]*)">[\s\S]*?<\/span>/g;

function parsePersistentExpression(attrs: string): string {
  try {
    return ((JSON.parse(decodeEntities(attrs)) as { persistentExpression?: string }).persistentExpression ?? "").trim();
  } catch {
    return "";
  }
}

export function extractMathExpressions(html: string): Array<{ tex: string; display: boolean }> {
  const seen = new Set<string>();
  const items: Array<{ tex: string; display: boolean }> = [];
  for (const match of html.matchAll(DISPLAY_MATH_RE)) {
    const tex = parsePersistentExpression(match[1]);
    const key = `1:${tex}`;
    if (tex && !seen.has(key)) {
      seen.add(key);
      items.push({ tex, display: true });
    }
  }
  for (const match of html.matchAll(INLINE_MATH_RE)) {
    const tex = parsePersistentExpression(match[1]);
    const key = `0:${tex}`;
    if (tex && !seen.has(key)) {
      seen.add(key);
      items.push({ tex, display: false });
    }
  }
  return items;
}

// Render cached math inline as crisp MathJax SVG; mark uncached formulas for progressive hydration.
function showMath(html: string, cached: Map<string, string>): string {
  return html
    .replace(DISPLAY_MATH_RE, (whole, attrs: string) => {
      const tex = parsePersistentExpression(attrs);
      if (!tex) return whole;
      const svg = cached.get(`1:${tex}`);
      if (svg) return `<div class="math-display">${svg}</div>`;
      return `<div class="math-display" data-tex="${escapeHtml(tex)}" data-display="1"><code class="math-fallback">${escapeHtml(tex)}</code></div>`;
    })
    .replace(INLINE_MATH_RE, (whole, attrs: string) => {
      const tex = parsePersistentExpression(attrs);
      if (!tex) return whole;
      const svg = cached.get(`0:${tex}`);
      if (svg) return `<span class="math-inline">${svg}</span>`;
      return `<span class="math-inline" data-tex="${escapeHtml(tex)}" data-display="0"><code class="math-fallback">${escapeHtml(tex)}</code></span>`;
    });
}

const READ_SCRIPT = `
const nodes = [...document.querySelectorAll("[data-tex]")];
if (nodes.length > 0) {
  const groups = new Map();
  for (const el of nodes) {
    const key = (el.dataset.display || "0") + ":" + el.dataset.tex;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(el);
  }
  const queue = [...groups.values()];
  async function worker() {
    while (queue.length > 0) {
      const list = queue.shift();
      const first = list[0];
      try {
        const params = new URLSearchParams({ tex: first.dataset.tex, display: first.dataset.display || "0" });
        const response = await fetch("/api/math?" + params.toString());
        if (!response.ok) continue;
        const data = await response.json();
        if (!data.svg) continue;
        for (const el of list) {
          el.innerHTML = data.svg;
          el.removeAttribute("data-tex");
        }
      } catch {}
    }
  }
  Promise.all(Array.from({ length: Math.min(3, queue.length) }, worker));
}
`;

export function readPage(nonce: string, article: Readable, cachedMath: Map<string, string> = new Map()): string {
  const byline = [article.author, article.publication, article.date, `${article.words.toLocaleString("en-US")} words`]
    .filter(Boolean)
    .map(escapeHtml)
    .join(" · ");
  const source = /^https?:\/\//.test(article.url)
    ? `<a class="btn-ghost" href="${escapeHtml(article.url)}" rel="noreferrer noopener">Original ↗</a>`
    : "";
  const renderedHtml = showMath(article.html, cachedMath);
  const needsHydration = renderedHtml.includes("data-tex=");
  return shell(
    `${article.title} · kstack`,
    nonce,
    READ_STYLE,
    `<header class="topbar">
  <a class="btn-ghost" href="/">← Library</a>
  <div class="read-actions">${source}<span class="pill">Preview</span></div>
</header>
<div class="article-card">
  <h1>${escapeHtml(article.title)}</h1>
  ${article.subtitle ? `<p class="subtitle">${escapeHtml(article.subtitle)}</p>` : ""}
  <div class="byline">${byline}</div>
  <article>
${renderedHtml}
  </article>
</div>`,
    needsHydration ? READ_SCRIPT : "",
  );
}
