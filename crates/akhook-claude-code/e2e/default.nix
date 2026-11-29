# Claude Code's end-to-end test: `nix run .#e2e-claude-code`.
{ pkgs, e2e }:

e2e {
  agent = "claude-code";
  packages = [ pkgs.claude-code ];
  dir = ./.;
}
