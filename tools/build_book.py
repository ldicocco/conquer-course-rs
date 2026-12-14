#!/usr/bin/env python3
"""Build tool for the book *The Referee* (book/).

Adapted from the tooling of *Bevy Beyond Games* for a single book.

Sub-commands
    check [FILES...]   validate includes, anchors, images and headings (default: every book/src/*.md)
    md                 expand includes -> book/chapters/NN-slug.md (numbered titles)
    diagrams           render book/diagrams/*.dot -> book/images/*.svg
    pdf [--only SLUG]  the whole book's PDF (pandoc -> Typst); with --only, a preview of
                       the matching chapters in book/.build/ instead (not kept)
    generate           regenerate book/generated/*.md from the code (cc-cli table/params)
    all                generate + check + diagrams + md + contents + pdf
    contents           refresh the contents block of book/README.md

Markdown sources live in book/src and use mdBook-style includes:
    {{#include ../../crates/cc-sim/src/sim.rs:anchor}}
    {{#include ../../crates/cc-sim/src/sim.rs}}
    {{#include ../../crates/cc-sim/src/sim.rs:10:20}}
Anchors are delimited by `// ANCHOR: name` and `// ANCHOR_END: name` lines (or `#`).
SUMMARY.md lists every planned chapter; chapters without a source file yet are skipped
by the build and shown as planned in book/README.md.

Requirements: Python 3.11+, pandoc 3.x, Typst 0.13+, Graphviz (`dot`).
"""

from __future__ import annotations

import argparse
import datetime
import re
import shutil
import subprocess
import sys
import textwrap
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ROOT / "tools"
BOOK = ROOT / "book"
SRC = BOOK / "src"
CHAPTERS = BOOK / "chapters"
DIAGRAMS = BOOK / "diagrams"
IMAGES = BOOK / "images"
BUILD = BOOK / ".build"
PDF = BOOK / "The-Referee.pdf"
GENERATED = BOOK / "generated"
README = BOOK / "README.md"
FILTER = TOOLS / "pandoc" / "filters.lua"

