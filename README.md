# <img src="packaging/tenebrary.svg" width="40" align="top" alt=""> Tenebrary

A private, local-first app for your **Notes, Memos, To-dos, Habits, Journal and
important Dates**: separate sections that can link to each other, encrypted before
anything leaves your device.

*TEN-uh-brair-ee*: Latin *tenebrae*, "darkness", plus *library*. A library in
the dark, with the lights on only for you.
**[Website, with a demo you can try](https://tenebrary.tech4mortals.com/)** · [Hear the name](https://tenebrary.tech4mortals.com/#say) · [About the name](docs/NAME.md)

![Notes: a camping trip with a picture, a checklist and a table](docs/images/desktop-notes.png)

## What it does

- **Notes** with folders, tabs, rich text, tables, pictures and links to anything else in the app.
- **Memos** on a board of colored cards, with checklists and pins.
- **To-dos** with lists, nested subtasks, priorities, repeats, reminders, a month
  calendar and plain-English quick add ("Pay rent tomorrow 5pm !high every month").
- **Habits** with counts, schedules, streaks and history.
- **Journal** with a timeline, moods, places, weather and "on this day".
- **Dates** for birthdays, anniversaries and anything else worth counting down to, with
  the age or years, and reminders ahead of time.
- **In the background** (desktop): reminders from the system tray, missed ones shown
  after you unlock, and a quick memo window (`tenebrary --quick-memo`).
- **Files** attached to notes.
- **Share from any Android app:** save a link, text, pictures or files as a memo or note.
- **Web clipper** for the browser: save articles, selections and links as notes.
  [Install it](#web-clipper)
- **Works offline.** Sync is optional: through [your own server](#your-own-sync-server-docker),
  WebDAV storage such as Nextcloud, or a shared folder.
- **Your data stays yours:** export to Markdown (TextBundle), HTML or a complete
  backup; import from Google Keep, Notesnook, Anchor, OpenTodo and Markdown, HTML or text files.

## Screenshots

| | |
|---|---|
| ![Memos on a board of colored cards](docs/images/desktop-memos.png) | ![To-dos with subtasks, priorities and reminders](docs/images/desktop-tasks.png) |
| ![Habits with streaks and history](docs/images/desktop-habits.png) | ![Journal with moods, places and weather](docs/images/desktop-journal.png) |
| ![Dates with the days left to birthdays and anniversaries](docs/images/desktop-dates.png) | ![Notes in the light theme](docs/images/desktop-notes-light.png) |

On Android:

| | | |
|---|---|---|
| ![To-dos on the phone](docs/images/phone-todos.png) | ![Notes on the phone](docs/images/phone-notes.png) | ![Memos on the phone](docs/images/phone-memos.png) |
| ![Habits on the phone](docs/images/phone-habits.png) | ![Journal on the phone](docs/images/phone-journal.png) | ![Dates on the phone](docs/images/phone-dates.png) |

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
- For people who know cryptography: [every key and format, spelled out](docs/ENCRYPTION.md).

## Status

**Made with AI.** Tenebrary's code is written with Claude, Anthropic's AI model. Its
author decides what it does and uses it every day. Automated tests run before every
release, but no independent expert has reviewed the code or its encryption. If you
know Rust or cryptography, a look at it is very welcome.

In daily use by its author, but young: expect rough edges, and keep backups.

| Platform | State |
|---|---|
| Linux desktop (Qt 6 / Kirigami) | Works; developed on KDE Plasma, tested on GNOME. [Download](#download) |
| Android 10 and later | Works; rich formatting, tables and pictures are edited on the desktop. [Download](#download) |
| Web version | New; comes with the sync server, at its address (`PIM_WEB=off` leaves it out). Tested in Chromium; should work in Firefox and Safari from mid-2024 on |
| Sync server | Works; Docker. [Set it up](#your-own-sync-server-docker) |
| iOS | Planned |

Tenebrary's home is [tenebrary.tech4mortals.com](https://tenebrary.tech4mortals.com/). It began as "pim", and that name lives on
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
| Vivaldi, Brave, Chrome, Edge | `tenebrary-clipper-*.zip` | [Web clipper](#web-clipper), an addition to the desktop app |

The Linux packages are for 64-bit Intel and AMD computers and don't update
themselves. To check a download, put it next to `SHA256SUMS` and run
`sha256sum -c --ignore-missing SHA256SUMS`.

Nobody can reset a forgotten password for you. Keep it somewhere safe, and make a
recovery key in Settings: 24 words on paper that open your vault and let you set a
new password, on a computer or phone that already has the vault. Also make a backup now and then: on the desktop, Export → Tenebrary backup; on the phone,
Settings → Backup. Either app can restore the other's backup.

## Web clipper

Saves articles, whole pages, selections and links from the browser as notes in the
desktop app on the same computer. For Vivaldi, Brave, Chrome, Edge and other
Chromium browsers; not for Firefox yet.

1. Download `tenebrary-clipper-*.zip` from the
   [newest release](https://github.com/eldergod1800/tenebrary/releases/latest) and
   unzip it into a folder that can stay where it is: the browser loads it from there.
2. Open `chrome://extensions` (`vivaldi://extensions` in Vivaldi), turn on
   **Developer mode**, choose **Load unpacked** and pick that folder. A browser
   installed as a Flatpak needs read access to the folder first.
3. In Tenebrary, open **Settings → Web clipper**, tick **Let my browser send clips to
   Tenebrary** and copy the pairing code into the extension's options.

It can only add notes; it can't read any. [More about it](apps/clipper/README.md)

## Your own sync server (Docker)

Tenebrary works without one. With it, your devices stay in sync, and you get the
web version at the same address. It only ever stores encrypted data.

1. In a folder for the server, make a `compose.yml`:

   ```yaml
   services:
     pim-server:
       image: ghcr.io/eldergod1800/tenebrary-server:latest
       ports:
         - "127.0.0.1:8080:8080"   # only for the https proxy on this machine
       volumes:
         - ./data:/data
       read_only: true
       cap_drop: [ALL]
       security_opt: ["no-new-privileges:true"]
       mem_limit: 512m
       restart: unless-stopped
   ```

2. Start it, and make an invite code for your account:

   ```sh
   mkdir data && sudo chown 65532:65532 data && sudo chmod 700 data
   docker compose up -d
   docker compose exec pim-server pim-server invite sam
   ```

3. Put **https** in front of it (the apps refuse plain http), then enter the address
   and the code in the app under **Settings → Sync**. Your own domain name with Caddy,
   a Cloudflare Tunnel or Tailscale all work; [here is how](docs/SERVER.md#put-https-in-front).
   A self-signed certificate doesn't.

The image is for 64-bit Intel, AMD and ARM computers, such as a Raspberry Pi with a
64-bit system. [GitHub builds it](.github/workflows/server-image.yml) from this
repository. The [server guide](docs/SERVER.md) has an https example, accounts, backups and updates.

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

The website: `nix develop .#web -c site/build.sh`, tried with `site/test.py`. The web version:
`nix develop .#web -c apps/web/build.sh`, then run pim-server with
`PIM_WEB=target/web/site`. `apps/web/test/try.sh` tries it in a real browser.

For the phone app see [apps/android](apps/android/README.md), for the server
[docs/SERVER.md](docs/SERVER.md).

## Documents

- [The name](docs/NAME.md): what it means and how to say it.
- [Running a sync server](docs/SERVER.md)
- [Security](SECURITY.md) and [contributing](CONTRIBUTING.md)
- [Encryption](docs/ENCRYPTION.md): every key and format, the known limits, and how to check it.
- [Design](docs/DESIGN.md): architecture, data model, cryptography, sync, export, roadmap.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). The bundled Inter typeface is under the
[SIL Open Font License](apps/desktop/fonts/Inter-OFL.txt); the name recording is
[CC BY-SA 4.0](docs/NAME.md#credits).
