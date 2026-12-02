#!/usr/bin/env bash
# The fuel tests, in the release profile the Deck runs; extra arguments go to `cargo test`.
set -euo pipefail

: "${CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER:?set it to a built wasm-test binary}"

if ! output=$(cargo test --locked "$@" --release --lib --target wasm32-unknown-unknown -- fuel:: --nocapture 2>&1); then
    printf '%s\n' "$output"
    exit 1
fi
printf '%s\n' "$output"
# A filter typo or an `ignore` that reaches the release build would otherwise pass without measuring anything.
for test in the_costliest_feed_fits_each_callback a_playlist_of_another_channel_fits_each_callback; do
    if ! grep -qE "^test fuel::tests::$test +\.\.\. ok$" <<<"$output"; then
        echo "the fuel test $test did not run and pass in the release profile" >&2
        exit 1
    fi
done
