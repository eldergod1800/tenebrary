# <img src="packaging/tenebrary.svg" width="40" align="top" alt=""> Tenebrary

A private, local-first app for your **Notes, Memos, To-dos, Habits and Journal**:
separate sections that can link to each other, encrypted before anything leaves
your device.

*TEN-uh-brair-ee*: Latin *tenebrae*, "darkness", plus *library*. A library in
the dark, with the lights on only for you.
[Hear it](docs/audio/tenebrary-pronunciation.mp3) · [About the name](docs/NAME.md)

## What it does

- **Notes** with folders, tabs, rich text, tables, pictures and links to anything else in the app.
- **Memos** on a board of colored cards, with checklists and pins.
- **To-dos** with lists, nested subtasks, priorities, repeats, reminders, a month
  calendar and plain-English quick add ("Pay rent tomorrow 5pm !high every month").
- **Habits** with counts, schedules, streaks and history.
- **Journal** with a timeline, moods, places, weather and "on this day".
- **In the background** (desktop): reminders from the system tray, missed ones shown
  after you unlock, and a quick memo window (`tenebrary --quick-memo`).
- **Important dates**, such as birthdays, with a countdown.
- **Files** attached to notes.
- **Works offline.** Sync is optional: through [your own server](docs/SERVER.md),
  WebDAV storage such as Nextcloud, or a shared folder.
- **Your data stays yours:** export to Markdown (TextBundle), HTML or a complete
  backup; import from Notesnook, Anchor, OpenTodo and Markdown, HTML or text files.

## Privacy

- The vault is encrypted on your device (XChaCha20-Poly1305, Argon2id, SQLCipher).
  A sync server only ever stores ciphertext.
- Unlock with a password, a FIDO2 security key such as a YubiKey (desktop) or
  your fingerprint (Android).
- Quantum computers: the vault uses only symmetric encryption with 256-bit keys,
  which isn't expected to be broken by them. Connections use whatever your server
  supports.
- It has **not** had an independent security audit. Limits and how to report a
  problem: [SECURITY.md](SECURITY.md).

## Status

In daily use by its author, but young: expect rough edges, and keep backups.

| Platform | State |
|---|---|
| Linux desktop (Qt 6 / Kirigami) | Works; developed on KDE Plasma, tested on GNOME. [Download](#download) |
| Android 10 and later | Works; rich formatting, tables and pictures are edited on the desktop. [Download](#download) |
| Web version | New; comes with the sync server, at its address (`PIM_WEB=off` leaves it out). Tested in Chromium; should work in Firefox and Safari from mid-2024 on |
| Sync server | Works; Docker. [How to run it](docs/SERVER.md) |
| iOS | Planned |

Tenebrary's home will be 4mortals.com. It began as "pim", and that name lives on
inside: crate names, `pim://` links, the data folder and the key labels.

## Download

From the [newest release](https://github.com/eldergod1800/tenebrary/releases/latest):

| For | File | Install |
|---|---|---|
| Debian 13, Ubuntu 26.04 and newer | `.deb` | `sudo apt install ./tenebrary_*_amd64.deb` |
| Fedora 44 and newer | `.rpm` | `sudo dnf install ./tenebrary-*.x86_64.rpm` |
| openSUSE Tumbleweed | `.rpm` | `sudo zypper install --allow-unsigned-rpm ./tenebrary-*.x86_64.rpm` |
| Arch Linux | `.pkg.tar.zst` | `sudo pacman -U tenebrary-*-x86_64.pkg.tar.zst` |
| Any Linux with Flatpak | `.flatpak` | `flatpak install --user ./tenebrary-*.flatpak` |
| Most other newer Linux systems (glibc 2.41) | `.AppImage` | make it executable and start it |
| Android 10 and later | `.apk` | open it on the phone, or give [Obtainium](https://github.com/ImranR98/Obtainium) this repository's address to get updates too |

The Linux packages are for 64-bit Intel and AMD computers and don't update
themselves. To check a download, put it next to `SHA256SUMS` and run
`sha256sum -c --ignore-missing SHA256SUMS`.

There is no way to recover a forgotten password. Keep it somewhere safe, and make
a backup now and then (Export → Tenebrary backup).

## Build

With [Nix](https://nixos.org) (flakes enabled):

```sh
nix build                 # the desktop app: result/bin/tenebrary
```

Packages of the desktop app for other systems are made from this source too:

- **Flatpak:** in `packaging/flatpak`, run `./cargo-sources.py`, then the
  `flatpak-builder` command at the top of `com.tech4mortals.Tenebrary.yaml`.
- **Arch Linux:** in `packaging/arch`, run `makepkg -si`.
- **Debian 13, Ubuntu 26.04 and newer:** `packaging/deb/build.sh`; what it needs is
  listed at its top.
- **Fedora** 44 or newer, and openSUSE Tumbleweed: `packaging/rpm/build.sh`; its
  tools are listed at its top.
- **AppImage,** one file for most newer systems (glibc 2.41): on Debian 13,
  `packaging/appimage/build.sh`.

To work on it:

```sh
nix develop               # Rust toolchain for the core and server
cargo test
nix develop .#desktop     # + Qt 6 / KDE Frameworks for the desktop app
cargo run -p pim-desktop
```

The web version: `nix develop .#web -c apps/web/build.sh`, then run pim-server with
`PIM_WEB=target/web/site`. `apps/web/test/try.sh` tries it in a real browser.

For the phone app see [apps/android](apps/android/README.md), for the server
[docs/SERVER.md](docs/SERVER.md).

## Documents

- [The name](docs/NAME.md): what it means and how to say it.
- [Running a sync server](docs/SERVER.md)
- [Security](SECURITY.md) and [contributing](CONTRIBUTING.md)
- [Design](docs/DESIGN.md): architecture, data model, cryptography, sync, export, roadmap.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). The bundled Inter typeface is under the
[SIL Open Font License](apps/desktop/fonts/Inter-OFL.txt); the name recording is
[CC BY-SA 4.0](docs/NAME.md#credits).
