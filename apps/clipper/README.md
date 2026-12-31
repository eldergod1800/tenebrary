# Tenebrary Clipper

A browser extension that saves articles, whole pages, selections and links as
notes in Tenebrary on the same computer. Made for Chromium browsers (Vivaldi,
Chrome, Brave, Edge). Firefox isn't supported yet.

## Install

1. Open `vivaldi://extensions` (or `chrome://extensions`), turn on
   **Developer mode**, choose **Load unpacked** and pick this folder (from the
   release, the unzipped folder; keep it, the browser loads it from there). A Flatpak
   browser needs read access to the folder first.
2. In Tenebrary, open **Settings → Web clipper**, tick **Let my browser send
   clips to Tenebrary** and copy the pairing code.
3. Paste it in the extension's options, which open after installing.

## Use

- The toolbar button (Alt+Shift+X): choose what to save, a folder, tags, a note.
- Alt+Shift+C: saves the selection, or else the article, right away.
- Right-click a page, a selection or a link.

If Tenebrary is locked, clips wait in its memory until you unlock it.

## Safety

- Tenebrary listens on 127.0.0.1:47831 only while the setting is on. Clips can
  only be added; nothing can be read. See `crates/pim-app/src/clipper.rs`.
- The extension reads a page only when you clip it. Pictures need permission
  for all sites, asked for when you turn them on. Ones behind a redirect are left
  out, and so are addresses on your home network, unless the page is there, too.
  A public name that leads to a home address can't be recognized: browsers don't
  show extensions where a name leads.
- What a page contains is untrusted: `extract.js` rebuilds it from a short list
  of elements, and Tenebrary checks it again (`crates/pim-core/src/clip.rs`).

`lib/Readability.js` is Mozilla's Readability 0.6.0, unchanged (Apache-2.0).
