# Codex's end-to-end test: `nix run .#e2e-codex`.
{ pkgs, e2e }:

e2e {
  agent = "codex";
  packages = [ pkgs.codex ];
  dir = ./.;
}
