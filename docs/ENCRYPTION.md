# Encryption

This page describes what Tenebrary's code does today, for people who want to check
it. It has **not** had an independent audit, and the code is written with AI
(Claude). If you find a mistake, please report it
[privately](../SECURITY.md#reporting-a-problem).

Nearly all of it is in two files:
[`crypto.rs`](../crates/pim-core/src/crypto.rs) has the building blocks and
[`store.rs`](../crates/pim-core/src/store.rs) uses them.
[`check-encryption.py`](check-encryption.py) decrypts a sync server's data following
only this page, without any of Tenebrary's code.

## In short

| Job | What is used |
|---|---|
| Password to key | Argon2id 1.3, 64 MiB, 3 passes, 1 lane, 16-byte random salt |
| Notes, files, settings | XChaCha20-Poly1305, 256-bit keys, a random 192-bit nonce for every message |
| Separate keys per purpose | HKDF-SHA-256 |
| Hashes and keyed hashes | BLAKE3 |
| Database on the device | SQLCipher 4 (AES-256-CBC with HMAC-SHA-512 per page) |
| Security keys | FIDO2 `hmac-secret`, with PIN and touch |
| Connection to a server | TLS 1.3 or 1.2, offering X25519MLKEM768 first |
| Backup files | [age](https://age-encryption.org) with a password (scrypt, N = 2^18) |

The cryptography comes from existing libraries: the RustCrypto crates, `blake3`, `age`,
SQLCipher with OpenSSL, and rustls with AWS-LC. How they are put together is
Tenebrary's own, and that is the part that most needs a second look.

## Keys

```
password ── NFC ── Argon2id(vault salt) ──► key-encryption key ──► opens the master key
security key ── hmac-secret ── HKDF ──────► slot key ────────────► opens the master key
recovery key ── 24 words ── HKDF ─────────► slot key ────────────► opens the master key

master key (256 random bits)
 └─ HKDF-SHA-256(salt "pim/v1/hkdf", info = purpose)
     ├─ "local-db"              the database on the device
     ├─ "blob"                  attachments
     ├─ "sync/v1/records"       everything that is synced as a record
     ├─ "sync/v1/blob-name"     names of attachments on the server
     ├─ "header-mac/v1"         keyed hash of the vault header
     ├─ "previous-keys/v1"      earlier master keys, after a password change
     └─ "reminders/v1/times", "reminders/v1/text"

password ── NFC ── Argon2id(account salt) ── HKDF("pim/v1/server-auth") ──► sign-in key
```

- The **master key** comes from the operating system's random number generator. The
  password only wraps it.
- **Passwords** have 8 to 1,024 characters and are brought to Unicode NFC first, so
  the same password gives the same key on every keyboard.
- There is **one records key per vault**, not one per item.
- "pim" is the project's first name. It stays in the labels because changing them would
  change the keys.

## Sealed messages

Everything Tenebrary encrypts itself has the same form:

```
version (1 byte, 0x01) ‖ nonce (24) ‖ ciphertext ‖ Poly1305 tag (16)
```

The associated data says what a message is and which vault it belongs to, so one
can't be passed off as another:

| Message | Key | Associated data |
|---|---|---|
| Master key under the password | Argon2id output | `pim/v1/wrapped-master-key` |
| Master key under a security key or the recovery key | slot key | `pim/v1/key-slot/<vault>/<slot>` |
| Synced record | `sync/v1/records` | `pim/v1/sync-record/<vault>` |
| Attachment | `blob` | `pim/v1/blob/<BLAKE3 of the content>` |
| Earlier master keys | `previous-keys/v1` | `pim/v1/previous-keys/<vault>/<epoch>` |
| Reminder plan | `reminders/v1/times`, `…/text` | `pim/v1/reminders/<layer>/<vault>` |

A record holds JSON with the item and the id of the device that wrote it. A record
found in another device's log is refused. An attachment's hash is checked again after
it is decrypted.

## On the device

- **Database:** SQLCipher gets the 256-bit `local-db` key directly, so it does no
  password stretching of its own. Attachments are separate sealed files.
- **`vault.json`**, the header, is readable. It holds the vault id, the Argon2id
  settings, the wrapped master key and, for each security key, its name, credential
  id and salt. If there is a recovery key, it also holds the wrapped master key for that
  and when it was made. A keyed hash protects it against changes by anyone without the master
  key.
- **Security keys** (desktop): `hmac-secret` gives 32 bytes, and HKDF with
  `pim/v1/fido2-slot/<vault>/<slot>` makes the slot key from them. A security key is used
  *instead of* the password, not in addition to it. The password always works too.
- **Recovery key** (optional): 32 random bytes, written as 24 words the way BIP 39 does
  it: the standard English list, with 8 bits of checksum to catch a wrong word. The words
  are those bytes; nothing is stretched, because 256 random bits can't be guessed. HKDF
  with `pim/v1/recovery-slot/<vault>/<slot>` makes the slot key from them. The app shows
  the words once and doesn't store them. Using them sets a new password, which makes a new
  master key, so they work once. The code is in
  [`recovery.rs`](../crates/pim-core/src/recovery.rs).
- **Fingerprint** (Android): the vault password is stored encrypted with an AES-256-GCM
  key from the Android Keystore. Each use needs a strong biometric check, and a newly
  added fingerprint destroys the key.
- **Reminders while locked** (Android, off by default): the phone keeps the keys for the
  reminder plan in the Keystore. They can read the next 14 days of reminders and
  nothing else.

## Sync

A server, WebDAV storage or shared folder gets the header, sealed records, sealed
attachments and, on a server, the sealed reminder plan.

**Signing in.** The app asks for the account's Argon2id settings and refuses any
weaker than its own defaults. It then sends the sign-in key. The server stores its
BLAKE3 hash and gives out a random session token, which it also stores only as a hash.
After 20 wrong tries an account name gets one more every 30 seconds.

**Changing the password** makes a new master key, and everything is encrypted and
uploaded again. The earlier master keys are kept in the new header, sealed under the new
one, so that other devices can tell it is the same vault. Security keys and the recovery
key stop working and have to be set up again.

**A forgotten password.** The server knows only the sign-in key made from the password, so
the recovery key can't sign in there. A device that is still signed in uses its session to
replace the password on the server as well. Without such a device the words open the vault
on the device itself, but not the account.

**What the one running the server can see:**

- the account name, and when and from which address devices connect
- how many records, attachments and devices there are, and the exact size of each
  record and attachment: a sealed message is 41 bytes longer than its content
- the header, with the **names you gave your security keys** and whether and when a
  recovery key was made
- roughly when the vault and each device were set up, because their ids (UUIDv7)
  contain the time

It can't see titles, text, tags, folders, file names or which section an item is in.

**What they can do:** hold back records, serve an old copy, or delete everything. They
can also try to guess the password offline, since they have the wrapped master key.
Each guess costs one Argon2id run. They can't read, change or invent a record without
the password.

## Quantum computers

The vault and everything synced use only symmetric encryption and hashes with 256-bit
keys. No public-key encryption protects stored data, so there is nothing there for
Shor's algorithm to break. The app offers the hybrid X25519MLKEM768 key exchange first;
whether it is used depends on the server.

`crypto.rs` also contains a hybrid X25519 + ML-KEM-768 scheme, combined like X-Wing. It
is meant for adding devices and sharing later. **Nothing uses it yet.**

## Known limits

1. **The password is what stands between a copy of the data and its content.** Eight
   characters are allowed; a long random passphrase is much better.
2. **Without a recovery key, nothing recovers a forgotten password.** With one, whoever
   finds the words and has a copy of the vault can read all of it, without the password.
3. **No forward secrecy.** Whoever gets the master key can read everything sealed under it.
   The newest header also opens copies from before a password change.
4. **The web version is code from the server.** Whoever controls the server can deliver a
   page that steals the password. Its database is held in the tab's memory
   without SQLCipher; Tenebrary doesn't save it to disk.
5. **Sizes aren't padded**, except for the reminder plan.
6. **Attachment files on the device are named after the BLAKE3 hash of their content.**
   Someone with the locked device can tell whether it holds a file they already have. On
   the server the names are keyed hashes, which prevents that.
7. **A new device can't tell an old copy from the newest one** if the server serves it
   one.
8. **Removing a security key or the recovery key doesn't replace the master key.** If one
   was lost or stolen, change the password too.
9. **Memory.** Rust code wipes keys after use. Passwords also pass through text fields in
   Qt, Android and the browser, where that can't be guaranteed.
10. **Exports can be unencrypted**, if you choose that. The rest of the protection ends there.

## Check it yourself

With a copy of a sync server's data folder, ideally from a test account:

```sh
pip install argon2-cffi pynacl cryptography blake3
python3 docs/check-encryption.py <copy of the data folder> <account>
```

It derives the keys from the password, checks the header's keyed hash, and decrypts every
record and attachment. The tests for the building blocks run with
`cargo test -p pim-core crypto`.

Good places to start looking: `seal`, `open` and `WrappedKey` in `crypto.rs`; `check_header_mac`
and `connect_db` in `store.rs`; the password change in
[`rotate.rs`](../crates/pim-core/src/rotate.rs); signing in, in
[`http.rs`](../crates/pim-sync/src/http.rs) and the server's
[`db.rs`](../crates/pim-server/src/db.rs).
