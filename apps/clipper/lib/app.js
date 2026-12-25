// SPDX-License-Identifier: GPL-3.0-or-later
// Talks to Tenebrary on this computer, and keeps the settings.
export const ADDRESS = "http://127.0.0.1:47831";
export const EVERYWHERE = { origins: ["*://*/*"] };

const DEFAULTS = { code: "", folder: "Web clips", mode: "article", pictures: false, address: ADDRESS };

export async function settings() {
  return { ...DEFAULTS, ...(await chrome.storage.local.get(Object.keys(DEFAULTS))) };
}

export function saveSettings(change) {
  return chrome.storage.local.set(change);
}

export class ClipError extends Error {}

async function call(path, init, timeout) {
  const { code, address } = await settings();
  if (!code) throw new ClipError("Pair it with Tenebrary first: open the options.");
  let answer;
  try {
    answer = await fetch(address + path, {
      ...init,
      headers: { Authorization: "Bearer " + code },
      credentials: "omit",
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(timeout),
    });
  } catch {
    throw new ClipError("Can't reach Tenebrary. Is it running, with the web clipper turned on in its Settings?");
  }
  const body = await answer.json().catch(() => ({}));
  if (answer.status === 401) throw new ClipError("Tenebrary doesn't accept the pairing code. Make a new one in its Settings and paste it in the options.");
  if (!answer.ok) throw new ClipError(body.message || "Tenebrary refused the clip (" + answer.status + ").");
  return body;
}

/** {locked, version} */
export function status() {
  return call("/v1/status", { method: "GET" }, 5000);
}

/** {saved} or {waiting} (Tenebrary is locked) */
export function send(clip) {
  return call("/v1/clip", { method: "POST", body: JSON.stringify(clip) }, 90000);
}
