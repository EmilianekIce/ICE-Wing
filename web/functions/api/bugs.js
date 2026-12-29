// Only this route uses Pages Functions. Game assets never go through D1.
const PAGE = 20;
const MAX_BYTES = 24 * 1024;
const COOLDOWN = 60;
const encoder = new TextEncoder();

function json(body, status = 200, headers = {}) {
  return Response.json(body, {status, headers: {
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
    ...headers,
  }});
}

async function list(db, url) {
  const before = url.searchParams.get("before");
  if (before !== null && (!/^[1-9]\d*$/.test(before) || !Number.isSafeInteger(Number(before)))) {
    return json({error: "Invalid page."}, 400);
  }
  // Both the first page and older pages seek by the integer primary key.
  const {results} = await db.prepare(
    "SELECT id, title, description, createdAt FROM reports WHERE id < ? ORDER BY id DESC LIMIT ?"
  ).bind(Number(before ?? Number.MAX_SAFE_INTEGER), PAGE + 1).all();
  const reports = results.slice(0, PAGE);
  return json({reports, next: results.length > PAGE ? reports.at(-1).id : null});
}

async function parse(request) {
  const reader = request.body?.getReader();
  if (!reader) return null;
  const buffer = new Uint8Array(MAX_BYTES);
  let length = 0;
  while (true) {
    const {value, done} = await reader.read();
    if (done) break;
    if (length + value.length > MAX_BYTES) {
      await reader.cancel();
      return null;
    }
    buffer.set(value, length);
    length += value.length;
  }
  try {
    return JSON.parse(new TextDecoder("utf-8", {fatal: true}).decode(buffer.subarray(0, length)));
  } catch {
    return null;
  }
}

function field(value, max) {
  if (typeof value !== "string") return "";
  const text = value.replace(/\r\n?/g, "\n").trim();
  if ([...text].length > max || /[\p{Cs}\x00-\x08\x0b-\x1f\x7f\u202a-\u202e\u2066-\u2069]/u.test(text)) return "";
  return text;
}

async function publish(request, db, url) {
  const origin = request.headers.get("Origin");
  if (origin && origin !== url.origin) return json({error: "Invalid origin."}, 403);
  if (request.headers.get("Content-Type")?.split(";")[0].trim().toLowerCase() !== "application/json") {
    return json({error: "Expected JSON."}, 415);
  }
  if (Number(request.headers.get("Content-Length")) > MAX_BYTES) {
    return json({error: "Report too large."}, 413);
  }
  const data = await parse(request);
  const title = field(data?.title, 120);
  const description = field(data?.description, 3000);
  if (!title || !description || /[\n\t]/.test(title) || Object.keys(data).length !== 2) {
    return json({error: "Enter a short title and describe the problem."}, 400);
  }

  const fingerprint = await crypto.subtle.digest("SHA-256", encoder.encode(JSON.stringify([title, description])));
  const duplicate = () => json({error: "This report is already on the list."}, 409);
  const {secret, seen} = await db.prepare(
    "SELECT secret, EXISTS(SELECT 1 FROM reports WHERE fingerprint = ?) AS seen FROM settings WHERE id = 1"
  ).bind(fingerprint).first();
  if (seen) return duplicate();

  // Never save IP addresses, headers, player identifiers or a link from tag to report.
  const ip = request.headers.get("CF-Connecting-IP") ?? "local";
  const key = await crypto.subtle.importKey("raw", encoder.encode(secret), {name: "HMAC", hash: "SHA-256"}, false, ["sign"]);
  const tag = await crypto.subtle.sign("HMAC", key, encoder.encode(ip));
  const [, claim] = await db.batch([
    db.prepare("DELETE FROM cooldowns WHERE expires <= unixepoch()"),
    db.prepare("INSERT OR IGNORE INTO cooldowns VALUES (?, unixepoch() + ?)").bind(tag, COOLDOWN),
  ]);
  if (!claim.meta.changes) {
    return json({error: "Please wait a minute before posting again."}, 429, {"Retry-After": String(COOLDOWN)});
  }
  const report = await db.prepare(
    "INSERT INTO reports (title, description, fingerprint) VALUES (?, ?, ?) " +
    "ON CONFLICT(fingerprint) DO NOTHING RETURNING id, title, description, createdAt"
  ).bind(title, description, fingerprint).first();
  return report ? json(report, 201) : duplicate();
}

export async function onRequest({request, env}) {
  const url = new URL(request.url);
  try {
    if (request.method === "GET") return await list(env.BUGS, url);
    if (request.method === "POST") return await publish(request, env.BUGS, url);
    return json({error: "Method not allowed."}, 405, {Allow: "GET, POST"});
  } catch {
    return json({error: "Bug reports are temporarily unavailable."}, 503);
  }
}
