# Security

Tenebrary encrypts personal notes, so reports about its security matter.
It has **not** had an independent security audit. Its code is written with AI
(Claude), and no independent expert has reviewed it. Reviews are very welcome.

## Reporting a problem

Please don't open a public issue. On GitHub, use **Security → Report a
vulnerability** in this repository: only the maintainer sees it. Say what an
attacker needs, what they get, and how to reproduce it. Never send your vault,
your password or real notes.

This is a one-person project. Expect a first answer within about a week. You'll
be named in the release notes if you like.

Only the newest version gets fixes.

## What it protects against

- **The sync server, the storage provider, or someone with a copy of their
  data** can't read notes, titles, tags or file names, and can't change them
  unnoticed. They do see the account name, when devices sync, the number and
  sizes of items, and the names given to security keys. They can withhold data or serve an old copy.
- **Someone with your locked device** gets an encrypted vault. How long it holds
  depends on your password.

## What it can't protect against

- Malware, or anyone using your device, while the vault is unlocked.
- **The web version** gets its code from the server each time it's opened.
  Whoever controls that server could deliver a page that steals the password. The
  desktop and phone apps don't have this weakness. `PIM_WEB=off` leaves it out.
- A forgotten password, unless you made a recovery key. Nobody can reset it.

How it works, with the known limits and a script to check it:
[docs/ENCRYPTION.md](docs/ENCRYPTION.md).
