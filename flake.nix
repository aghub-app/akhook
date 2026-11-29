{
  description = "akhook";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      each = f: nixpkgs.lib.genAttrs systems (system: f (import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
        config.allowUnfreePredicate = pkg: nixpkgs.lib.getName pkg == "claude-code";
      }));
      rust = pkgs: pkgs.rust-bin.stable.latest.default.override {
        extensions = [ "rust-src" "clippy" "rustfmt" ];
        targets = [ "wasm32-unknown-unknown" ];
      };
      akhook = pkgs: pkgs.callPackage ./nix/akhook.nix { rust = rust pkgs; };
      # Each agent's end-to-end test, defined in its adapter's crate; the
      # images are Linux ones.
      e2e = pkgs:
        let image = import ./nix/e2e.nix { inherit pkgs; akhook = akhook pkgs; };
        in pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          e2e-claude-code = import ./crates/akhook-claude-code/e2e { inherit pkgs; e2e = image; };
          e2e-codex = import ./crates/akhook-codex/e2e { inherit pkgs; e2e = image; };
          e2e-opencode = import ./crates/akhook-opencode/e2e { inherit pkgs; e2e = image; };
        };
    in {
      packages = each (pkgs: { default = akhook pkgs; } // e2e pkgs);
      devShells = each (pkgs: {
        default = pkgs.mkShell { packages = [ (rust pkgs) pkgs.nodejs ]; };
      });
    };
}
