#!/bin/sh
# Build the browser version of the game into web/dist/ (Step 4).
#
#   web/build.sh
#   python3 -m http.server --directory web/dist 8080    # then open localhost:8080
#
# Needs the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown)
# and wasm-bindgen-cli at the version of the wasm-bindgen crate in Cargo.lock.
# wasm-opt (Binaryen) is optional: it makes the module smaller.
set -eu
cd "$(dirname "$0")/.."

cargo build --profile web --target wasm32-unknown-unknown -p cc-game
rm -rf web/dist
wasm-bindgen --target web --no-typescript --remove-name-section \
    --remove-producers-section --out-dir web/dist --out-name cc-game \
    target/wasm32-unknown-unknown/web/cc-game.wasm
if command -v wasm-opt >/dev/null 2>&1; then
    # The features Rust's wasm32 target turns on by default.
    wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int \
        --enable-sign-ext --enable-reference-types --enable-multivalue \
        --enable-mutable-globals \
        -o web/dist/cc-game_bg.wasm web/dist/cc-game_bg.wasm
fi
cp web/index.html web/dist/
ls -l web/dist
echo "serve: python3 -m http.server --directory web/dist 8080"
