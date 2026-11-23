# Appendix D · The Primitives Table

> [!NOTE]
> This appendix is generated from `crates/cc-sim/src/primitives.rs` by
> `cargo run -p cc-cli -- table --markdown`. Cells change from *Planned* to
> *Implemented* as the steps are built. It reflects the end of Step 2.

Every move the body can make, against every kind of obstacle. Chapter 2 explains the
table, its statuses and the tests that keep it complete. In the grid, `done` is
implemented, `planned` is decided and scheduled (Step 3), and `-` means the pair has no
meaning.

| Move | Ground | Gap | Wall | LowBeam | WarpedWall | Bars | Rope | Trampoline | Cannonball |
|---|---|---|---|---|---|---|---|---|---|
| Run | done | done | done | done | planned | - | - | planned | planned |
| Jump | done | done | done | done | planned | planned | planned | planned | planned |
| Slide | done | done | done | done | planned | - | - | - | planned |
| Brace | done | - | done | - | planned | planned | planned | planned | - |
| LedgeGrab | - | planned | planned | - | planned | - | - | - | - |
| Swing | - | - | - | - | - | planned | planned | - | - |
| Release | - | - | - | - | - | planned | planned | - | - |

14 implemented, 21 planned, 28 not applicable.

**Run**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | A/D ←/→ | accelerate to run_speed; slow down when released; both held = neutral |
| Gap | Implemented |  | running off an edge starts a fall; a jump is allowed for coyote_ticks more |
| Wall | Implemented |  | a wall stops horizontal motion; the top of a wall is ground |
| LowBeam | Implemented |  | a standing body hits a beam whose underside is below its head |
| WarpedWall | Planned |  | run speed at the base sets how high the wall run goes |
| Bars | NotApplicable |  | bars hang overhead; running passes beneath them |
| Rope | NotApplicable |  | a rope hangs overhead; running passes beneath it |
| Trampoline | Planned |  | the bed is not ground: running onto it starts a low bounce |
| Cannonball | Planned |  | a ball that hits the body knocks it back into a stumble |

**Jump**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | W/↑/Space | on press: vy = jump_speed; a press up to jump_buffer_ticks before landing counts |
| Gap | Implemented | W/↑/Space | clears about run_speed × 2·jump_speed/g (≈6 m) at full speed |
| Wall | Implemented | W/↑/Space | clears a wall whose top is below the apex (≈0.9 m) or lands on it |
| LowBeam | Implemented | W/↑/Space | the head hits the underside; vertical speed drops to zero |
| WarpedWall | Planned | W/↑/Space | a jump at the base starts the wall run |
| Bars | Planned | W then Q/E | jump to bring a hand within arm_reach of the first bar |
| Rope | Planned | W then hold E | jump to bring a hand within arm_reach of the rope |
| Trampoline | Planned | W/↑/Space | the bed returns its restitution × impact speed; a jump pressed on contact adds jump_speed |
| Cannonball | Planned | W/↑/Space | jump over a ball fired low enough that its top is below the apex |

**Slide**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | S/↓ while running | needs speed ≥ slide_min_speed; body slide_height tall for slide_ticks |
| Gap | Implemented |  | sliding off an edge starts a fall |
| Wall | Implemented |  | a wall stops the slide |
| LowBeam | Implemented | S/↓ | passes beams higher than slide_height; crawls on if the slide ends beneath one |
| WarpedWall | Planned |  | behaves like a wall: the slide stops at the base |
| Bars | NotApplicable |  | bars are overhead |
| Rope | NotApplicable |  | a rope is overhead |
| Trampoline | NotApplicable |  | the bed gives under the body; there is nothing firm to slide on |
| Cannonball | Planned | S/↓ while running | slide under a ball fired above slide_height |

**Brace**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | Implemented | hold S/↓ in the air | landing faster than hard_landing_speed without a brace is a stumble |
| Gap | NotApplicable |  | nothing to land on |
| Wall | Implemented | hold S/↓ in the air | dropping from a wall top: same rule as ground |
| LowBeam | NotApplicable |  | a beam is not a landing surface |
| WarpedWall | Planned | hold S/↓ in the air | dropping off the back platform |
| Bars | Planned | hold S/↓ after letting go | dropping from the bars |
| Rope | Planned | hold S/↓ after letting go | dropping from the rope |
| Trampoline | Planned | hold S/↓ in the air | bracing on landing absorbs the bounce: you stop on the bed |
| Cannonball | NotApplicable |  | a ball is not a landing surface |

**LedgeGrab**

| Obstacle | Status | Keys | Rule |
|---|---|---|---|
| Ground | NotApplicable |  | flat ground has no edge to hang from |
| Gap | Planned | E | catch the far edge when a hand is within arm_reach of it, then pull up |
| Wall | Planned | E | catch the top of a wall too high to jump, then pull up |
| LowBeam | NotApplicable |  | a beam is crossed underneath, not climbed |
| WarpedWall | Planned | E | catch the lip at the top of the wall run |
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
| Bars | Planned | Q/E alternately | monkey bars: each grab needs the next bar within arm_reach of the free hand |
| Rope | Planned | hold E; A/D pump | pendulum θ'' = −(g/L)·sin θ; letting go of E drops you |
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
| Bars | Planned | let go of Q/E | lache: fly on with the swing's tangential velocity to the next bar |
| Rope | Planned | let go of E | fly off with the rope's tangential velocity |
| Trampoline | NotApplicable |  | no swing to release |
| Cannonball | NotApplicable |  | no swing to release |
