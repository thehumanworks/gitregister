# The Kani model checker (REQ-VER-003), from the project's release bundle and the
# Rust toolchain that bundle was built against. Neither is in nixpkgs. Everything
# is pinned by hash in kani-pins.json; nothing is downloaded at run time, and
# `cargo kani setup` is never needed.
#
# The toolchain here is used by Kani only. The product is built and tested with
# the rustc of nixpkgs (flake.nix).
{
  lib,
  stdenv,
  fetchurl,
  writeShellScript,
  autoPatchelfHook,
  zlib,
}:
let
  pins = lib.importJSON ./kani-pins.json;
  system = stdenv.hostPlatform.system;
  pin = pins.systems.${system} or (throw "kani: no pinned release for ${system}");

  toolchain = stdenv.mkDerivation {
    pname = "kani-rust-toolchain";
    version = pins.toolchain;
    srcs = lib.mapAttrsToList (_: c: fetchurl { inherit (c) url sha256; }) pin.components;
    sourceRoot = ".";
    nativeBuildInputs = lib.optionals stdenv.hostPlatform.isLinux [ autoPatchelfHook ];
    buildInputs = lib.optionals stdenv.hostPlatform.isLinux [
      stdenv.cc.cc.lib
      zlib
    ];
    dontConfigure = true;
    dontBuild = true;
    dontStrip = true;
    # Each archive is <name>/<component>/{bin,lib,share,...} with a `components`
    # file that lists the component directories.
    installPhase = ''
      mkdir -p "$out"
      for archive in */; do
        while read -r component; do
          cp -R "$archive$component"/. "$out"/
        done < "$archive/components"
      done
      rm -f "$out/manifest.in"
    '';
  };

  # cargo runs this file as `cargo-kani kani <args>`. The driver decides by its
  # own name whether it is the cargo plugin or the standalone `kani`. It must use
  # its own toolchain and tools whatever the caller's environment says, so the
  # variables that cargo and rustup set for their children are cleared.
  wrapper = writeShellScript "kani-wrapper" ''
    unset CARGO RUSTC RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTDOC RUSTUP_TOOLCHAIN RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
    home="@out@/kani-${pins.version}"
    export PATH="$home/toolchain/bin:$home/bin:@out@/libexec/kani:$PATH"
    exec -a "@name@" "$home/bin/kani-driver" "$@"
  '';
in
stdenv.mkDerivation {
  pname = "kani";
  inherit (pins) version;
  src = fetchurl { inherit (pin.bundle) url hash; };
  nativeBuildInputs = lib.optionals stdenv.hostPlatform.isLinux [ autoPatchelfHook ];
  buildInputs = lib.optionals stdenv.hostPlatform.isLinux [
    stdenv.cc.cc.lib
    zlib
    toolchain
  ];
  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;
  installPhase = ''
    mkdir -p "$out/bin"
    cp -R . "$out/kani-${pins.version}"
    # kani-compiler loads librustc_driver from ../toolchain/lib, and kani-driver
    # runs ../toolchain/bin/cargo.
    ln -s ${toolchain} "$out/kani-${pins.version}/toolchain"
    # goto-cc preprocesses with `gcc`.
    mkdir -p "$out/libexec/kani"
    ln -s ${stdenv.cc}/bin/cc "$out/libexec/kani/gcc"
    for name in cargo-kani kani; do
      substitute ${wrapper} "$out/bin/$name" --replace-fail "@out@" "$out" --replace-fail "@name@" "$name"
      chmod +x "$out/bin/$name"
    done
  '';
  passthru = { inherit toolchain; };
  meta = {
    description = "Bit-precise model checker for Rust";
    homepage = "https://github.com/model-checking/kani";
    platforms = builtins.attrNames pins.systems;
    mainProgram = "cargo-kani";
  };
}
