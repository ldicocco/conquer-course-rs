# Appendix D · The Primitives Table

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

| Move | Ground | Gap | Wall | LowBeam | WarpedWall | Bars | Rope | Trampoline | Cannonball |
|---|---|---|---|---|---|---|---|---|---|
| Run | done | done | done | done | done | - | - | done | done |
| Jump | done | done | done | done | done | done | done | done | done |
| Slide | done | done | done | done | done | - | - | - | done |
| Brace | done | - | done | - | done | done | done | done | - |
| LedgeGrab | - | done | done | - | done | - | - | - | - |
| Swing | - | - | - | - | - | done | done | - | - |
| Release | - | - | - | - | - | done | done | - | - |

35 implemented, 0 planned, 28 not applicable.

**Run**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | A/D ←/→ | accelerate to run_speed; slow down when released; both held = neutral |
| Gap | Implemented |  | running off an edge starts a fall; a jump is allowed for coyote_ticks more |
| Wall | Implemented |  | a wall stops horizontal motion; the top of a wall is ground |
| LowBeam | Implemented |  | a standing body hits a beam whose underside is below its head |
| WarpedWall | Implemented |  | hitting the curved face at wall_run_min_speed or more runs up it: rise = (wall_run_factor·vx)²/2g |
| Bars | NotApplicable |  | bars hang overhead; running passes beneath them |
| Rope | NotApplicable |  | a rope hangs overhead; running passes beneath it |
| Trampoline | Implemented |  | the bed is not ground: running onto it starts a low bounce at bounce_min_speed |
| Cannonball | Implemented |  | a ball that hits the body knocks it back at knockback_speed into a stumble; each ball hits once |

**Jump**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | W/↑/Space | on press: vy = jump_speed; a press up to jump_buffer_ticks before landing counts |
| Gap | Implemented | W/↑/Space | clears about run_speed × 2·jump_speed/g (≈6 m) at full speed |
| Wall | Implemented | W/↑/Space | clears a wall whose top is below the apex (≈0.9 m) or lands on it |
| LowBeam | Implemented | W/↑/Space | the head hits the underside; vertical speed drops to zero |
| WarpedWall | Implemented | W/↑/Space | a jump just before the base adds its upward speed: rise = ((wall_run_factor·vx)² + vy²)/2g |
| Bars | Implemented | W, then Q or E | jump to bring a hand within arm_reach of a bar, and press Q or E to hang from it |
| Rope | Implemented | W, then Q or E | jump to bring a hand within arm_reach of the rope; the run's speed starts the swing |
| Trampoline | Implemented | W/↑/Space | the bed returns restitution × impact speed; a jump pressed on contact adds jump_speed (at most bounce_max_speed) |
| Cannonball | Implemented | W/↑/Space | jump over a ball fired low enough that its top is below the apex |

**Slide**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | S/↓ while running | needs speed ≥ slide_min_speed; body slide_height tall for slide_ticks |
| Gap | Implemented |  | sliding off an edge starts a fall |
| Wall | Implemented |  | a wall stops the slide |
| LowBeam | Implemented | S/↓ | passes beams higher than slide_height; crawls on if the slide ends beneath one |
| WarpedWall | Implemented |  | behaves like a wall: the slide stops at the base |
| Bars | NotApplicable |  | bars are overhead |
| Rope | NotApplicable |  | a rope is overhead |
| Trampoline | NotApplicable |  | the bed gives under the body; there is nothing firm to slide on |
| Cannonball | Implemented | S/↓ while running | slide under a ball fired above slide_height |

**Brace**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | hold S/↓ in the air | landing faster than hard_landing_speed without a brace is a stumble |
| Gap | NotApplicable |  | nothing to land on |
| Wall | Implemented | hold S/↓ in the air | dropping from a wall top: same rule as ground |
| LowBeam | NotApplicable |  | a beam is not a landing surface |
| WarpedWall | Implemented | hold S/↓ in the air | dropping off the back platform: same rule as ground |
| Bars | Implemented | hold S/↓ after letting go | dropping from the bars: same rule as ground |
| Rope | Implemented | hold S/↓ after letting go | dropping from the rope: same rule as ground |
| Trampoline | Implemented | hold S/↓ | holding DOWN on contact absorbs the bounce: you stand on the bed |
| Cannonball | NotApplicable |  | a ball is not a landing surface |

**LedgeGrab**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | NotApplicable |  | flat ground has no edge to hang from |
| Gap | Implemented | Q or E, held | falling short against the far edge, catch it once a hand is within arm_reach; hold to pull up |
| Wall | Implemented | Q or E, held | touching a wall too high to jump, catch its top within arm_reach; hold to pull up |
| LowBeam | NotApplicable |  | a beam is crossed underneath, not climbed |
| WarpedWall | Implemented | Q or E, held | catch the lip at the top of the wall run; hold to pull up |
| Bars | NotApplicable |  | bars are caught with Swing |
| Rope | NotApplicable |  | a rope is caught with Swing |
| Trampoline | NotApplicable |  | a bed has no edge to hang from |
| Cannonball | NotApplicable |  | a flying ball can't be held |

**Swing**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | NotApplicable |  | nothing to hang from |
| Gap | NotApplicable |  | nothing to hang from |
| Wall | NotApplicable |  | walls are climbed with LedgeGrab |
| LowBeam | NotApplicable |  | too low to hang from |
| WarpedWall | NotApplicable |  | walls are climbed with LedgeGrab |
| Bars | Implemented | Q/E alternately; A/D pump | monkey bars: the free hand reaches the next bar only from a swing, d ≤ 2·arm_reach·sin θ |
| Rope | Implemented | Q or E, held; A/D pump | pendulum θ'' = −(g/L)·sin θ; letting go drops you |
| Trampoline | NotApplicable |  | nothing to hang from |
| Cannonball | NotApplicable |  | nothing to hang from |

**Release**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | NotApplicable |  | no swing to release |
| Gap | NotApplicable |  | no swing to release |
| Wall | NotApplicable |  | no swing to release |
| LowBeam | NotApplicable |  | no swing to release |
| WarpedWall | NotApplicable |  | no swing to release |
| Bars | Implemented | let go of Q/E | lache: fly on with the swing's tangential velocity and grab the next bar within reach |
| Rope | Implemented | let go of Q/E | fly off with the rope's tangential velocity |
| Trampoline | NotApplicable |  | no swing to release |
| Cannonball | NotApplicable |  | no swing to release |
