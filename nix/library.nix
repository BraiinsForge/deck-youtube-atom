{ lib
, stdenv
, makeRustPlatform
, mkShell
, runCommand
, ii
, python3
, nix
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

  widgets = [ "examples/youtube-channel" ];
  crateName = dir: (lib.importTOML (src + "/${dir}/Cargo.toml")).package.name;
  crateVersion = dir: (lib.importJSON (src + "/${dir}/manifest.json")).version;

  # Built alone from bmc-main's lock: its workspace build would also compile
  # every other crate's dependencies and mesa, several gigabytes the widgets never use.
  wasm-assets = rustPlatform.buildRustPackage {
    pname = "bmc-wasm-assets";
    version = bmc-main.shortRev;
    src = bmc-main;
    cargoLock = {
      lockFile = "${bmc-main}/Cargo.lock";
      allowBuiltinFetchGit = true;
    };
    cargoBuildFlags = [ "-p" "bmc-wasm-assets" ];
    doCheck = false;
  };

  # Built alone for the same reason; the renderer it links checks bmc-main's fonts at compile time.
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

  nar = mkCargo "deck-youtube-atom-nars" {
    nativeBuildInputs = [ python nix ];
    buildPhase = ''
      mkdir -p $out
    '' + lib.concatMapStrings
      (dir:
        let name = crateName dir; in ''
          cargo build --locked --offline --release --target wasm32-unknown-unknown -p ${name}
          release=target/wasm32-unknown-unknown/release
          python3 scripts/package.py --crate ${dir} \
            --wasm $release/${lib.replaceStrings [ "-" ] [ "_" ] name}.wasm \
            --artifact-root $release/deps \
            --extractor ${wasm-assets}/bin/bmc-wasm-assets \
            --upstream ${bmc-main} \
            --upstream-revision ${bmc-main.rev} \
            --out $out

          # package.py writes the NAR itself; Nix must read back exactly what it would have dumped.
          artifact=$out/${name}-${crateVersion dir}.nar
          nix-store --restore restored-${name} < $artifact
          nix-store --dump restored-${name} | cmp - $artifact
        '')
      widgets;
    installPhase = "";
  };

  captures = runCommand "deck-youtube-atom-captures" { nativeBuildInputs = [ wasm-capture nix ]; } (''
    mkdir -p $out
  '' + lib.concatMapStrings
    (dir:
      let name = crateName dir; in ''
        nix-store --restore package-${name} < ${nar}/${name}-${crateVersion dir}.nar
        widget=$(echo package-${name}/lib/bmc-widgets/*/${name})
        wasm-capture run "$widget/lib/wasm/${name}.wasm" \
          --asset-root "$widget/lib/assets" \
          --capture-dir ${src}/${dir}/capture \
          --all-targets \
          --output $out/${name}
      '')
    widgets);
in
{
  inherit nar captures wasm-test-runner;

  fmt = mkCargo "deck-youtube-atom-fmt" { buildPhase = "cargo fmt -- --check"; };

  clippy = mkCargo "deck-youtube-atom-clippy" {
    buildPhase = "cargo clippy --locked --offline --workspace --target wasm32-unknown-unknown --lib --tests -- -D warnings";
  };

  tests = mkCargo "deck-youtube-atom-tests" {
    buildPhase = ''
      CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=${wasm-test-runner}/bin/wasm-test \
        cargo test --locked --offline --lib --target wasm32-unknown-unknown
      CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=${wasm-test-runner}/bin/wasm-test \
        bash scripts/fuel.sh --offline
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
