# OpenCode's end-to-end test: `nix run .#e2e-opencode`.
{ pkgs, e2e }:

e2e {
  agent = "opencode";
  packages = [ pkgs.opencode ];
  dir = ./.;
  config = ../../../examples/opencode-guard/akhook.config.js;
}
