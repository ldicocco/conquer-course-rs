#!/usr/bin/env python3
"""Insert `ANCHOR`/`ANCHOR_END` comment pairs into a source file, for the book.

    python3 tools/anchor.py FILE NAME START [END] [--end-offset N] [--comment //]

START and END are substrings of lines. The anchor starts on the first line that
contains START and ends on the first line at or after it that contains END (or on the
first line equal to the start line's indentation + "}" if END is omitted), plus
--end-offset lines. The comments get the start line's indentation. An anchor that
already exists is left alone.
"""
import argparse
import sys
from pathlib import Path


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("file")
    ap.add_argument("name")
    ap.add_argument("start")
    ap.add_argument("end", nargs="?")
    ap.add_argument("--end-offset", type=int, default=0)
    ap.add_argument("--comment", default=None)
    a = ap.parse_args()
    path = Path(a.file)
    lines = path.read_text().split("\n")
    comment = a.comment or ("#" if path.suffix in (".toml", ".py") else "//")
    if any(l.strip() == f"{comment} ANCHOR: {a.name}" for l in lines):
        print(f"{path}: anchor {a.name} exists")
        return 0
    try:
        s = next(i for i, l in enumerate(lines) if a.start in l)
    except StopIteration:
        sys.exit(f"{path}: start not found: {a.start!r}")
    indent = lines[s][: len(lines[s]) - len(lines[s].lstrip())]
    if a.end is None:
        e = next(i for i in range(s, len(lines)) if lines[i] == indent + "}")
    else:
        try:
            e = next(i for i in range(s, len(lines)) if a.end in lines[i])
        except StopIteration:
            sys.exit(f"{path}: end not found after start: {a.end!r}")
    e += a.end_offset
    lines.insert(e + 1, f"{indent}{comment} ANCHOR_END: {a.name}")
    lines.insert(s, f"{indent}{comment} ANCHOR: {a.name}")
    path.write_text("\n".join(lines))
    print(f"{path}: {a.name} = lines {s + 1}..{e + 1}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
