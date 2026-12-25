// SPDX-License-Identifier: GPL-3.0-or-later
import { EVERYWHERE, saveSettings, settings, status } from "./lib/app.js";

const $ = id => document.getElementById(id);
const say = (text, how = "") => { $("msg").textContent = text; $("msg").className = "msg " + how; };
const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
const set = await settings();

$("title").value = tab?.title || "";
$("folder").value = set.folder;
$("mode").value = set.mode;
$("pictures").checked = set.pictures && (await chrome.permissions.contains(EVERYWHERE));
const showPictures = () => { $("picturesRow").hidden = $("mode").value === "link"; };

let selected = false;
try {
  const [r] = await chrome.scripting.executeScript({ target: { tabId: tab.id }, func: () => !!String(getSelection()).trim() });
  selected = !!r.result;
} catch {
  $("mode").value = "link"; // a page extensions can't read
}
$("mode").querySelector("[value=selection]").disabled = !selected;
if (selected) $("mode").value = "selection";
else if (!$("mode").value) $("mode").value = "article";
showPictures();

$("mode").onchange = () => { showPictures(); if ($("mode").value !== "selection") saveSettings({ mode: $("mode").value }); };
$("options").onclick = () => chrome.runtime.openOptionsPage();
$("pictures").onchange = async () => {
  const on = $("pictures").checked;
  await saveSettings({ pictures: on }); // first: asking may close this popup
  if (on && !(await chrome.permissions.request(EVERYWHERE))) {
    $("pictures").checked = false;
    await saveSettings({ pictures: false });
  }
};
$("form").onsubmit = async e => {
  e.preventDefault();
  $("save").disabled = true;
  say("Saving…");
  await saveSettings({ folder: $("folder").value.trim() });
  const title = $("title").value.trim();
  const r = await chrome.runtime.sendMessage({
    type: "clip", tabId: tab.id, url: tab.url, title: tab.title,
    want: {
      mode: $("mode").value, pictures: $("pictures").checked, folder: $("folder").value.trim(),
      title: title !== (tab.title || "") ? title : "", // unchanged: the article's own, without the site's name
      comment: $("comment").value.trim(),
      tags: $("tags").value.split(",").map(t => t.trim()).filter(Boolean),
    },
  });
  say(r.message, r.ok ? "good" : "bad");
  $("save").disabled = r.ok;
};

status().then(s => { if (s.locked) say("Tenebrary is locked. Clips are saved when you unlock it."); }, e => say(e.message, "bad"));
$("comment").focus();
