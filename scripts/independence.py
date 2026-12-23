#!/usr/bin/env python3
"""Measures how much of this repository is still the code of egui and winit.

Compares every Rust and shader file with the same file of the upstream releases the engine started
from, and writes the table of `docs/framework/independence.md`. A line that differs is not a line
written at Nodalia: part of the changes are ports of other people's work, which `PATCHES.md` and
`NOTICE` credit.

    scripts/independence.py            # print the table
    scripts/independence.py --write    # and put it in the document
    scripts/independence.py --check    # fail when the document says something else
"""

import argparse
import io
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCUMENT = ROOT / "docs/framework/independence.md"
EGUI = "https://codeload.github.com/emilk/egui/tar.gz/refs/tags/0.37.0"
WINIT = "https://codeload.github.com/rust-windowing/winit/tar.gz/refs/tags/v0.30.13"
SOURCES = {".rs", ".wgsl", ".glsl"}
START, END = "<!-- table -->\n", "<!-- /table -->\n"


def fetch(url: str, into: Path) -> Path:
    with urllib.request.urlopen(url, timeout=120) as answer:
        data = answer.read()
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        archive.extractall(into, filter="data")
    return next(p for p in into.iterdir() if p.is_dir())


def files(root: Path) -> dict[str, Path]:
    found = {}
    if root.is_dir():
        for path in sorted(root.rglob("*")):
            name = path.relative_to(root)
            if path.suffix in SOURCES and path.is_file() and "target" not in name.parts:
                found[name.as_posix()] = path
    return found


def lines(path: Path) -> int:
    return len(path.read_bytes().splitlines())


def added(old: Path, new: Path) -> int:
    run = subprocess.run(
        ["git", "diff", "--no-index", "--numstat", "--", str(old), str(new)],
        capture_output=True,
        text=True,
        check=False,
    )
    if run.returncode not in (0, 1):
        sys.exit(run.stderr)
    return int(run.stdout.split()[0]) if run.stdout else 0


def measure(ours: Path, upstream: Path) -> tuple[int, int]:
    """Lines in all, and lines that upstream does not have in the same file."""
    theirs = files(upstream)
    total = new = 0
    for name, path in files(ours).items():
        count = lines(path)
        total += count
        new += added(theirs[name], path) if name in theirs else count
    return total, new


def table() -> str:
    with tempfile.TemporaryDirectory() as scratch:
        egui = Path(scratch, "egui")
        winit = Path(scratch, "winit")
        egui.mkdir()
        winit.mkdir()
        egui, winit = fetch(EGUI, egui), fetch(WINIT, winit)
        parts = [(p.name, p, egui / "crates" / p.name) for p in sorted((ROOT / "crates").iterdir())]
        parts.append(("winit", ROOT / "winit", winit))
        rows = [(name, *measure(ours, theirs), theirs.is_dir()) for name, ours, theirs in parts]
        rows = [row for row in rows if row[1]]
    out = ["| Part | Lines | As upstream | Changed or new | Origin |", "|---|--:|--:|--:|---|"]
    for name, total, new, derived in rows:
        origin = "derived" if derived else "**own**"
        out.append(f"| `{name}` | {total:,} | {total - new:,} | {new:,} | {origin} |")
    total = sum(r[1] for r in rows)
    new = sum(r[2] for r in rows)
    own = sum(r[1] for r in rows if not r[3])
    out.append(f"| All | {total:,} | {total - new:,} | {new:,} | {own:,} own |")
    share = 100 * (total - new) / total
    out.append("")
    out.append(f"{share:.1f} % of the lines are as upstream wrote them; {100 * own / total:.1f} % are in parts of our own.")
    return "\n".join(out) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description="Measure what is still egui's and winit's.")
    parser.add_argument("--write", action="store_true")
    parser.add_argument("--check", action="store_true")
    options = parser.parse_args()
    made = table()
    print(made, end="")
    if options.write or options.check:
        text = DOCUMENT.read_text(encoding="utf-8")
        before, rest = text.split(START, 1)
        current, after = rest.split(END, 1)
        if options.check and current != made:
            sys.exit(f"{DOCUMENT.relative_to(ROOT)} is out of date: run scripts/independence.py --write")
        if options.write:
            DOCUMENT.write_text(before + START + made + END + after, encoding="utf-8")


if __name__ == "__main__":
    main()
