#!/usr/bin/env bash
# Downloads all officially published H5P Content Type Hub libraries compatible with H5P Core 1.28
# from https://hub-api.h5p.org/v1/content-types/ into assets/h5p/libraries-v128.
#
#   scripts/fetch-official-libraries.sh
#
# Needs python3 (stdlib only) and internet access.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="$here/assets/h5p/libraries-v128"

python3 - "$target" << 'PY'
import concurrent.futures
import io
import json
import os
import shutil
import sys
import tempfile
import urllib.parse
import urllib.request
import uuid
import zipfile

target_dir = sys.argv[1]
HUB_BASE = os.environ.get("H5P_OFFICIAL_HUB_URL", "https://hub-api.h5p.org/v1").rstrip("/")
CORE_MAJOR = 1
CORE_MINOR = 28

def fetch_registry():
    req = urllib.request.Request(
        f"{HUB_BASE}/content-types/",
        data=urllib.parse.urlencode({"uuid": str(uuid.uuid4())}).encode("utf-8"),
        headers={"Content-Type": "application/x-www-form-urlencoded", "User-Agent": "H5P-Studio/0.2"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))

def is_compatible(ct):
    req_api = ct.get("coreApiVersionNeeded") or {}
    maj = int(req_api.get("major", 1))
    minv = int(req_api.get("minor", 0))
    return (maj, minv) <= (CORE_MAJOR, CORE_MINOR)

def download_ct(ct_id):
    url = f"{HUB_BASE}/content-types/{urllib.parse.quote(ct_id, safe='')}"
    req = urllib.request.Request(url, headers={"User-Agent": "H5P-Studio/0.2"})
    with urllib.request.urlopen(req, timeout=60) as resp:
        return ct_id, resp.read()

print(f"Querying official H5P Content Type Hub ({HUB_BASE}/content-types/)...")
registry = fetch_registry()
content_types = registry.get("contentTypes", [])
compatible = [ct for ct in content_types if is_compatible(ct)]
skipped = [ct["id"] for ct in content_types if not is_compatible(ct)]
print(f"Found {len(content_types)} official content types ({len(compatible)} compatible with Core {CORE_MAJOR}.{CORE_MINOR}).")
if skipped:
    print(f"Skipped (require newer core API): {', '.join(skipped)}")

staging = tempfile.mkdtemp(prefix="h5p-official-libs-")
try:
    installed_patches = {}  # folder_name -> patchVersion

    def merge_archive(ct_id, raw_bytes):
        with zipfile.ZipFile(io.BytesIO(raw_bytes)) as zf:
            # Group members by top-level directory containing library.json
            lib_roots = {}
            for name in zf.namelist():
                parts = name.split("/")
                if len(parts) == 2 and parts[1] == "library.json":
                    meta = json.loads(zf.read(name).decode("utf-8"))
                    lib_roots[parts[0]] = meta

            for top, meta in lib_roots.items():
                mn = meta["machineName"]
                maj = int(meta["majorVersion"])
                minv = int(meta["minorVersion"])
                patch = int(meta.get("patchVersion", 0))
                folder = f"{mn}-{maj}.{minv}"
                prev_patch = installed_patches.get(folder, -1)
                if patch <= prev_patch:
                    continue
                dest = os.path.join(staging, folder)
                if os.path.exists(dest):
                    shutil.rmtree(dest)
                os.makedirs(dest, exist_ok=True)
                prefix = top + "/"
                for info in zf.infolist():
                    if not info.filename.startswith(prefix) or info.is_dir():
                        continue
                    rel = info.filename[len(prefix):]
                    if not rel or ".." in rel.split("/"):
                        continue
                    out_path = os.path.join(dest, rel)
                    os.makedirs(os.path.dirname(out_path), exist_ok=True)
                    with zf.open(info) as src, open(out_path, "wb") as dst:
                        shutil.copyfileobj(src, dst)
                installed_patches[folder] = patch

    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        futs = [pool.submit(download_ct, ct["id"]) for ct in compatible]
        for i, fut in enumerate(concurrent.futures.as_completed(futs), 1):
            ct_id, data = fut.result()
            merge_archive(ct_id, data)
            if i % 10 == 0 or i == len(compatible):
                print(f"  Downloaded & extracted {i}/{len(compatible)} official content types...")

    set_meta = {
        "source": f"{HUB_BASE}/content-types/",
        "coreApi": f"{CORE_MAJOR}.{CORE_MINOR}",
        "officialContentTypes": sorted(ct["id"] for ct in compatible),
        "libraryCount": len(installed_patches),
    }
    with open(os.path.join(staging, "SET.json"), "w", encoding="utf-8") as f:
        json.dump(set_meta, f, indent=2)
        f.write("\n")

    if os.path.exists(target_dir):
        shutil.rmtree(target_dir)
    os.makedirs(os.path.dirname(target_dir), exist_ok=True)
    shutil.move(staging, target_dir)
    print(f"Installed {len(installed_patches)} official H5P libraries into {target_dir}")
except Exception:
    shutil.rmtree(staging, ignore_errors=True)
    raise
PY