INCLUDE_RE = re.compile(r"\{\{#include\s+([^}\s]+)\s*\}\}")
ANCHOR_RE = re.compile(r"^\s*(?://|#)\s*ANCHOR(_END)?:\s*([A-Za-z0-9_\-]+)")
GLUED_ANCHOR_RE = re.compile(r"\S\s*(?://|#)\s*ANCHOR(_END)?:\s*[A-Za-z0-9_\-]+\s*$")
IMAGE_RE = re.compile(r"!\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
FENCE_RE = re.compile(r"^(\s*)(`{3,}|~{3,})(.*)$")

TEMPLATE_IMPORT = '#import "/tools/typst/book.typ": *'
FRAGMENT_IMPORT = '#import "/tools/typst/book.typ": callout, learn-box\n'


# --------------------------------------------------------------------------------------
# Book structure
# --------------------------------------------------------------------------------------

@dataclass
class Entry:
    kind: str          # "preface" | "chapter" | "appendix" | "part"
    file: str | None   # source file name in book/src (None for parts)
    title: str
    label: str = ""    # "1", "2", ... or "A", "B", ...
    part_intro: str | None = None


def read_summary() -> list[Entry]:
    entries: list[Entry] = []
    chapter_no = appendix_no = 0
    in_appendix = False
    for raw in (SRC / "SUMMARY.md").read_text().splitlines():
        line = raw.strip()
        if not line or line == "# Summary":
            continue
        m_part = re.match(r"^#\s+(.*)$", line)
        if m_part:
            title = m_part.group(1).strip()
            in_appendix = title.lower().startswith("appendi")
            entries.append(Entry("part", None, title))
            continue
        m_link = re.match(r"^(?:[-*]\s+)?\[(.*?)\]\((.*?)\)\s*$", line)
        if not m_link:
            continue
        title, file = m_link.group(1), m_link.group(2)
        if file.startswith("part-"):
            if entries and entries[-1].kind == "part":
                entries[-1].part_intro = file
            continue
        if not line.startswith(("-", "*")):
            entries.append(Entry("preface", file, title))
        elif in_appendix:
            entries.append(Entry("appendix", file, title, chr(ord("A") + appendix_no)))
            appendix_no += 1
        else:
            chapter_no += 1
            entries.append(Entry("chapter", file, title, str(chapter_no)))
    return entries


def written(entry: Entry) -> bool:
    return entry.file is not None and (SRC / entry.file).exists()


# --------------------------------------------------------------------------------------
# Includes
# --------------------------------------------------------------------------------------

class IncludeError(Exception):
    pass


def extract(path: Path, selector: str | None) -> str:
    if not path.exists():
        raise IncludeError(f"included file not found: {path}")
    lines = path.read_text().splitlines()
    if selector is None:
        body = lines
    elif re.fullmatch(r"\d*:\d*", selector):
        a, b = selector.split(":")
        body = lines[(int(a) - 1 if a else 0):(int(b) if b else len(lines))]
    else:
        body, inside, found = [], False, False
        for ln in lines:
            m = ANCHOR_RE.match(ln)
            if m and m.group(2) == selector:
                inside, found = (False, found) if m.group(1) else (True, True)
                continue
            if inside:
                body.append(ln)
        if not found:
            raise IncludeError(f"anchor '{selector}' not found in {path}")
        if inside:
            raise IncludeError(f"anchor '{selector}' has no ANCHOR_END in {path}")
    body = [ln for ln in body if not ANCHOR_RE.match(ln)]
    for ln in body:
        if GLUED_ANCHOR_RE.search(ln):
            raise IncludeError(f"anchor comment after code would be printed, in {path}: "
                               f"{ln.strip()!r} (rustfmt glues one after a closing brace)")
    while body and not body[0].strip():
        body.pop(0)
    while body and not body[-1].strip():
        body.pop()
    return textwrap.dedent("\n".join(body))


def expand_includes(md_path: Path, text: str) -> str:
    def repl(m: re.Match) -> str:
        parts = m.group(1).split(":", 1)
        code = extract((md_path.parent / parts[0]).resolve(), parts[1] if len(parts) > 1 else None)
        line_start = text.rfind("\n", 0, m.start()) + 1
        indent = text[line_start:m.start()]
        if indent and not indent.strip():
            code = "\n".join((indent + l) if l.strip() and i else l for i, l in enumerate(code.split("\n")))
        return code

    return INCLUDE_RE.sub(repl, text)


def normalize_fences(text: str) -> str:
    out = []
    for ln in text.splitlines():
        m = FENCE_RE.match(ln)
        if m and m.group(3).strip():
            lang = m.group(3).strip().split(",")[0].split()[0]
            if lang in ("console", "shell", "bash", "zsh"):
                lang = "sh"
            ln = f"{m.group(1)}{m.group(2)}{lang}"
        out.append(ln)
    return "\n".join(out) + ("\n" if text.endswith("\n") else "")


# --------------------------------------------------------------------------------------
# check
# --------------------------------------------------------------------------------------

def strip_code(text: str) -> str:
    out, inside = [], False
    for ln in text.splitlines():
        if FENCE_RE.match(ln):
            inside = not inside
            continue
        if not inside:
            out.append(ln)
    return "\n".join(out)


def check_file(md: Path) -> list[str]:
    errors: list[str] = []
    name = md.relative_to(ROOT)
    text = md.read_text()
    for m in INCLUDE_RE.finditer(text):
        parts = m.group(1).split(":", 1)
        try:
            if not extract((md.parent / parts[0]).resolve(), parts[1] if len(parts) > 1 else None).strip():
                errors.append(f"{name}: include '{m.group(1)}' is empty")
        except IncludeError as e:
            errors.append(f"{name}: {e}")
    for m in IMAGE_RE.finditer(text):
        ref = m.group(1)
        p = (md.parent / ref).resolve()
        if not p.exists() and not (p.suffix == ".svg" and (DIAGRAMS / (p.stem + ".dot")).exists()):
            errors.append(f"{name}: image not found: {ref}")
    if sum(1 for ln in text.splitlines() if FENCE_RE.match(ln)) % 2:
        errors.append(f"{name}: odd number of code fences")
    h1 = re.findall(r"^# ", strip_code(text), re.M)
    if len(h1) != 1:
        errors.append(f"{name}: expected exactly one H1 heading, found {len(h1)}")
    if re.search(r"^#{5,} ", strip_code(text), re.M):
        errors.append(f"{name}: H5+ heading")
    return errors


def cmd_check(files: list[str]) -> int:
    paths = [Path(f).resolve() for f in files] or sorted(SRC.glob("*.md"))
    errors: list[str] = []
    n = 0
    for p in paths:
        if p.name == "SUMMARY.md" or p.name.startswith("part-"):
            continue
        errors += check_file(p)
        n += 1
    for e in read_summary():
        if e.kind != "part" and e.file and not written(e):
            print(f"planned: {e.file}")
    for e in errors:
        print("error:", e)
    print(f"checked {n} file(s): {len(errors)} error(s)")
    return 1 if errors else 0


# --------------------------------------------------------------------------------------
# md, diagrams, contents
# --------------------------------------------------------------------------------------

def numbered_title(entry: Entry, text: str) -> str:
    def fix(m: re.Match) -> str:
        title = m.group(1).strip()
        if entry.kind == "chapter":
            return f"# Chapter {entry.label} · {title}"
        if entry.kind == "appendix":
            return f"# Appendix {entry.label} · {title}"
        return f"# {title}"

    return re.sub(r"^# (.*)$", fix, text, count=1, flags=re.M)


def cmd_md() -> int:
    CHAPTERS.mkdir(parents=True, exist_ok=True)
    n = 0
    for e in read_summary():
        if e.kind == "part" or not written(e):
            continue
        src = SRC / e.file
        text = normalize_fences(expand_includes(src, src.read_text()))
        (CHAPTERS / e.file).write_text(numbered_title(e, text))
        n += 1
    print(f"wrote {n} chapter file(s) to {CHAPTERS.relative_to(ROOT)}")
    return 0


def cmd_diagrams() -> int:
    n = 0
    for dot in sorted(DIAGRAMS.glob("*.dot")):
        IMAGES.mkdir(parents=True, exist_ok=True)
        svg = IMAGES / (dot.stem + ".svg")
        if svg.exists() and svg.stat().st_mtime >= dot.stat().st_mtime:
            continue
        subprocess.run(["dot", "-Tsvg", str(dot), "-o", str(svg)], check=True)
        n += 1
    print(f"rendered {n} diagram(s)")
    return 0


# Files generated from the code, included by appendices: (file, cc-cli arguments).
GENERATED_FILES = [
    ("primitives-table.md", ["table", "--markdown"]),
    ("params.md", ["params", "--markdown"]),
]


def cmd_generate() -> int:
    GENERATED.mkdir(parents=True, exist_ok=True)
    for name, args in GENERATED_FILES:
        res = subprocess.run(["cargo", "run", "-q", "-p", "cc-cli", "--", *args],
                             cwd=ROOT, capture_output=True, text=True, check=True)
        (GENERATED / name).write_text(res.stdout)
        print(f"generated {(GENERATED / name).relative_to(ROOT)}")
    return 0


TOC_START, TOC_END = "<!-- toc:start -->", "<!-- toc:end -->"


def cmd_contents() -> int:
    lines: list[str] = []
    for e in read_summary():
        if e.kind == "part":
            lines += [f"\n**{e.title}**\n", "| | Chapter |", "|---|---|"]
            continue
        title = f"[{e.title}](chapters/{e.file})" if written(e) else f"{e.title} (planned)"
        lines.append(f"{title}\n" if e.kind == "preface" else f"| {e.label} | {title} |")
    text = README.read_text()
    a, b = text.index(TOC_START), text.index(TOC_END) + len(TOC_END)
    README.write_text(text[:a] + TOC_START + "\n" + "\n".join(lines).strip("\n") + "\n" + TOC_END + text[b:])
    print(f"updated {README.relative_to(ROOT)}")
    return 0


# --------------------------------------------------------------------------------------
# pdf
# --------------------------------------------------------------------------------------

def run(cmd: list[str], cwd: Path | None = None) -> None:
    res = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    if res.returncode != 0:
        sys.stderr.write(res.stdout + res.stderr)
        raise SystemExit(f"command failed: {' '.join(cmd)}")
    if res.stderr.strip():
        sys.stderr.write(res.stderr)


def to_typst(src_md: Path, stem: str) -> Path:
    md = BUILD / f"{stem}.md"
    md.write_text(normalize_fences(expand_includes(src_md, src_md.read_text())))
    typ = BUILD / f"{stem}.typ"
    run(["pandoc", "-f", "gfm", "-t", "typst", "--wrap=preserve", "--lua-filter", str(FILTER),
         "-M", f"idprefix={stem}-", md.name, "-o", typ.name], cwd=BUILD)

    def fix(m):
        items = [x.strip() for x in m.group(1).split(",") if x.strip()]
        return "align: (" + ", ".join(("left" if x == "auto" else x) + " + horizon" for x in items) + ",)"

    body = re.sub(r"align: \(((?:auto|left|center|right|,)+)\)", fix, typ.read_text())
    typ.write_text(FRAGMENT_IMPORT + body)
    return typ


def compile_typst(main: Path, pdf: Path) -> None:
    run(["typst", "compile", "--root", str(ROOT), str(main), str(pdf)])


def typst_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def split_part_title(title: str) -> tuple[str, str]:
    for sep in (" — ", " - ", ": "):
        if sep in title:
            a, b = title.split(sep, 1)
            return a.strip(), b.strip()
    return title.strip(), ""


def about_page(date: str) -> str:
    return f"""
#page(header: none, footer: none)[
#set text(size: 9pt, fill: muted)
#set par(justify: false)
#v(1fr)
*#book-title* --- #book-subtitle

Copyright © 2026 #book-author

Working edition, {date}. This book grew with the project it describes: each chapter
was written when its step was built, and the appendices were extended with every
step. It targets Rust 1.100 (edition 2024) and Bevy 0.20.1.

Every program shown in this book is part of the project's Cargo workspace and was
compiled and run while the book was produced. Code excerpts are included verbatim from
those source files; program output is copied from real runs.

The project was inspired by *ConquerCourse*, a browser game by Han Qi described in the
article "ConquerCourse: Building a Physics and Computer Science Ninja game" (Level Up
Coding, November 2026). This book and its code are an independent work and are not
affiliated with that project.

This book (its text, diagrams and images) is licensed under the Creative Commons
Attribution-NonCommercial-ShareAlike 4.0 International License (CC BY-NC-SA 4.0). The
code, including the excerpts printed here, is available under the MIT license or the
Apache License, Version 2.0, at your option.
#v(1cm)
]
"""


def cmd_pdf(only: str | None = None) -> int:
    for tool in ("pandoc", "typst"):
        if not shutil.which(tool):
            raise SystemExit(f"{tool} is required")
    entries = read_summary()
    cmd_diagrams()
    BUILD.mkdir(parents=True, exist_ok=True)
    typs: dict[str, Path] = {}
    for e in entries:
        if e.kind == "part" and e.part_intro and (SRC / e.part_intro).exists():
            stem = Path(e.part_intro).stem
            typs[stem] = to_typst(SRC / e.part_intro, stem)
    previews = 0
    for e in entries:
        if e.kind == "part" or not written(e):
            continue
        stem = Path(e.file).stem
        if only is not None and not stem.startswith(only):
            continue
        typs[stem] = to_typst(SRC / e.file, stem)
        if only is not None:
            kind = e.kind if e.kind in ("chapter", "appendix") else "front"
            number = int(e.label) if e.kind == "chapter" else (ord(e.label) - 64 if e.kind == "appendix" else 1)
            main = BUILD / f"{stem}.main.typ"
            main.write_text(f'{TEMPLATE_IMPORT}\n#show: chapter-doc.with(kind: "{kind}", number: {number})\n'
                            f'#include "{typs[stem].name}"\n')
            pdf = BUILD / f"{stem}.pdf"
            compile_typst(main, pdf)
            previews += 1
            print(f"preview: {pdf.relative_to(ROOT)}")
    if only is not None:
        return 0 if previews else 1

    date = datetime.date.today().strftime("%B %Y")
    lines = [TEMPLATE_IMPORT, "#show: book-doc", f"#title-page(right: [Working edition · {date}])",
             about_page(date), "#toc()", '#set page(numbering: "i")']
    started = False
    mode = None
    for e in entries:
        if e.kind == "part":
            # Parts are only shown if at least one of their chapters is written.
            i = entries.index(e)
            members = []
            for f in entries[i + 1:]:
                if f.kind == "part":
                    break
                members.append(f)
            if not any(written(f) for f in members):
                continue
            if not started:
                lines += ['#set page(numbering: "1")', "#counter(page).update(1)"]
                started = True
            label, title = split_part_title(e.title)
            intro = "[]"
            if e.part_intro and Path(e.part_intro).stem in typs:
                intro = f'include "{typs[Path(e.part_intro).stem].name}"'
            lines.append(f"#part-page({typst_str(label)}, {typst_str(title)}, {intro})")
            continue
        stem = Path(e.file).stem
        if stem not in typs:
            continue
        if e.kind == "preface" and mode != "front":
            lines.append("#set heading(numbering: none)")
            mode = "front"
        elif e.kind == "chapter":
            if mode != "chapter":
                lines.append("#set heading(numbering: chapter-numbering, supplement: [Chapter])")
                mode = "chapter"
            lines.append(f"#start-chapter({int(e.label)})")
        elif e.kind == "appendix":
            if mode != "appendix":
                lines.append("#set heading(numbering: appendix-numbering, supplement: [Appendix])")
                mode = "appendix"
            lines.append(f"#start-chapter({ord(e.label) - 64})")
        lines.append(f'#include "{typs[stem].name}"')
    main = BUILD / "book.main.typ"
    main.write_text("\n".join(lines) + "\n")
    compile_typst(main, PDF)
    print(f"pdf: {PDF.relative_to(ROOT)}")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("check").add_argument("files", nargs="*")
    sub.add_parser("md")
    sub.add_parser("diagrams")
    sub.add_parser("contents")
    sub.add_parser("generate")
    sub.add_parser("pdf").add_argument("--only", help="preview only the chapters whose file name starts with this")
    sub.add_parser("all")
    a = ap.parse_args()
    if a.cmd == "check":
        return cmd_check(a.files)
    if a.cmd == "md":
        return cmd_md()
    if a.cmd == "diagrams":
        return cmd_diagrams()
    if a.cmd == "contents":
        return cmd_contents()
    if a.cmd == "generate":
        return cmd_generate()
    if a.cmd == "pdf":
        return cmd_pdf(a.only)
    if a.cmd == "all":
        cmd_generate()
        status = cmd_check([])
        cmd_diagrams()
        cmd_md()
        cmd_contents()
        return status | cmd_pdf()
    return 1


if __name__ == "__main__":
    sys.exit(main())
