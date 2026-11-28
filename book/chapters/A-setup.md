# Appendix A · Setting Up and Building

> [!NOTE]
> This appendix grows with the project. It covers Steps 0–4: the simulator, its tools,
> the game, its browser build, and this book. Step 3 needed no new setup; Step 4's
> browser build needs the WebAssembly target and `wasm-bindgen-cli`.

## The toolchain

The workspace pins Rust 1.100 in `rust-toolchain.toml`:

```toml
[toolchain]
channel = "1.100"
components = ["clippy", "rustfmt"]
```

With `rustup` installed, the first `cargo` command in the repository installs that
toolchain with Clippy and rustfmt. The manifest declares the same minimum
(`rust-version = "1.100"`) and edition 2024.

## Platform dependencies

The simulator and its tools are pure Rust and need nothing else. The game uses Bevy
0.20.1, which needs a few system libraries:

- **macOS:** the Xcode Command Line Tools (`xcode-select --install`).
- **Linux:** a C toolchain, `pkg-config`, and the development packages for ALSA, udev,
  X11/Wayland and xkbcommon (on Debian and Ubuntu, the command below).
- **Windows:** the Visual Studio C++ build tools.

```sh
sudo apt install g++ pkg-config libx11-dev libasound2-dev libudev-dev \
    libxkbcommon-x11-0 libwayland-dev libxkbcommon-dev
```

*Bevy Beyond Games*, Volume 1, Appendix A covers these in detail, including faster
linkers.

## Building and testing

From the repository root:

```sh
cargo build                     # cc-sim and cc-cli only (default-members): seconds
cargo test                      # their unit, physics and golden tests
cargo build -p cc-game          # the game; the first build compiles Bevy (minutes)
cargo test --workspace          # everything, including the game's wiring tests
cargo clippy --workspace --all-targets   # must be warning-free
cargo fmt --all
```

The workspace builds its own code at `opt-level = 1` and every dependency at
`opt-level = 3`, so the game runs smoothly in a debug build (Chapter 7):

```toml
# Bevy is slow fully unoptimized: our code at opt-level 1, all dependencies
# (Bevy included) at 3 (as in Bevy Beyond Games, Vol 1 Appendix A).
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3
```

For benchmarks, use `--release`: `cargo run -p cc-cli --release -- bench training`.

## The browser build

Step 4's browser build (Chapter 13) needs the `wasm32-unknown-unknown` target for the
pinned toolchain and `wasm-bindgen-cli` at exactly the version of the `wasm-bindgen`
crate in `Cargo.lock` (0.2.130); the workspace pins the crate with `=0.2.130` so the
two can't drift apart unnoticed. `wasm-opt` (from Binaryen) is optional and makes the
module smaller. The wasm tests run in node, so node must be installed.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
web/build.sh
python3 -m http.server --directory web/dist 8080
```

The first `web/build.sh` compiles Bevy for WebAssembly with the `web` profile (opt-level
`s`, thin LTO), about two minutes on an M4 Pro:

```toml
# The browser build (web/build.sh): optimized for size, one LTO pass across all
# crates. Download size matters more on the web than build time. Symbols are removed
# by wasm-bindgen (--remove-name-section), not by `strip`, which would also remove
# the section that tells wasm-bindgen which wasm features the module uses.
[profile.web]
inherits = "release"
opt-level = "s"
lto = "thin"
```

## Building the book

The book's sources are in `book/src/`. The build expands the `{{#include}}` directives
into `book/chapters/`, renders the diagrams, and typesets `book/The-Referee.pdf` with
pandoc and Typst. You need:

- Python 3.11 or newer;
- pandoc 3 (`brew install pandoc`, or your distribution's package);
- Typst 0.13 or newer (`brew install typst`, or `cargo install typst-cli`);
- Graphviz for `dot` (`brew install graphviz`).

```sh
python3 tools/build_book.py all            # generate, check, diagrams, chapters, contents, PDF
python3 tools/build_book.py check          # includes, anchors, images, headings
python3 tools/build_book.py pdf --only 04  # a preview of Chapter 4 in book/.build/
```

`generate` runs `cc-cli` to rewrite `book/generated/*.md`, which Appendices C and D
include. Chapter sources include code with anchors placed by `tools/anchor.py`
(Appendix B).
