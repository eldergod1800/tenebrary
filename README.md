# Tenebrary

A private, local-first **personal information manager**: Notes, Memos, To-dos,
Habits and Journal as separate sections that can link to each other.

*TEN-uh-brair-ee*: Latin *tenebrae*, "darkness", plus *library*. A library in
the dark, with the lights on only for you.
[Hear it](docs/audio/tenebrary-pronunciation.mp3) · [About the name](docs/NAME.md)

- End-to-end encrypted, **post-quantum ready** (hybrid X25519 + ML-KEM-768).
- Local-first: works offline; sync through your own server (Docker), WebDAV, S3 or a folder.
- Native apps: KDE Plasma (Qt 6/Kirigami), Android (Kotlin/Compose); iOS and web later.
- Lossless export per section: TextBundle (Markdown + images), HTML, JSON.

> Status: early development (Phase 0: core library). Its home will be 4mortals.com.
> "pim" was its working name and lives on inside: crate names, `pim://` links, the data folder and the key labels.

## Develop

```sh
nix develop            # Rust toolchain for the core + server
cargo test
nix develop .#desktop  # + Qt 6 / KDE Frameworks for the desktop app
```

## Documents

- [The name](docs/NAME.md): what it means and how to say it.
- [Design](docs/DESIGN.md): architecture, data model, cryptography, sync, export, roadmap.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
