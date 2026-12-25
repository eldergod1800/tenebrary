// SPDX-License-Identifier: GPL-3.0-or-later
import { saveSettings, settings, status } from "./lib/app.js";

const $ = id => document.getElementById(id);
const say = (text, how = "") => { $("msg").textContent = text; $("msg").className = "msg " + how; };

async function check() {
  try {
    const s = await status();
    say(`Paired with Tenebrary ${s.version}.` + (s.locked ? " It's locked right now; clips wait until you unlock it." : ""), "good");
  } catch (e) {
    say(e.message, "bad");
  }
}
$("form").onsubmit = async e => {
  e.preventDefault();
  const code = $("code").value.trim();
  if (code.replace(/[^a-z0-9]/gi, "").length !== 32) return say("That isn't a whole pairing code. It has 8 groups of 4.", "bad");
  await saveSettings({ code });
  $("code").value = "";
  check();
};
if ((await settings()).code) check();
