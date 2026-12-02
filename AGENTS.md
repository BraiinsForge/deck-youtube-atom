# deck-youtube-atom workflow

- The repository is a library at the root and one example widget, `examples/youtube-channel`, a Rust cdylib with its
  `manifest.json` beside its `Cargo.toml`.
- The SDK is a Git dependency on bmc-main's `bmcpkgs/stable-26.11` branch. The flake input must point at the same
  revision as `Cargo.lock`; `scripts/package.py` refuses to package otherwise.
- Check with `nix flake check` or `./scripts/check.sh`, whose tests take the runner from `BMC_WASM_TEST_RUNNER` (see
  the README).
- Tests are `#[wasm_test]` (`use bmc_wasm_sdk::wasm_test;`), never a plain `#[test]`, which the wasm test runner does
  not see.
- A callback's work stays in a plain function the tests and the fuel probe call without a host: `FeedState::reply`,
  `FeedState::restore`, `thumbnails::decode_plan`, `view::card`. The callbacks only feed them.
- The fuel probe (`src/fuel.rs`) is the gate for any change to the Atom reader, the restore from the cache or the
  card. It measures the release build: `scripts/fuel.sh`, which `check.sh` and `nix flake check` run.
- Capture and test fixtures are made up. Real feeds, titles and pictures stay in `.local/`, out of Git.
- The only YouTube source is the Atom feed; never read YouTube's HTML pages.
- The example's version moves in its `Cargo.toml` and its `manifest.json` for every delivered update; its UID stays.
- The `nix build .#captures` captures render the packaged example through software GL. They do not verify GPU output
  or installation on a physical Deck.
