{ lib
, stdenv
, makeRustPlatform
, mkShell
, runCommand
, ii
, python3
, git
, pkg-config
, wayland
, src
, bmc-main
, wasm-capture
, fonts
}:
let
  toolchain = ii.rust.toolchain;
  rustPlatform = makeRustPlatform { cargo = toolchain; rustc = toolchain; };
  python = python3.withPackages (ps: [ ps.jsonschema ]);

  # Built alone from bmc-main's lock: its workspace build would also compile
  # every other crate's dependencies and mesa, several gigabytes the library never uses.
  # The renderer it links checks bmc-main's fonts at compile time.
  wasm-test-runner = rustPlatform.buildRustPackage {
    pname = "bmc-wasm-test-runner";
    version = bmc-main.shortRev;
    src = bmc-main;
    cargoLock = {
      lockFile = "${bmc-main}/Cargo.lock";
      allowBuiltinFetchGit = true;
    };
    cargoBuildFlags = [ "-p" "bmc-wasm-test-runner" ];
    nativeBuildInputs = [ pkg-config ];
    buildInputs = [ wayland ];
    env.BMC_FONTS_DIR = "${fonts}";
    doCheck = false;
  };

  mkCargo = pname: { nativeBuildInputs ? [ ], buildPhase, installPhase ? "touch $out" }:
    stdenv.mkDerivation {
      inherit pname src buildPhase installPhase;
      version = (lib.importTOML ../Cargo.toml).package.version;
      cargoDeps = rustPlatform.importCargoLock {
        lockFile = ../Cargo.lock;
        # One hash covers every crate Cargo.lock takes from the same bmc-main revision.
        outputHashes."bmc-wasm-sdk-0.2.0" = "sha256-eBI8tZGsXpv2jLD7ihcKHckq2xzF9nD+rU9LaCcVg+M=";
      };
      nativeBuildInputs = [ rustPlatform.cargoSetupHook toolchain ] ++ nativeBuildInputs;
    };
in
{
  inherit wasm-test-runner;

  fmt = mkCargo "deck-youtube-atom-fmt" { buildPhase = "cargo fmt -- --check"; };

  clippy = mkCargo "deck-youtube-atom-clippy" {
    buildPhase = "cargo clippy --locked --offline --workspace --target wasm32-unknown-unknown --lib --tests -- -D warnings";
  };

  tests = mkCargo "deck-youtube-atom-tests" {
    buildPhase = ''
      CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=${wasm-test-runner}/bin/wasm-test \
        cargo test --locked --offline --lib --target wasm32-unknown-unknown
    '';
  };

  font-coverage = runCommand "font-coverage" { nativeBuildInputs = [ python3 ]; } ''
    python3 ${src}/scripts/font-coverage.py ${fonts} > generated.rs
    diff -u ${src}/src/font_coverage.rs generated.rs
    touch $out
  '';

  devShell = mkShell {
    packages = [ toolchain python git ];
    BMC_WASM_TEST_RUNNER = "${wasm-test-runner}/bin/wasm-test";
  };
}
