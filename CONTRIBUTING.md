# Contributing

Bug reports and ideas are welcome as issues. For anything bigger than a small
fix, please open an issue before writing code: this is a one-person project, and
not everything fits. Security problems: see [SECURITY.md](SECURITY.md).

Never attach your vault, a backup or real notes to an issue.

- Tests: `nix develop -c cargo test --workspace --exclude pim-desktop --features pim-app/clipper`
- The names listed under "Name" in [docs/DESIGN.md](docs/DESIGN.md) must never
  change: existing vaults depend on them.
- Contributions are under the project's license, GPL-3.0-or-later.
