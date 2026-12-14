# The Referee

*Building a Deterministic Physics Obstacle-Course Game in Rust and Bevy*

A book about this repository: how the project works and how it was developed, one
step of [PLAN.md](../PLAN.md) at a time. It grew with the project, and now covers all
eleven steps (0–10) in 22 chapters and eight appendices.

- **Read:** [The-Referee.pdf](The-Referee.pdf) (the whole book), or the chapters
  below (Markdown with the code inlined).
- **Plan of the book:** [OUTLINE.md](OUTLINE.md). **Conventions:**
  [AUTHORING.md](AUTHORING.md).
- **Build:** `python3 tools/build_book.py all` from the repository root (needs
  pandoc 3, Typst 0.13+ and Graphviz). Preview one chapter with
  `python3 tools/build_book.py pdf --only 04`.
- **License:** [CC BY-NC-SA 4.0](../LICENSE-CC-BY-NC-SA) for the text, diagrams and
  images; the code excerpts are also available under the code's license (MIT or
  Apache-2.0).

## Contents

<!-- toc:start -->
[Preface](chapters/00-preface.md)


**Part I — The Project**

| | Chapter |
|---|---|
| 1 | [A Referee for an Obstacle Course](chapters/01-a-referee.md) |
| 2 | [Primitives First: Moves × Obstacles](chapters/02-primitives-first.md) |

**Part II — The Referee**

| | Chapter |
|---|---|
| 3 | [A World in a Lane](chapters/03-a-world-in-a-lane.md) |
| 4 | [One Tick](chapters/04-one-tick.md) |
| 5 | [Same Keys, Same Bits](chapters/05-same-keys-same-bits.md) |
| 6 | [Headless Tools and a Greedy Autopilot](chapters/06-headless-tools.md) |

**Part III — The Game Shell**

| | Chapter |
|---|---|
| 7 | [Bevy Around the Referee](chapters/07-bevy-around-the-referee.md) |
| 8 | [Seeing the Run](chapters/08-seeing-the-run.md) |
| 9 | [Instruments](chapters/09-instruments.md) |

**Part IV — Obstacles**

| | Chapter |
|---|---|
| 10 | [Warped Walls and Ledges](chapters/10-warped-walls-and-ledges.md) |
| 11 | [Bars, Ropes and the Lache](chapters/11-bars-ropes-lache.md) |
| 12 | [Trampolines and Cannonballs](chapters/12-trampolines-cannonballs.md) |

**Part V — Runs Worth Sharing**

| | Chapter |
|---|---|
| 13 | [Ghosts, Share Links and the Browser](chapters/13-ghosts-links-browser.md) |

**Part VI — The Solver**

| | Chapter |
|---|---|
| 14 | [Searching over Decision Points](chapters/14-searching-decision-points.md) |
| 15 | [Timing Windows and the Drum Lane](chapters/15-timing-windows.md) |

**Part VII — Making Courses**

| | Chapter |
|---|---|
| 16 | [The World Editor](chapters/16-world-editor.md) |
| 17 | [Fixing Courses without AI](chapters/17-fixing-courses.md) |

**Part VIII — Learning**

| | Chapter |
|---|---|
| 18 | [The Dojo](chapters/18-dojo.md) |
| 19 | [The Labs](chapters/19-labs.md) |

**Part IX — Characters and Community**

| | Chapter |
|---|---|
| 20 | [Characters Driven by the Simulator](chapters/20-characters.md) |
| 21 | [A Server that Replays Every Run](chapters/21-server.md) |
| 22 | [Real Places, Time of Day and Film](chapters/22-extras.md) |

**Appendices**

| | Chapter |
|---|---|
| A | [Setting Up and Building](chapters/A-setup.md) |
| B | [Command Reference](chapters/B-commands.md) |
| C | [The Body's Numbers](chapters/C-body-numbers.md) |
| D | [The Primitives Table](chapters/D-primitives-table.md) |
| E | [File Formats](chapters/E-file-formats.md) |
| F | [Glossary](chapters/F-glossary.md) |
| G | [Development Log](chapters/G-development-log.md) |
| H | [Further Reading](chapters/H-further-reading.md) |
<!-- toc:end -->
