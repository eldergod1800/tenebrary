# PIM — Design

Working name: **pim** (placeholder; rename before first release).
License: **GPL-3.0-or-later**.

## 1. Goals

A private, self-hostable personal information manager with five **separate**
sections that can **link to each other**:

| Section  | Feels like                     | Depth target                                   |
|----------|--------------------------------|------------------------------------------------|
| Notes    | PrivacyNotes / Notesnook       | Full rich editor: images, tables, fonts, colors, charts, code, math |
| Memos    | Google Keep / Anchor           | Quick cards, color, pin, labels, checklists, images; plain and calm |
| To-dos   | TickTick / Todoist             | Projects, sections, subtasks, priorities, tags, due + repeat, reminders, natural-language dates, smart lists, list/board/calendar views |
| Habits   | Loop / TickTick habits         | Schedules (daily, X per week, specific days), numeric/boolean, streaks, history, reminders |
| Journal  | Day One / diary                | One-or-more entries per day, full editor, mood/tags, on-this-day |

Non-negotiables

- **Private by default.** End-to-end encrypted. Servers and storage providers only ever see ciphertext.
- **Post-quantum ready.** Only symmetric encryption today; any public-key step added later is hybrid classical + ML-KEM.
- **Local-first.** Every device holds the full encrypted vault, works offline, and syncs when it can.
- **Export without loss.** Each section exports separately, keeping images, charts and tables.
- **Native apps.** Qt 6/Kirigami on Linux (KDE Plasma 6), Kotlin/Jetpack Compose on Android, SwiftUI on iOS (later). A web UI comes later.
- **Self-hosted first,** with a path to a paid hosted sync service that uses the same protocol.
- **Packaging:** Nix (flake, plus a NixOS module for the server), .deb, .rpm, Arch (PKGBUILD), Docker image for the server, Android APK (GitHub releases for Obtainium; F-Droid-compatible).

## 2. Architecture

```
            ┌──────────────── one Rust core: pim-core ────────────────┐
            │ model · rich-doc CRDT · links/backlinks · search ·      │
            │ crypto · encrypted local store · sync engine ·          │
            │ import/export · recurrence (RRULE)                      │
            └───────┬───────────────────┬──────────────────┬──────────┘
          cxx-qt    │          UniFFI   │         UniFFI   │   wasm        
     ┌──────────────┴───┐  ┌────────────┴─────┐  ┌─────────┴──────┐  ┌──────────┐
     │ Desktop: Qt6 +   │  │ Android: Kotlin + │  │ iOS: SwiftUI   │  │ Web UI   │
     │ Kirigami (QML)   │  │ Jetpack Compose   │  │ (later)        │  │ (JS)     │
     └──────────────────┘  └───────────────────┘  └────────────────┘  └──────────┘
                     ▲  encrypted change blobs only  ▲
                     └──────────────┬─────────────────┘
          ┌─────────────────────────┴───────────────────────────┐
          │ Sync targets (pluggable, all carry the same blobs)  │
          │  • pim-server (Docker; self-host or paid hosted)    │
          │  • WebDAV (Nextcloud, Filen via its WebDAV, NAS)    │
          │  • S3-compatible · local/Syncthing folder           │
          └─────────────────────────────────────────────────────┘
```

All logic that must behave identically everywhere (data, crypto, sync, merge,
export, import, recurrence) lives in Rust **once**. The native apps are UI only.

### Repository layout

```
crates/pim-core      domain model, storage, crypto, links, export/import
crates/pim-sync      sync engine + backends (server, WebDAV, S3, folder)
crates/pim-ffi       UniFFI bindings (Kotlin, Swift)
server/              pim-server (axum) + Dockerfile + compose example
apps/desktop         Qt6/Kirigami app (cxx-qt bridge)
apps/android         Gradle project, Compose UI
packaging/           nix, debian, rpm, arch, flatpak (optional)
docs/                design, protocol, crypto, format specs
```

## 3. Data model

Every object is an **Item**:

```
Item {
  id:        UUIDv7               // sortable, generated on device
  section:   note | memo | task | habit | journal
  created, updated: HLC timestamp // hybrid logical clock (wall time + counter + device)
  deleted:   bool                 // tombstone, kept for sync, purged after N days from trash
  title:     text
  body:      RichDoc              // see 3.1
  fields:    section-specific     // see 3.2
  tags:      set<TagId>
  attachments: list<BlobRef>
}
```

