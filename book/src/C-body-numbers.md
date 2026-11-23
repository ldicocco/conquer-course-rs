# The Body's Numbers

> [!NOTE]
> This appendix is generated from the code by `cargo run -p cc-cli -- params --markdown`
> and grows as `Params` does. It reflects the end of Step 2.

Every number that limits what the body can do is a field of `Params`
(`crates/cc-sim/src/params.rs`). Courses use `Params::EARTH` unless they override it;
lessons may change it (Chapter 2 explains why reach belongs here and not to a mesh).

## Values

{{#include ../generated/params.md}}

Derived quantities use the continuous formulas. The simulator's stepped values differ
slightly, for reasons Chapter 5 explains. For example, the measured range of a running
jump is within about 1.5 ticks' worth of distance of 5.99 m.

## The fields

The doc comment of each field states its meaning and unit:

```rust
{{#include ../../crates/cc-sim/src/params.rs:params_struct}}
```

## Plausibility

A test keeps the values within the range of a real, athletic teenager. Changing a
value outside it fails `cargo test`:

```rust
{{#include ../../crates/cc-sim/src/params.rs:plausible}}
```
