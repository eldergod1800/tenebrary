#!/usr/bin/env python3
"""Writes cargo-sources.json for the Flatpak: every crate in Cargo.lock with
its checksum, as Flatpak builds have no network.
Run again whenever Cargo.lock changes: packaging/flatpak/cargo-sources.py"""
import json
import pathlib
import tomllib

here = pathlib.Path(__file__).resolve().parent
lock = tomllib.loads((here / "../../Cargo.lock").read_text())
out = []
for p in lock["package"]:
    source = p.get("source")
    if source is None:
        continue  # our own
    if source != "registry+https://github.com/rust-lang/crates.io-index":
        raise SystemExit(f"{p['name']}: can't handle {source}")
    name, version, sha = p["name"], p["version"], p["checksum"]
    dest = f"cargo/vendor/{name}-{version}"
    out.append({"type": "archive", "archive-type": "tar-gzip", "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
                "sha256": sha, "dest": dest})
    out.append({"type": "inline", "contents": json.dumps({"package": sha, "files": {}}), "dest": dest, "dest-filename": ".cargo-checksum.json"})
out.append({"type": "inline", "dest": "cargo", "dest-filename": "config.toml",
            "contents": '[source.vendored-sources]\ndirectory = "cargo/vendor"\n\n[source.crates-io]\nreplace-with = "vendored-sources"\n'})
(here / "cargo-sources.json").write_text(json.dumps(out, indent=1) + "\n")
print(len(out) // 2, "crates")
