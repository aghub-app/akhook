# An agent's end-to-end test: an image with the agent, akhook, a project
# that registers akhook with the agent, and the agent's script, which runs the
# agent against a scripted model (emulate's AI service) and checks what the
# model got back. `nix run .#e2e-<agent>` builds the image and runs it in
# Docker, so nothing touches the agent's configuration on this machine.
{ pkgs, akhook }:

# `config` is the akhook config the project registers; the guard example's
# unless the agent has one of its own.
{ agent, packages, dir, config ? ../examples/guard/akhook.config.js }:

let
  name = "akhook-e2e-${agent}";
  project = pkgs.runCommand "${name}-project" { } ''
    mkdir -p $out/work/node_modules $out/e2e
    cp ${config} $out/work/akhook.config.js
    cp -r ${../packages/akhook} $out/work/node_modules/akhook
    cp ${./e2e.sh} $out/e2e/lib.sh
    cp -r ${dir}/. $out/e2e/
  '';
  image = pkgs.dockerTools.streamLayeredImage {
    inherit name;
    tag = "latest";
    contents = [
      akhook
      project
      pkgs.dockerTools.fakeNss
      pkgs.dockerTools.usrBinEnv
      pkgs.dockerTools.caCertificates
      pkgs.bashInteractive
      pkgs.coreutils
      pkgs.findutils
      pkgs.gnugrep
      pkgs.gnused
      pkgs.git
      pkgs.curl
      pkgs.jq
      pkgs.nodejs
    ] ++ packages;
    extraCommands = ''
      mkdir -p tmp root
      chmod 1777 tmp
    '';
    config = {
      Cmd = [ "bash" "/e2e/run.sh" ];
      WorkingDir = "/work";
      Env = [ "HOME=/root" "USER=root" "PATH=/bin" ];
    };
  };
in
pkgs.writeShellScriptBin name ''
  set -e
  ${image} | docker load
  exec docker run --rm ${name}:latest "$@"
''
