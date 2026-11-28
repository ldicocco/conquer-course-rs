# The Primitives Table

> [!NOTE]
> The tables of this appendix are generated from `crates/cc-sim/src/primitives.rs` by
> `cargo run -p cc-cli -- table --markdown` (`python3 tools/build_book.py generate`),
> so they always show the current code. Cells changed from *Planned* to *Implemented*
> as the steps were built; since Step 3 none is planned.

Every move the body can make, against every kind of obstacle. Chapter 2 explains the
table, its statuses and the tests that keep it complete. In the grid, `done` is
implemented (a test in `crates/cc-sim/tests/cells.rs` covers it), `planned` would be
decided but not yet built, and `-` means the pair has no meaning. Reach numbers in the
rules, such as `arm_reach`, are fields of `Params` (Appendix C).

One decision is open. The World Slicer found a dead band in the rules (Chapter 22):
steps between the jump's 0.9 m apex and the 1.4 m shoulder can be neither jumped nor
grabbed. A step-up move to close it would add cells to the table, decided before they
are coded.

{{#include ../generated/primitives-table.md}}
