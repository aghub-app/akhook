# The `akhook` command.
{ lib, makeRustPlatform, rust, pkg-config, sqlite, removeReferencesTo }:

(makeRustPlatform { cargo = rust; rustc = rust; }).buildRustPackage {
  pname = "akhook";
  version = "0.1.0";
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.difference
      (lib.fileset.unions [ ../Cargo.toml ../Cargo.lock ../crates ])
      (lib.fileset.fileFilter (file: file.hasExt "nix" || file.hasExt "sh" || file.hasExt "yaml") ../crates);
  };
  cargoLock = {
    lockFile = ../Cargo.lock;
    allowBuiltinFetchGit = true;
  };
  # nixpkgs links libsqlite3-sys to its own SQLite, not the bundled one.
  nativeBuildInputs = [ pkg-config removeReferencesTo ];
  buildInputs = [ sqlite ];
  cargoBuildFlags = [ "-p" "akhook-cli" ];
  # The workspace's tests run under `cargo test`; this builds the command.
  doCheck = false;
  # Panic messages name the standard library's sources; the command needs
  # none of the toolchain to run.
  postFixup = "remove-references-to -t ${rust} $out/bin/akhook";
}
