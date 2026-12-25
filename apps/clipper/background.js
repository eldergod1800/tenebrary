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

/** A link clip's text: the whole address, to see and to open. */
function address(url) {
  if (!/^(https?|mailto):/i.test(url)) return "";
  const u = url.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  return `<p><a href="${u}">${u}</a></p>`;
}

/** Runs in the page: the words of the link to `url`, or "". */
function linkWords(url) {
  const words = a => (a.innerText || "").trim() || a.getAttribute("aria-label") || a.title || a.querySelector("img[alt]")?.alt || "";
  const all = [...document.querySelectorAll("a[href], area[href]")].filter(a => a.href === url);
  // the one just clicked if the page says so; else the most telling one
  const clicked = all.find(a => a === document.activeElement);
  const found = (clicked && words(clicked)) || all.map(words).sort((a, b) => b.length - a.length)[0] || "";
  return String(found).replace(/\s+/g, " ").trim().slice(0, 500);
}

/** "How to bake bread – example.com", or only the site. */
async function linkTitle(tab, info) {
  let site = "", words = info.selectionText || "";
  try { site = new URL(info.linkUrl).hostname.replace(/^www\./, ""); } catch { /* no site */ }
  if (!words) {
    try {
      const [r] = await chrome.scripting.executeScript({ target: { tabId: tab.id, frameIds: [info.frameId || 0] }, func: linkWords, args: [info.linkUrl] });
      words = r.result || "";
    } catch { /* a page or frame that can't be read: the site will do */ }
  }
  words = words.replace(/\s+/g, " ").trim();
  if (/^(https?:\/\/|www\.)\S*$/i.test(words) || words.toLowerCase() === site) words = ""; // an address isn't a title
  if (words.length > 150) words = words.slice(0, 149).trimEnd() + "…";
  return [words, site].filter(Boolean).join(" – ") || info.linkUrl.replace(/^mailto:/i, "").split("?")[0];
}

/** want: {mode, title?, comment?, folder?, tags?, pictures?} */
async function clip(tab, want) {
  const set = await settings();
  const mode = want.mode || set.mode;
  const id = crypto.randomUUID();
  let page = { title: tab.title || "", url: tab.url || "", html: "", pictures: [] };
  if (mode === "link") page.html = address(page.url);
  else {
    page = await read(tab, mode);
    if (!page.html) throw new ClipError(mode === "selection" ? "Nothing is selected." : "There's no text on this page.");
  }
  let images = [], missing = 0, note = "";
  if ((want.pictures ?? set.pictures) && mode !== "link") {
    if (!(await chrome.permissions.contains(EVERYWHERE))) note = " Without pictures: the browser doesn't allow them. Tick “Include pictures” again.";
    else if (!page.pictures.length) note = " There were no pictures in it.";
    else ({ images, missing } = await fetchPictures(page.pictures, page.url));
  }
  const body = {
    id, url: page.url, html: page.html, images,
    title: want.title || page.title,
    comment: want.comment || "",
    folder: want.folder ?? set.folder,
    tags: want.tags || [],
  };
  const answer = await send(body);
  return { ...answer, missing, note, whole: mode === "article" && page.used === "page" };
}

function outcome(r) {
  let s = r.waiting ? "Tenebrary is locked. The clip is saved when you unlock it." : "Saved to Tenebrary.";
  if (r.whole) s += " No article was found, so it took the whole page.";
  s += r.note;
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

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === "link") runAndTell({ id: tab.id, url: info.linkUrl, title: await linkTitle(tab, info) }, { mode: "link" });
  else runAndTell(tab, info.menuItemId === "selection" ? { mode: "selection" } : {});
});

chrome.commands.onCommand.addListener(async (command, tab) => {
  if (command !== "save" || !tab) return;
  let selected = false;
  try { selected = await inPage(tab.id, () => !!String(getSelection()).trim()); } catch { /* run() says why */ }
  runAndTell(tab, selected ? { mode: "selection" } : {});
});
