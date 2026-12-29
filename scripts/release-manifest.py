#!/usr/bin/env python3
"""Writes latest.json (in-app updater) and SHA256SUMS.txt for a folder that holds all files of a release.

    scripts/release-manifest.py <folder> <tag> <owner/repo>

Fails when a platform or its signature is missing, so a release can't go out that leaves installed apps without updates.
"""
import datetime
import hashlib
import json
import pathlib
import sys

folder, tag, repo = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
version = tag.removeprefix("v")


def signed(name):
    sig = folder / f"{name}.sig"
    if not (folder / name).is_file() or not sig.is_file():
        sys.exit(f"missing in {folder}: {name} or its .sig")
    return {
        "url": f"https://github.com/{repo}/releases/download/{tag}/{name}",
        "signature": sig.read_text(encoding="utf-8").strip(),
    }


mac = signed("H5P.Studio.app.tar.gz")
manifest = {
    "version": version,
    "notes": f"H5P Studio {tag}",
    "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": {
        "darwin-aarch64": mac,
        "darwin-x86_64": mac,
        "windows-x86_64": signed(f"H5P.Studio_{version}_x64-setup.exe"),
        "linux-x86_64": signed(f"H5P.Studio_{version}_amd64.AppImage"),
    },
}
for name in (f"H5P.Studio_{version}_universal.dmg", f"H5P.Studio_{version}_x64_en-US.msi", f"H5P.Studio_{version}_amd64.deb"):
    if not (folder / name).is_file():
        sys.exit(f"missing in {folder}: {name}")

(folder / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
sums = [
    f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n"
    for p in sorted(folder.iterdir())
    if p.is_file() and p.suffix != ".sig" and p.name not in ("latest.json", "SHA256SUMS.txt")
]
(folder / "SHA256SUMS.txt").write_text("".join(sums), encoding="utf-8")
print("latest.json:", ", ".join(manifest["platforms"]))
print("".join(sums), end="")
