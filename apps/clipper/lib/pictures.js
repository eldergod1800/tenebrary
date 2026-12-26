// SPDX-License-Identifier: GPL-3.0-or-later
// Fetches a clip's pictures, so the note keeps them. Only with the user's
// permission for all sites, because pictures often sit on another one.
const MAX_COUNT = 40;
const MAX_EACH = 15e6;
const MAX_TOTAL = 25e6; // as sent
const KEEP_BELOW = 1.5e6; // bigger ones are scaled down
const MAX_SIDE = 1600;

function kind(b) {
  const s = String.fromCharCode(...b.slice(0, 12));
  if (s.startsWith("\x89PNG")) return "png";
  if (s.startsWith("\xff\xd8\xff")) return "jpeg";
  if (s.startsWith("GIF8")) return "gif";
  if (s.startsWith("RIFF") && s.slice(8) === "WEBP") return "webp";
  return "";
}

function base64(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

async function limited(answer) {
  const reader = answer.body.getReader(), parts = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > MAX_EACH) { await reader.cancel(); throw new Error("too big"); }
    parts.push(value);
  }
  return new Blob(parts, { type: answer.headers.get("content-type") || "" });
}

async function shrink(blob) {
  const bitmap = await createImageBitmap(blob);
  const scale = Math.min(1, MAX_SIDE / Math.max(bitmap.width, bitmap.height));
  const canvas = new OffscreenCanvas(Math.max(1, Math.round(bitmap.width * scale)), Math.max(1, Math.round(bitmap.height * scale)));
  canvas.getContext("2d").drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  const small = await canvas.convertToBlob({ type: "image/webp", quality: 0.85 });
  return new Uint8Array(await small.arrayBuffer());
}

/** Loopback, or an address inside a home or office network. */
export function local(host) {
  host = host.toLowerCase().replace(/\.$/, "");
  if (host === "localhost" || host.endsWith(".localhost")) return "loopback";
  const v4 = host.match(/^(\d+)\.(\d+)\.\d+\.\d+$/); // new URL() writes every form of IPv4 like this
  if (v4) {
    const a = +v4[1], b = +v4[2];
    if (a === 127 || a === 0) return "loopback";
    return a === 10 || (a === 172 && b >= 16 && b < 32) || (a === 192 && b === 168) || (a === 169 && b === 254) || (a === 100 && b >= 64 && b < 128) ? "private" : "";
  }
  if (!host.startsWith("[")) return "";
  if (host === "[::]" || host === "[::1]" || host.startsWith("[::ffff:")) return "loopback";
  return /^\[f[cd]|^\[fe[89ab]/.test(host) ? "private" : "";
}

// A page may use its own site, and a page on the home network others there.
function allowed(u, page) {
  const at = u.protocol === "data:" || u.origin === page ? "" : local(u.hostname);
  if (at === "loopback" || (at && !local(new URL(page).hostname))) throw new Error("not on the web");
}

async function get(u, page) {
  const options = { signal: AbortSignal.timeout(10000) };
  // Cookies only for the page's own site, and never along a redirect: a page
  // must not make the extension do signed-in requests to other sites.
  if (u.origin === page) {
    try { return await fetch(u, { ...options, credentials: "include", redirect: "error" }); } catch { /* maybe redirected: without cookies */ }
  }
  return fetch(u, { ...options, credentials: "omit" });
}

async function one(url, page) {
  const u = new URL(url);
  if (!["http:", "https:", "data:"].includes(u.protocol)) throw new Error("not a web address");
  allowed(u, page);
  const answer = await get(u, page);
  if (answer.redirected) allowed(new URL(answer.url), page); // drop what came from there
  if (!answer.ok) throw new Error(String(answer.status));
  const blob = await limited(answer);
  const bytes = new Uint8Array(await blob.arrayBuffer());
  return kind(bytes) && bytes.length <= KEEP_BELOW ? bytes : shrink(blob);
}

/** list: [{src, url}] → {images: [{src, data}], missing} */
export async function fetchPictures(list, pageUrl) {
  const page = new URL(pageUrl).origin, queue = list.slice(0, MAX_COUNT), images = [];
  let missing = list.length - queue.length, total = 0;
  const work = async () => {
    for (let p; (p = queue.shift()); ) {
      try {
        const bytes = await one(p.url, page);
        if (total + bytes.length > MAX_TOTAL) throw new Error("too much");
        total += bytes.length;
        images.push({ src: p.src, data: base64(bytes) });
      } catch {
        missing++;
      }
    }
  };
  await Promise.all(Array.from({ length: 6 }, work));
  return { images, missing };
}
