import type { Env } from "./store.ts";

// Passkeys are WebAuthn credentials. The browser holds the private key; this file keeps
// the public key and checks the signature the browser sends when signing in.

const encoder = new TextEncoder();
const CHALLENGE_LIFE = 5 * 60_000;
const USER_PRESENT = 0x01;
const USER_VERIFIED = 0x04;

type Purpose = "register" | "login";

export class PasskeyError extends Error {}

function toBase64Url(bytes: ArrayBuffer | Uint8Array): string {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  return btoa(String.fromCharCode(...view)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64Url(value: unknown): Uint8Array {
  if (typeof value !== "string" || !/^[\w-]{1,8192}$/.test(value)) throw new PasskeyError("The passkey response is malformed.");
  try {
    return Uint8Array.from(atob(value.replace(/-/g, "+").replace(/_/g, "/")), (char) => char.charCodeAt(0));
  } catch {
    throw new PasskeyError("The passkey response is malformed.");
  }
}

async function mac(env: Env, value: string): Promise<string> {
  const key = await crypto.subtle.importKey("raw", encoder.encode(env.SESSION_KEY), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return toBase64Url(await crypto.subtle.sign("HMAC", key, encoder.encode(value)));
}

/** A challenge the server can recognize later without storing it: expiry, random bytes, and a MAC over both. */
export async function newChallenge(env: Env, purpose: Purpose): Promise<string> {
  const body = `${Date.now() + CHALLENGE_LIFE}.${toBase64Url(crypto.getRandomValues(new Uint8Array(24)))}`;
  return toBase64Url(encoder.encode(`${body}.${await mac(env, `challenge:${purpose}:${body}`)}`));
}

async function spendChallenge(env: Env, purpose: Purpose, encoded: unknown): Promise<void> {
  const text = new TextDecoder().decode(fromBase64Url(encoded));
  const match = text.match(/^((\d+)\.[\w-]+)\.([\w-]+)$/);
  const expires = match ? Number(match[2]) : 0;
  if (!match || expires < Date.now()) throw new PasskeyError("That sign-in attempt expired. Try again.");
  const expected = encoder.encode(await mac(env, `challenge:${purpose}:${match[1]}`));
  const given = encoder.encode(match[3]);
  if (expected.byteLength !== given.byteLength || !crypto.subtle.timingSafeEqual(expected, given)) {
    throw new PasskeyError("That sign-in attempt is not valid.");
  }
  // Each challenge works once. Recording it only after the MAC checks out means strangers cannot fill the table.
  const now = Date.now();
  const [, spent] = await env.DB.batch([
    env.DB.prepare("DELETE FROM challenges WHERE expires < ?").bind(now),
    env.DB.prepare("INSERT OR IGNORE INTO challenges (value, expires) VALUES (?, ?)").bind(match[1], expires),
  ]);
  if (spent.meta.changes !== 1) throw new PasskeyError("That sign-in attempt was already used.");
}

async function checkClientData(env: Env, purpose: Purpose, encoded: unknown, origin: string): Promise<Uint8Array> {
  const bytes = fromBase64Url(encoded);
  let data: { type?: unknown; challenge?: unknown; origin?: unknown; crossOrigin?: unknown };
  try {
    data = JSON.parse(new TextDecoder().decode(bytes));
  } catch {
    throw new PasskeyError("The passkey response is malformed.");
  }
  if (data.type !== (purpose === "register" ? "webauthn.create" : "webauthn.get")) throw new PasskeyError("The passkey response is the wrong kind.");
  if (data.origin !== origin || data.crossOrigin === true) throw new PasskeyError("The passkey was used on a different site.");
  await spendChallenge(env, purpose, data.challenge);
  return bytes;
}

async function checkAuthenticatorData(encoded: unknown, host: string): Promise<{ bytes: Uint8Array; counter: number }> {
  const bytes = fromBase64Url(encoded);
  if (bytes.byteLength < 37) throw new PasskeyError("The passkey response is malformed.");
  const expected = new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(host)));
  if (!crypto.subtle.timingSafeEqual(expected, bytes.slice(0, 32))) throw new PasskeyError("The passkey belongs to a different site.");
  const flags = bytes[32];
  // User verification is the fingerprint, face, or device PIN check. Without it a passkey is only proof of holding the device.
  if (!(flags & USER_PRESENT) || !(flags & USER_VERIFIED)) throw new PasskeyError("The passkey did not confirm it was you.");
  return { bytes, counter: new DataView(bytes.buffer, bytes.byteOffset + 33, 4).getUint32(0) };
}

function importKey(spki: Uint8Array, alg: number): Promise<CryptoKey> {
  if (alg === -7) return crypto.subtle.importKey("spki", spki, { name: "ECDSA", namedCurve: "P-256" }, false, ["verify"]);
  if (alg === -257) return crypto.subtle.importKey("spki", spki, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, ["verify"]);
  throw new PasskeyError("This kind of passkey is not supported.");
}

// WebAuthn sends ECDSA signatures as ASN.1 DER; WebCrypto wants the two 32-byte numbers side by side.
function rawSignature(der: Uint8Array): Uint8Array {
  const fail = () => new PasskeyError("The passkey signature is malformed.");
  let offset = 0;
  if (der[offset++] !== 0x30) throw fail();
  if (der[offset++] & 0x80) throw fail();
  const out = new Uint8Array(64);
  for (let part = 0; part < 2; part += 1) {
    if (der[offset++] !== 0x02) throw fail();
    const length = der[offset++];
    if (length === undefined || length > 33 || offset + length > der.byteLength) throw fail();
    let number = der.slice(offset, offset + length);
    offset += length;
    while (number.byteLength > 32 && number[0] === 0) number = number.slice(1);
    if (number.byteLength > 32) throw fail();
    out.set(number, part * 32 + (32 - number.byteLength));
  }
  return out;
}

export async function registrationOptions(env: Env) {
  const existing = await env.DB.prepare("SELECT id FROM passkeys").all<{ id: string }>();
  return { challenge: await newChallenge(env, "register"), exclude: existing.results.map((row) => row.id) };
}

export async function register(env: Env, body: Record<string, unknown>, origin: string, host: string): Promise<{ id: string; name: string }> {
  await checkClientData(env, "register", body.clientDataJSON, origin);
  const { counter } = await checkAuthenticatorData(body.authenticatorData, host);
  const id = toBase64Url(fromBase64Url(body.id));
  const alg = Number(body.alg);
  const spki = fromBase64Url(body.publicKey);
  // The caller is already signed in, so its word for the public key is enough; importing it proves it is usable.
  await importKey(spki, alg).catch(() => {
    throw new PasskeyError("This kind of passkey is not supported.");
  });
  const count = await env.DB.prepare("SELECT COUNT(*) AS n FROM passkeys").first<{ n: number }>();
  if ((count?.n ?? 0) >= 20) throw new PasskeyError("There are already 20 passkeys. Remove one first.");
  const name = (typeof body.name === "string" ? body.name : "").replace(/\s+/g, " ").trim().slice(0, 60) || "Passkey";
  await env.DB.prepare("INSERT INTO passkeys (id, public_key, alg, name, counter, created_at) VALUES (?, ?, ?, ?, ?, ?)")
    .bind(id, toBase64Url(spki), alg, name, counter, Date.now())
    .run()
    .catch(() => {
      throw new PasskeyError("That passkey is already registered.");
    });
  return { id, name };
}

/** Check a sign-in assertion. Resolves when the passkey is one of ours and its signature is good. */
export async function verifyLogin(env: Env, body: Record<string, unknown>, origin: string, host: string): Promise<void> {
  const clientData = await checkClientData(env, "login", body.clientDataJSON, origin);
  const { bytes: authenticatorData, counter } = await checkAuthenticatorData(body.authenticatorData, host);
  const id = toBase64Url(fromBase64Url(body.id));
  const row = await env.DB.prepare("SELECT public_key, alg, counter FROM passkeys WHERE id = ?").bind(id)
    .first<{ public_key: string; alg: number; counter: number }>();
  if (!row) throw new PasskeyError("This passkey is not registered here.");

  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", clientData));
  const signed = new Uint8Array(authenticatorData.byteLength + hash.byteLength);
  signed.set(authenticatorData);
  signed.set(hash, authenticatorData.byteLength);
  const signature = fromBase64Url(body.signature);
  const key = await importKey(fromBase64Url(row.public_key), row.alg);
  const good = row.alg === -7
    ? await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, key, rawSignature(signature), signed)
    : await crypto.subtle.verify("RSASSA-PKCS1-v1_5", key, signature, signed);
  if (!good) throw new PasskeyError("The passkey signature did not check out.");
  // A counter that goes backwards means the key was copied. Synced passkeys always report zero, which is fine.
  if (counter !== 0 && counter <= row.counter) throw new PasskeyError("This passkey looks like a copy and was refused.");
  await env.DB.prepare("UPDATE passkeys SET counter = ?, last_used = ? WHERE id = ?").bind(counter, Date.now(), id).run();
}
