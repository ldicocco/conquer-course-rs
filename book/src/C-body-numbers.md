# The Body's Numbers

> [!NOTE]
> The tables of this appendix are generated from the code by
> `cargo run -p cc-cli -- params --markdown` (`python3 tools/build_book.py generate`)
> and grow as `Params` does, so they always show the current code.

Every number that limits what the body can do is a field of `Params`
(`crates/cc-sim/src/params.rs`). Courses use `Params::EARTH` unless they override it;
lessons may change it. Chapter 2 explains why reach belongs here and not to a mesh, and
Chapter 20 how the rigged runner showed that the first `arm_reach`, 1.0 m, was too long:
it is 0.7 m, from the shoulder to the grip, so the hands reach 2.10 m overhead.
`swing_length` was shortened with it, from 1.5 to 1.2 m, so that a hanging body's center
of mass stays 0.9 m above its feet, at the hips (Chapter 11).

## Values

{{#include ../generated/params.md}}

Derived quantities use the continuous formulas. The simulator's stepped values differ
slightly, for reasons Chapter 5 explains: for example, `tests/physics.rs` requires the
measured range of a running jump to be within 1.5 ticks' worth of distance (8.75 cm at
7 m/s) of 5.99 m. The two warped-wall rows add the rise of a wall run at `run_speed`
to the overhead reach, without and with a jump at the foot of the wall (Chapter 10).

## The fields

The doc comment of each field states its meaning and unit:

```rust
{{#include ../../crates/cc-sim/src/params.rs:params_struct}}
```

## Plausibility

A test keeps the numbers that decide what a course can ask (the jump's apex, the
overhead reach and the highest safe drop), and the height of a hanging body's center of
mass, within the range of a real, athletic person. Changing a value so that one of them
leaves its range fails `cargo test`:

```rust
{{#include ../../crates/cc-sim/src/params.rs:plausible}}
```
