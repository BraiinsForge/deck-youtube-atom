#!/usr/bin/env bash
# The formatting, Clippy and test checks of `nix flake check`, without Nix.
set -euo pipefail

root=$(cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

cargo fmt -- --check
cargo clippy --locked --workspace --target wasm32-unknown-unknown --lib --tests -- -D warnings

# Cargo's checkout of bmc-main has no Git LFS content, and the runner does not build without its fonts.
: "${BMC_WASM_TEST_RUNNER:?set it to a built wasm-test binary; see the README}"
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=$BMC_WASM_TEST_RUNNER \
    cargo test --locked --lib --target wasm32-unknown-unknown
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=$BMC_WASM_TEST_RUNNER scripts/fuel.sh