Sections are separate: separate lists, navigation, export and settings. Only
**links** cross them.

### 3.1 Rich documents (canonical format)

Markdown cannot hold font families, sizes, colors or column widths, so the
**canonical** body is a structured rich document stored as an
[Automerge](https://automerge.org) rich-text CRDT (text + marks + block
markers). Markdown, HTML and TextBundle are **export** formats.

- Blocks: paragraph, heading 1–6, bullet/numbered/check list item, quote,
  callout, code (language), divider, table (rows/cells holding inline content,
  column widths, header row), image (BlobRef, alt, width), file (BlobRef),
  chart (data + spec, rendered to SVG by the core so every platform looks the same),
  diagram (Mermaid-style source, rendered later), math (LaTeX), embed-link
  (link to another item, shown as a card).
- Inline marks: bold, italic, underline, strikethrough, code, link,
  text color, highlight, font family, font size, superscript, subscript.

Why a CRDT: edits from two devices merge per character instead of one device's
note overwriting the other's. Each native editor is **block-based** (a list of
block widgets), which maps cleanly onto the model on Qt and Compose alike.

### 3.2 Section fields

- **Memo:** color, pinned, archived, checklist mode, reminder.
- **Task:** project, section, parent (subtasks), priority (none/low/med/high),
  status (open/done/won't do), start, due (date or date-time + tz), duration,
  repeat (RFC 5545 RRULE; "repeat from completion" flag), reminders
  (multiple, absolute or relative), assignee (future sharing), sort order,
  completion history.
- **Habit:** goal type (boolean / count / duration), target, unit, schedule
  (daily, N per week/month, weekdays, every N days), reminders, start/end,
  check-in log `{date, value, note}`, archived. Streaks and stats are computed.
- **Journal:** entry date (one or more entries per day), mood (1–5), location
  (optional, off by default), weather (optional).
- **Note:** notebook (folder tree), pinned, favorite, locked (extra passphrase).

### 3.3 Links and backlinks

- Link URI: `pim://<section>/<uuid>`, for example `pim://task/0193…`.
- Editors offer `[[` autocomplete across **all** sections; the link stores the
  UUID, so renames never break it.
- The core keeps a backlink index; every item shows "Linked from".
- Export rewrites links to relative file paths (Markdown/HTML) or keeps the UUIDs (JSON).

### 3.4 Attachments

Content-addressed blobs: `BlobRef = BLAKE3(plaintext)`. Each blob is encrypted
on its own and synced separately (large images don't bloat the change log). The
same image used twice is stored once.

- A file sits on a line of its own (a file block). Inside a list item, a
  heading or a table cell it is a `pim-blob:` link; both count as in use, for
  sync, export and the clean-up of unused attachments.
- The largest file is 50 MB (`files::MAX_FILE`): the server takes up to 64 MiB
  at once, and one it refused would hold up the sync.
- Another program can only open a plain file. **Open** writes a read-only copy
  (0400) into the private folder that also holds the decrypted pictures: in
  memory on the desktop, in the app's cache on Android. It is wiped on lock and
  exit. Android hands it to the chosen app only, for reading only.
- Programs and scripts are never opened, only saved.

## 4. Security and cryptography

What the code does today, in detail: [ENCRYPTION.md](ENCRYPTION.md). This section also
has the reasons and the plans.

### 4.1 Keys

```
password ──Argon2id──► KEK ──unwraps──► Vault Master Key (MK, 256-bit random)
YubiKey #1 (FIDO2 hmac-secret, PIN + touch) ──► also wraps MK   (optional)
YubiKey #2 (backup key) ──────────────────────► also wraps MK   (optional)
recovery key (on paper, 24 words) ────────────► also wraps MK   (optional)
MK ──HKDF-SHA-256(info)──► records key, blob key, blob-name key, local-db key, header-mac key, …
```

**Key slots.** The vault header holds the MK wrapped once per unlock method,
LUKS-style. Any one slot opens the vault; adding or removing a method rewraps
only the MK, never the data. The password slot always exists as the fallback.

**YubiKey / FIDO2 unlock (optional, Phase 1).** Enrolment creates a FIDO2
credential (rp id `pim`, `hmac-secret` extension, user verification = PIN)
and stores the credential id and a random 32-byte salt in the slot. Unlocking
asks the key for `hmac-secret(salt)` with PIN + touch; the 32-byte output goes
through HKDF-SHA-256 (`pim/v1/fido2-slot`) to the KEK for that slot. The
secret never leaves the YubiKey, so a copy of the vault files is useless
without the physical key + its PIN (or the password). Purely symmetric, so
quantum-safe. Two modes:
- **YubiKey instead of password** (default when enrolled, like the LUKS data
  disk): PIN + touch; password stays as fallback.
- **YubiKey and password** (2-factor): the slot's KEK is
  HKDF(fido2 secret ‖ Argon2id(password)), and the plain password slot is
  removed (a recovery key is then strongly recommended).
Enrol at least two keys. Desktop: libfido2 over USB. Android: NFC or USB-C
through a direct CTAP2 client (Android's passkey API can't be relied on for
hmac-secret). The credential id + salt live in the synced header, so the same
YubiKeys work on every device.

*Status (desktop, 2026-12-20):* "instead of password" mode is built
(`pim_core::store::KeySlot`, `apps/desktop/src/fido.rs` via fido2-rs →
system libfido2). Non-discoverable ES256 credential, so nothing is stored on
the key. At unlock a silent probe (up=false, no PIN) finds which plugged-in
key holds a slot's credential before asking for PIN + touch. The 2-factor
mode is not built yet. Debug builds can simulate a key
(`PIM_FAKE_FIDO=1`, PIN 123456) for the UI self-test; the self-test never
touches real hardware, because every wrong PIN costs one of the key's
8 retries.

**Recovery key** (`pim_core::recovery`, 2027-01-01, desktop and Android): a
`KeySlot` whose `rp_id` is `recovery`, so versions that don't know it keep it
and offer it to no security key. It has its own HKDF label. The app shows the
words once and asks for two of them and the password before the slot is saved.
Unlocking with it always sets a new password in the same step, and that means a
new MK. Like security keys, the recovery key isn't carried over: the vault doesn't
hold the secret, and keeping it would let someone with the old MK into the new
one. With a server, the change goes through the device's session; if that has
ended, the user can set the password on this device alone, which stops syncing.
The web version can't use it.

**Password rules** (`pim_core::password`, identical on every platform):
8–1024 characters (counted as characters, not bytes); Unicode NFC
normalization before Argon2id so the same password typed on any keyboard or
pasted from any app gives the same key. Length costs nothing measurable
(1 MiB password: +1 ms on the ~95 ms unlock), the cap only exists so no text
field ever truncates silently (Qt's default is 32,767).

- Argon2id parameters stored with the vault (default m = 64 MiB, t = 3,
  p = 1; tunable upward on desktop).
- AEAD: **XChaCha20-Poly1305** (192-bit nonces, random per message).
  AAD binds the format version, what it is, and the vault: sync records and
  key slots to the vault id (slots to their own id, too), attachments to the
  hash of their content. The item id is inside the ciphertext, together with
  the device that wrote it, and a record in another device's log is refused.
- All secrets are zeroized in memory (`zeroize`); keys never touch disk unwrapped.

### 4.2 Post-quantum

- Symmetric parts (XChaCha20, 256-bit keys, SHA-256/BLAKE3) are already
  quantum-resistant at this strength.
- **No public-key encryption is in use yet:** devices join with the password. The
  building block for it is there and tested (`crypto.rs`), but nothing calls it.
  It is **hybrid X25519 + ML-KEM-768** (FIPS 203),
  combined like X-Wing: both shared secrets go through SHA3-256 together with
  the ciphertexts and public keys. Breaking it requires breaking **both**.
  It is meant for:
  - adding a new device (an existing device wraps MK to the new device's hybrid key),
  - sharing items with other users (future).
- Signatures (future multi-user sharing): hybrid Ed25519 + ML-DSA-65 (FIPS 204).
- Transport: TLS 1.3, offering the X25519MLKEM768 hybrid group first (rustls with
  AWS-LC); used if the server supports it. It comes on top of, not instead of, the E2EE.

### 4.3 At rest on device

- Local store: SQLite encrypted with **SQLCipher** (key = HKDF(MK, "local-db")).
  This keeps full-text search (FTS5) fast and local while the whole file is encrypted.
- Optional app lock: PIN/biometric unlocks a device key held in the OS keystore
  (KWallet/Secret Service on Linux, Android Keystore, iOS Keychain).

### 4.4 Server authentication

The server never learns the password or MK. The client derives
`auth_key = HKDF(Argon2id(password), "pim/v1/server-auth")` under the account's
own salt; the server stores only `BLAKE3(auth_key)` (the key is as strong as
the Argon2id step before it, so a slow hash would add nothing). Sessions are
random tokens that expire after 90 days without use. A client refuses sign-in
settings weaker than the ones it makes itself. (OPAQUE can replace this later
without changing the data format.)

**What a dishonest server can do.** It can withhold records, or serve an old
copy of everything; it can't read, change or invent any. The vault header
(wrapped master key, key slots) carries a keyed hash under a key derived from
the master key and a revision number: a device takes over a header only if it
is genuine and newer than its own.

**A new password means a new master key.** An old copy of the header (a
backup) with the old password, or a removed security key, opens nothing made
since. It still opens the old data it was copied with; nothing can change that.
Removing a security key alone doesn't replace the master key: change the
password as well if the key was lost or stolen.

- The device where the password is changed uploads everything again, sealed
  under the new key, next to what is there. The server then switches records,
  header and sign-in in one step, and only if no other device wrote anything
  meanwhile (else the device syncs and starts over). It ends all other sessions
  and deletes the old records and attachments.
- Only then does the device switch its own vault. If it is cut off, unlocking
  with the new password finishes the job.
- Every other device has to sign in with the new password. The new header holds
  the earlier master keys, sealed under the new one, which proves that it is the
  same vault. Changes not sent yet are kept and sent afterwards. So whoever
  learns the *new* password and also has an old copy of the server's data can
  read that copy, with what was deleted since.
- Security keys have to be added again.
- Requests name the key they are for (`Vault-Epoch`). The server refuses others,
  so a device or an older version of the app that doesn't know of the new key
  can't mix old records in.
- With sync on, the server has to be reachable, and new enough.

### 4.5 Threat model (summary)

| Adversary                         | Sees                                    |
|-----------------------------------|-----------------------------------------|
| Sync server / storage provider    | Account id, blob sizes, timing, count. No content, titles, tags or links. |
| Network attacker                  | Nothing (TLS + E2EE).                   |
| "Harvest now, decrypt later"      | The vault is sealed with 256-bit symmetric keys only. How strong they are depends on the password. |
| Stolen locked device              | SQLCipher file + wrapped keys. Strength = password/Argon2id. |
| Malware on an unlocked device     | Out of scope (no app can defend this).  |

Metadata hardening (later): pad blob sizes to buckets; batch uploads.

## 5. Sync

**Decided 2026-12-21 (first version):**

- **Merge = "keep both".** Each item syncs as whole encrypted *versions*
  stamped with an HLC and device id. Fields merge last-writer-wins per
  field (HLC order, device id breaks ties), habit check-ins per date, tags
  as a set. If two devices changed the **same item's body** since they last
  agreed, the later one wins and the other body is saved as a **conflict
  copy** (a new item, "… (conflict from <device>)") so nothing is lost.
  Per-character Automerge merging (below) stays the long-term goal; the
  version format is versioned so it can be added later.
- **First target = pim-server** (Docker, on a server you run),
  plus a plain-folder backend for tests.
- **New devices sign in with the vault password** (or YubiKey): they fetch
  the vault header (key slots) from the server and unwrap the master key
  locally. QR/approve-from-another-device pairing comes with Android.

- **Every record says which edits it includes** (since 0.2.10): per device,
  the last one, a version vector. An older version is ignored whatever order
  records arrive in, a newer one is taken as it is, and only versions edited
  apart are merged. A version from before 0.2.10 is judged by its time.
- **Deleting for good** leaves a marker with the edits the deletion knew of.
  Older copies don't bring the item back; an edit made without knowing of the
  deletion does, on every device.
- **A record that can't be read** is set aside, reported, and tried again once
  a day and after an update. The rest syncs.
- **Tidying up** (since 0.2.19): after 200 or more new records a device removes
  the superfluous ones from its **own** log: those for which a later record in
  the same log includes every edit (or is the same). It decides from the log as
  read back from the target, not from memory. No device has to be waited for:
  one that was away reads the later record, which says everything the removed
  one did. The last record always stays, a record that can't be read stays, and
  numbers aren't used again. So a log holds about one record per item its
  device ever changed. In a folder target, `removed` lists the removed numbers,
  as any other gap means "still on its way".
- **WebDAV** keeps the same files as a folder target, in `Tenebrary/` at the
  address given, so one device may use the place as a folder and another over
  WebDAV. Setup tries out whether the storage refuses to overwrite a file when
  asked to (`Overwrite: F`, `If-None-Match: *`); without that two devices could
  lose each other's changes, so such storage is refused. Bigger files go up as
  `tmp/…` and are renamed, so nobody reads half a file. A small file
  `used/<attachment>` notes that an attachment is still wanted. https only.
- An attachment the target finds too big stays on the device, is named in the
  sync status and tried again once a day; everything else syncs.
- A target whose header has disappeared (deleted, or a drive not mounted) is
  never started over by itself: that would leave only the newest changes there.
- **Unused attachments** (since 0.2.25): the target can't tell which are still used, so once a day, after
  a full round, each device compares what is there with its own items (the trash
  included). One it has seen unused for 30 days is removed. Nothing is removed
  while any record can't be read, and the target itself keeps whatever was put
  there or asked for in the last day. Before sending a record, a device checks
  that its attachments are there, and it puts back any that its items use and
  the target lacks. Local copies stay. Older servers can't list attachments:
  nothing is removed there.

### Web clips

The browser extension (`apps/clipper`) sends clips to the desktop app over HTTP
on 127.0.0.1, off by default. HTTP, because a sandboxed browser can't start a
native helper. It is write-only: a clip can be added, nothing can be read.
Every request needs a pairing code (160 random bits, stored as a hash), web
page origins and foreign `Host` names are refused, and no CORS header is ever
sent. Another program running as the same user could copy the code from the
browser's profile; it could then add notes, not read any. Clip content is
untrusted: size and nesting are limited before parsing, only text formatting
survives, links lead to the web only, pictures must be raster images. Clips
that arrive while the vault is locked wait in memory, never on disk.

### Reminders on a locked phone

A phone can't sync while its vault is locked, so a reminder changed elsewhere
would come too late. After each sync round a device leaves a **reminder plan**
on the server: the next 14 days (at most 100), replaced as a whole.

- Two sealed layers, each with its own key derived from the master key
  (`reminders/v1/times`, `reminders/v1/text`): item ids and times outside,
  titles and texts inside. Both are padded to 4 KiB steps.
- Off by default. Switched on, a phone keeps the times key, the text key
  (unless titles are hidden) and a **plan token** in the Android Keystore.
  The token can fetch the plan and end itself, nothing else.
- The plan names the log position it was made from, per device. A phone never
  replaces its own plan with one that misses a change it knows about, or
  while it has changes of its own that weren't uploaded.
- Times are local ("2026-12-26T09:00"), so reminders follow the time zone the
  phone is in.
- What this gives away: someone who breaks the phone's secure storage can read
  upcoming reminders, not the vault. The server sees when a plan changes.

The original long-term design:

- Each item is an Automerge document. Local edits produce **changes**;
  changes are batched, encrypted (item key), and uploaded as immutable
  **change blobs** named by `<item id>/<hash>`.
- Each device keeps a cursor per backend. Pull = list new blobs since the
  cursor → decrypt → `automerge.apply_changes` → the merged state is
  deterministic on every device.
- Compaction: a device periodically writes an encrypted **snapshot** of an item
  and marks the older change blobs as superseded. (Whole versions, as used now, are
  tidied more simply, see above.)
- Backends implement one small trait (`put`, `get`, `list_since`, `delete`), so
  pim-server, WebDAV, S3 and a plain folder all carry the same blobs.
- pim-server adds things dumb storage can't: push notifications to devices, accounts and quotas
  (for a paid tier), atomic cursors, and device management.

## 6. Export and import

Every section exports **separately** (and "export everything" bundles them all):

| Format | Contents | Keeps images/charts | Use |
|--------|----------|---------------------|-----|
| **TextBundle / .textpack** (zip per item, or one zip per section) | Markdown + `assets/` folder + `info.json` | yes (files) | Open in Markdown apps (Obsidian, iA Writer, Zettlr) |
| **HTML** (single self-contained file per section) | Styled HTML, images/charts embedded as data URIs | yes | Read or print anywhere, archive |
| **JSON** (zip) | Full-fidelity model + attachments | yes, lossless | Backup / move to another pim |
| CSV | To-dos and habit logs | n/a | Spreadsheets |
| ICS | To-do due dates / repeats | n/a | Calendars |

Note on ".mdz": there is no settled standard under that name. TextBundle is the
established "Markdown + images in one file" format, so it is what we use.

Imports: **Google Keep** (Takeout), **Notesnook** (export zip), **Anchor** (export),
**OpenTodo** (export), and generic Markdown, HTML and text files and TextBundles.
Planned: ICS.

## 7. Apps

### Desktop (Linux, KDE Plasma 6)
Qt 6 + Kirigami (KF6) QML UI; Rust core via **cxx-qt**. Follows the Breeze
theme and Plasma colors automatically; global shortcut for a quick memo; tray
icon; KNotifications for reminders. Packages: Nix, .deb, .rpm, Arch, optional Flatpak.

### Android
Kotlin + Jetpack Compose (Material 3, dynamic color), core via **UniFFI**.
Block-based editor; alarms for reminders and locked checks. No Google Play Services required.

Sharing from other apps (`ShareActivity`): text, links, pictures and files become a
memo or note. While the vault is locked, what was shared waits in memory; files stay
with the app that shared them until it is saved.

Planned: home-screen widgets, first quick add and today's to-dos
([issue #3](https://github.com/eldergod1800/tenebrary/issues/3)). A widget keeps only what it
shows, under its own key; the vault stays locked.

### Web
`apps/web`, served by pim-server at its own address (`PIM_WEB`: the folder, or
"off"). The core and `pim-app` run as WASM (`crates/pim-web`) in a web worker, so
encryption, sync and merging are the same code as everywhere else. Plain
JavaScript around it, no framework and nothing loaded from elsewhere.

- **Nothing is stored.** The database and attachments are in the worker's
  memory (`pim_core::disk`; SQLite without SQLCipher there). Locking ends the
  worker and reloads the page. Attachments are fetched when they're opened.
- **One device per browser.** It signs in and fetches everything each time, but
  goes on under the same device id (`pim_sync::resume`), or every visit would
  leave a log on the server. The browser keeps the id, the number of its last
  record, the account name and settings. If the server has fewer records than
  that, it takes a new id: other devices may have read those numbers. A lock
  lets only one tab at a time use the id.
- **What it can't protect against:** the server delivers the code, so whoever
  controls the server could deliver a page that steals the password. The first
  page says so. The content security policy lets only the server's own files
  run and only the server be contacted.
- Another device's change to the text that is open is merged line by line
  (`merge.js`); a line changed on both sides stays twice.
- Not there: creating a vault, changing the password, security keys, reminders,
  import and export.

### iOS (later)
SwiftUI + UniFFI. Note: GPL-3.0 conflicts with App Store terms for
third-party code, so App Store distribution is only possible while all
copyright holders agree (contributors would need to sign a CLA).

## 8. Server (Docker)

`pim-server`: Rust (axum) + SQLite. It stores only ciphertext. How to run it:
[SERVER.md](SERVER.md). Accounts are by invitation. Signing in is limited to 20
wrong passwords per account name, then one more every 30 seconds; someone who
isn't signed in can send 16 KiB at most. Later, maybe: PostgreSQL, quotas and a
NixOS module.

## 9. Roadmap

| Phase | Deliverable |
|-------|-------------|
| 0 | Repo, Nix dev shell, this design, **pim-core**: model, crypto, encrypted store, links. Tests. |
| 1 | **Desktop app: Notes + Memos** (local, encrypted), block editor, search, `[[links]]`, export (TextBundle/HTML/JSON), Notesnook + Anchor import, **optional YubiKey (FIDO2) unlock**, Nix package with menu entry + icon. |
| 2 | **Sync:** pim-server (Docker) + desktop sync; WebDAV/folder backends. |
| 3 | **Android app:** Notes + Memos + sync. |
| 4 | **To-dos** (TickTick/Todoist depth) on desktop + Android; OpenTodo import; ICS/CSV export. |
| 5 | **Habits.** |
| 6 | **Journal.** |
| 7 | Packaging for every distro, web UI, hosted sync tier, iOS. |

## 10. Open questions

- Final name (check trademark and package-name collisions on GitHub, Flathub, AUR, F-Droid).
- Hosted tier: business entity, pricing, storage provider.
- Whether to add Matrix-style sharing with other users (affects signatures and key directory).

## Name

The app is **Tenebrary** (chosen 2026-12-22; home: tenebrary.tech4mortals.com). "pim" was the
working name and stays in everything that existing vaults, backups and devices
depend on. **Never rename these:** the `pim/v1/...` key and AAD labels, the
FIDO2 relying party `pim`, `pim.db`, the data folder `~/.local/share/pim`,
`pim://` links, `pim-blob:`, `org.pim` and `pim-export` in exports, and the
Android Keystore alias. Crate names and the pim-server service keep it too.
