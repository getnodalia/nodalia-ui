#!/usr/bin/env python3
"""Fetch the reference images of the kittest snapshot tests.

They are upstream egui's own images. Upstream keeps them in Git LFS; Nodalia UI does not use LFS, and
does not commit them either, so that apps depending on this repository do not download them. This
script gets them from the upstream release tag and checks each one against `snapshots.tsv`
(path, SHA-256, size). A tracked file is left alone: an image Nodalia changes on purpose is committed
(`git add -f`) and its row removed from the list.

Usage: scripts/fetch_snapshots.py
"""

import hashlib
import sys
import time
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

TAG = "0.37.0"
BASE = f"https://media.githubusercontent.com/media/emilk/egui/{TAG}/"
ROOT = Path(__file__).resolve().parent.parent
LIST = Path(__file__).resolve().parent / "snapshots.tsv"


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def fetch(row: tuple[str, str, int]) -> str | None:
    """Download one image if needed. Returns an error message, or None."""
    path, sha256, size = row
    target = ROOT / path
    if target.is_file() and digest(target.read_bytes()) == sha256:
        return None
    error = ""
    for attempt in range(4):
        try:
            with urllib.request.urlopen(BASE + urllib.parse.quote(path), timeout=60) as reply:
                data = reply.read(size + 1)
        except OSError as err:
            error = str(err)
            time.sleep(2**attempt)
            continue
        if digest(data) != sha256:
            return f"{path}: the download does not match its SHA-256"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        return None
    return f"{path}: {error}"


def main() -> int:
    rows = []
    for line in LIST.read_text(encoding="utf-8").splitlines():
        path, sha256, size = line.split("\t")
        rows.append((path, sha256, int(size)))
    with ThreadPoolExecutor(8) as pool:
        errors = [e for e in pool.map(fetch, rows) if e]
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    print(f"{len(rows) - len(errors)} of {len(rows)} snapshot images ready")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
