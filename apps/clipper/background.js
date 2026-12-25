// SPDX-License-Identifier: GPL-3.0-or-later
// Makes and sends clips. It runs here rather than in the popup, so a clip
// is finished even when the popup is closed.
import { ClipError, EVERYWHERE, send, settings } from "./lib/app.js";
import { fetchPictures } from "./lib/pictures.js";

async function inPage(tabId, func, args = []) {
  try {
    const [r] = await chrome.scripting.executeScript({ target: { tabId }, func, args });
    return r.result;
  } catch {
    throw new ClipError("The browser doesn't let extensions read this page. “Link only” still works.");
  }
}

async function read(tab, mode) {
  try {
    await chrome.scripting.executeScript({ target: { tabId: tab.id }, files: ["lib/Readability.js", "extract.js"] });
  } catch {
    throw new ClipError("The browser doesn't let extensions read this page. “Link only” still works.");
  }
  const page = await inPage(tab.id, m => globalThis.tenebraryExtract(m), [mode]);
  if (!page) throw new ClipError("This page couldn't be read. Try “Link only”.");
  return page;
}

/** want: {mode, title?, comment?, folder?, tags?, pictures?} */
async function clip(tab, want) {
  const set = await settings();
  const mode = want.mode || set.mode;
  const id = crypto.randomUUID();
  let page = { title: tab.title || "", url: tab.url || "", html: "", pictures: [] };
  if (mode !== "link") {
    page = await read(tab, mode);
    if (!page.html) throw new ClipError(mode === "selection" ? "Nothing is selected." : "There's no text on this page.");
  }
  let images = [], missing = 0;
  const wantPictures = want.pictures ?? set.pictures;
  if (wantPictures && page.pictures.length && (await chrome.permissions.contains(EVERYWHERE)))
    ({ images, missing } = await fetchPictures(page.pictures, page.url));
  const body = {
    id, url: page.url, html: page.html, images,
    title: want.title || page.title,
    comment: want.comment || "",
    folder: want.folder ?? set.folder,
    tags: want.tags || [],
  };
  const answer = await send(body);
  return { ...answer, missing, whole: mode === "article" && page.used === "page" };
}

function outcome(r) {
  let s = r.waiting ? "Tenebrary is locked. The clip is saved when you unlock it." : "Saved to Tenebrary.";
  if (r.whole) s += " No article was found, so it took the whole page.";
  if (r.missing) s += r.missing === 1 ? " 1 picture couldn't be fetched." : ` ${r.missing} pictures couldn't be fetched.`;
  return s;
}

async function badge(tabId, text, color) {
  await chrome.action.setBadgeBackgroundColor({ color, tabId }).catch(() => {});
  await chrome.action.setBadgeText({ text, tabId }).catch(() => {});
  if (text && text !== "…") setTimeout(() => chrome.action.setBadgeText({ text: "", tabId }).catch(() => {}), 4000);
}

async function run(tab, want) {
  await badge(tab.id, "…", "#6b7280");
  try {
    const r = await clip(tab, want);
    await badge(tab.id, "✓", "#2e7d32");
    return { ok: true, message: outcome(r) };
  } catch (e) {
    await badge(tab.id, "!", "#b3261e");
    return { ok: false, message: e instanceof ClipError ? e.message : "Something went wrong: " + e.message };
  }
}

/** Without the popup: say how it went in a notification. */
async function runAndTell(tab, want) {
  const r = await run(tab, want);
  chrome.notifications.create({ type: "basic", iconUrl: "icons/128.png", title: r.ok ? "Web clip" : "Clip not saved", message: r.message });
}

chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (sender.id !== chrome.runtime.id || m?.type !== "clip") return;
  chrome.tabs.get(m.tabId).then(tab => run({ ...tab, url: tab.url || m.url, title: tab.title || m.title }, m.want)).then(reply);
  return true;
});

chrome.runtime.onInstalled.addListener(({ reason }) => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "selection", title: "Save selection to Tenebrary", contexts: ["selection"] });
    chrome.contextMenus.create({ id: "page", title: "Save page to Tenebrary", contexts: ["page"] });
    chrome.contextMenus.create({ id: "link", title: "Save link to Tenebrary", contexts: ["link"] });
  });
  if (reason === "install") chrome.runtime.openOptionsPage();
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId === "link") runAndTell({ id: tab.id, url: info.linkUrl, title: info.selectionText || info.linkUrl }, { mode: "link" });
  else runAndTell(tab, info.menuItemId === "selection" ? { mode: "selection" } : {});
});

chrome.commands.onCommand.addListener(async (command, tab) => {
  if (command !== "save" || !tab) return;
  let selected = false;
  try { selected = await inPage(tab.id, () => !!String(getSelection()).trim()); } catch { /* run() says why */ }
  runAndTell(tab, selected ? { mode: "selection" } : {});
});
