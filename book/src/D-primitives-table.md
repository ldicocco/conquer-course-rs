# The Primitives Table

> [!NOTE]
> This appendix is generated from `crates/cc-sim/src/primitives.rs` by
> `cargo run -p cc-cli -- table --markdown`. Cells change from *Planned* to
> *Implemented* as the steps are built. It reflects the end of Step 2.

Every move the body can make, against every kind of obstacle. Chapter 2 explains the
table, its statuses and the tests that keep it complete. In the grid, `done` is
implemented, `planned` is decided and scheduled (Step 3), and `-` means the pair has no
meaning.

{{#include ../generated/primitives-table.md}}
