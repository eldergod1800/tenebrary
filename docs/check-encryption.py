#!/usr/bin/env python3
"""Decrypts a sync server's data without any of Tenebrary's code, following
docs/ENCRYPTION.md. It only reads. Use it on a copy or a test account.

  pip install argon2-cffi pynacl cryptography blake3
  python3 check-encryption.py <copy of the server's data folder> <account>

Asks for the vault password. Prints what it checked, and with --show the
first decrypted record."""
import getpass, json, sqlite3, sys, unicodedata
from pathlib import Path

from argon2.low_level import Type, hash_secret_raw
from blake3 import blake3
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.kdf.hkdf import HKDF
from nacl.bindings import crypto_aead_xchacha20poly1305_ietf_decrypt as xchacha_open


def argon2id(password, kdf):
    password = unicodedata.normalize("NFC", password).encode()
    return hash_secret_raw(password, bytes.fromhex(kdf["salt"]), kdf["t"], kdf["m_kib"], kdf["p"], 32, Type.ID, 19)

def subkey(key, purpose):
    return HKDF(hashes.SHA256(), 32, b"pim/v1/hkdf", purpose.encode()).derive(key)

def unseal(key, aad, sealed):
    """version (1) ‖ nonce (24) ‖ ciphertext ‖ tag (16)"""
    assert sealed[0] == 1, "unknown version"
    return xchacha_open(sealed[25:], aad.encode(), sealed[1:25], key)

def canonical(v):
    """The header's content as it is hashed: sorted keys, a comma after each."""
    if isinstance(v, dict):
        return "{" + "".join(f"{json.dumps(k, ensure_ascii=False)}:{canonical(v[k])}," for k in sorted(v)) + "}"
    if isinstance(v, list):
        return "[" + "".join(canonical(x) + "," for x in v) + "]"
    return json.dumps(v, ensure_ascii=False)


folder, account = Path(sys.argv[1]), sys.argv[2]
password = getpass.getpass("Vault password: ") if sys.stdin.isatty() else sys.stdin.readline().rstrip("\n")
db = sqlite3.connect(f"file:{next(folder.glob('*.db'))}?mode=ro", uri=True)
number, kdf, verifier = db.execute("SELECT id, kdf, verifier FROM accounts WHERE name = ?", [account]).fetchone()

auth_key = subkey(argon2id(password, json.loads(kdf)), "pim/v1/server-auth")
assert blake3(auth_key).digest() == verifier
print("sign-in:     the server holds BLAKE3(HKDF(Argon2id(password)))")

header = json.loads(db.execute("SELECT data FROM headers WHERE account = ?", [number]).fetchone()[0])
vault = header["vault_id"]
assert json.loads(kdf)["salt"] != header["master"]["kdf"]["salt"]
master = unseal(argon2id(password, header["master"]["kdf"]), "pim/v1/wrapped-master-key", bytes.fromhex(header["master"]["sealed"]))
assert len(master) == 32 and master != auth_key
print("master key:  256 bits, opened with the password under a different salt")

mac = header.pop("mac")
header.setdefault("rev", 0)
assert blake3(canonical(header).encode(), key=subkey(master, "header-mac/v1")).hexdigest() == mac
print("header:      its keyed hash is right")

nonces, first = set(), None
records = db.execute("SELECT device, data FROM records WHERE account = ? ORDER BY device, seq", [number]).fetchall()
for device, sealed in records:
    plain = json.loads(unseal(subkey(master, "sync/v1/records"), f"pim/v1/sync-record/{vault}", sealed))
    assert plain["device"] == device
    nonces.add(sealed[1:25])
    first = first or plain
assert len(nonces) == len(records)
print(f"records:     {len(records)} decrypted, each with its own nonce and from the right device")

wanted = {}
def find(v):
    if isinstance(v, dict):
        if isinstance(v.get("blob"), str) and len(v["blob"]) == 64:
            wanted[blake3(v["blob"].encode(), key=subkey(master, "sync/v1/blob-name")).hexdigest()] = v["blob"]
        for x in v.values(): find(x)
    elif isinstance(v, list):
        for x in v: find(x)
for _, sealed in records:
    find(json.loads(unseal(subkey(master, "sync/v1/records"), f"pim/v1/sync-record/{vault}", sealed)))
done = 0
for (name,) in db.execute("SELECT name FROM blobs WHERE account = ?", [number]):
    path = next((p for p in folder.rglob(name) if p.is_file()), None)
    if path and name in wanted:
        plain = unseal(subkey(master, "blob"), f"pim/v1/blob/{wanted[name]}", path.read_bytes())
        assert blake3(plain).hexdigest() == wanted[name]
        done += 1
print(f"attachments: {done} decrypted, names and contents match")
if "--show" in sys.argv:
    print(json.dumps(first, indent=2, ensure_ascii=False))
