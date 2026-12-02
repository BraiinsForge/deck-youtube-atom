{
  description = "deck-youtube-atom, a Braiins Deck widget library";

  # The manifest schema, the launcher template, the extractor, the test runner and the capture tool
  # come from this pin, which must match Cargo.lock's SDK revision.
  inputs.bmc-main.url = "git+https://github.com/BraiinsForge/bmc-main?ref=bmcpkgs/stable-26.11&shallow=1";

  outputs = { self, bmc-main }:
    let
      lib = bmc-main.inputs.nixpkgs.lib;
      forAllSystems = lib.genAttrs [ "x86_64-linux" "aarch64-linux" ];
      perSystem = system:
        let
          # bmc-main's own package set, so the Rust toolchain is the one the SDK is built with.
          pkgs = bmc-main.legacyPackages.${system}.pkgs;
        in
        pkgs.callPackage ./nix/library.nix {
          src = self;
          inherit bmc-main;
          wasm-capture = bmc-main.packages.${system}.wasm-capture;
          inherit (bmc-main.legacyPackages.${system}) fonts;
        };
    in
    {
      packages = forAllSystems (system: {
        inherit (perSystem system) nar captures wasm-test-runner;
        # bmc-main's fonts are a bare store path, and a flake's packages must be derivations.
        fonts = bmc-main.legacyPackages.${system}.pkgs.runCommand "bmc-fonts" { } ''
          ln -s ${bmc-main.legacyPackages.${system}.fonts} $out
        '';
      });

      checks = forAllSystems (system: {
        inherit (perSystem system) nar captures clippy fmt tests font-coverage;
      });

      devShells = forAllSystems (system: {
        default = (perSystem system).devShell;
      });
    };
}
