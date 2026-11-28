# Authoring guide: *The Referee*

The conventions follow *Bevy Beyond Games* (`../bevy-beyond-games/tools/AUTHORING.md`),
adapted to a single book about one project. Read [OUTLINE.md](OUTLINE.md) for the scope
of every chapter.

## When to write

The book follows the project. When a step of PLAN.md is built, write (or extend) its
chapters, add the step's entries to the appendices (commands, numbers, formats,
glossary, development log), and rebuild. A chapter is never written ahead of its code.

## Reader and tone

- An experienced Rust programmer. Some Bevy knowledge helps; Bevy itself is taught in
  *Bevy Beyond Games*, so refer to its chapters ("*Bevy Beyond Games*, Volume 1,
  Chapter 9") instead of re-teaching.
- Two threads in every chapter: **how it works** and **how it was developed** (the
  order of the work, measurements, bugs and how they were found, decisions changed).
- Answer **why** before **how**. Explain every non-obvious line of included code.
- Voice: clear, precise, second person ("you"), American spelling. No hype, no
  filler, no emojis, no HTML.
- Game vocabulary is fine here (this is a game), but keep the referee idea central.

## Accuracy

1. Every Rust snippet presented as working code is included from a file that
   compiles, with `{{#include}}`. Fragments that are not compiled (earlier versions,
   "don't do this", sketches) use ```` ```rust,ignore ````.
2. Every output shown is copied from a real run.
3. Earlier versions of code that no longer exist are shown as `rust,ignore` and
   introduced as such ("the first version looked like this").
4. Verify Bevy API names against Bevy 0.20.1, and crate APIs against the versions in
   the workspace's `Cargo.toml`.

## Layout

```text
book/src/SUMMARY.md       chapters in order, planned ones too
book/src/NN-slug.md       chapter sources; A-…H- appendices
book/diagrams/chNN-*.dot  Graphviz sources (rendered to book/images/*.svg)
book/images/screens/      screenshots (cc-game --screenshot or --film, headless Chrome)
book/generated/           generated: Appendices C and D's tables, from cc-cli
book/chapters/            generated: chapters with code inlined
book/.build/              generated: build intermediates (not committed)
book/The-Referee.pdf      generated: the whole book
```

Build with `python3 tools/build_book.py all` (generate, check, diagrams, chapters,
contents, PDF). Preview one chapter with `python3 tools/build_book.py pdf --only 04`.

## Markdown

- GitHub-flavored Markdown. H1 = title only, no number (the build adds "Chapter N").
  H2/H3/H4 only.
- Chapter skeleton: opening (1–3 paragraphs), **In this chapter you will learn:**
  with 4–7 bullets, sections, a "How it was built" section (the development story),
  "Common pitfalls" (optional), "Summary" (bullets), "Exercises" (3–5, each with a
  "*Hint:*" line).
- Length: 3,000–6,000 words of prose per chapter, plus code.
- Lines wrapped near 88 columns, like the code (`rustfmt.toml`).
- Includes, with paths relative to the Markdown file:

  ````markdown
  ```rust
  {{#include ../../crates/cc-sim/src/sim.rs:step_velocity}}
  ```
  ````

  Anchors: `// ANCHOR: name` … `// ANCHOR_END: name` (or `#` in TOML). Prefer anchors
  over line ranges. Mention the file the first time a snippet appears.
- Fences: `rust`, `rust,ignore`, `toml`, `ron`, `sh` (commands), `text` (output).
- Callouts sparingly: `> [!NOTE]`, `> [!TIP]`, `> [!IMPORTANT]`, `> [!WARNING]`.
- Figures: an image alone in its paragraph; the alt text is the caption and is a full
  sentence.
- Tables: pipe tables, at most 5 columns.
- Math: `$...$` and `$$...$$` where it helps.
- Cross-references: "Chapter 4", "Appendix C".

## Diagrams

Graphviz, same visual language as *Bevy Beyond Games*: rounded boxes, Helvetica 11,
`rankdir=LR` for flows, ≤ 15 nodes. Colors: simulator/referee `#dbeafe`/`#1d4ed8`,
Bevy systems `#ffedd5`/`#c2410c`, resources/data `#f3e8ff`/`#7e22ce`, tools/tests
`#dcfce7`/`#15803d`, neutral `#f1f5f9`/`#475569`.

## Screenshots

```sh
cargo run -p cc-game -- --tape crates/cc-sim/tests/golden/training.golden.ron \
    --screenshot book/images/screens/ch09_debug_gap.png --shot-tick 330
```

Look at every screenshot before embedding it; the caption must say what it shows. A
screenshot keeps the scene as it was when it was taken, so a caption must not quote a
number (a height, a time) that the picture contradicts. Native screenshots of an idle
session can come out black (a 15,057-byte PNG): retake them, or use a film frame
(`--film` renders offscreen) or the browser build in headless Chrome.
