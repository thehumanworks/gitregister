# These are the contents of the native archives, serialized with nix-store --dump.
# Nix verifies the entire unpacked tree. No compiler or platform SDK is involved.
let
  release = builtins.fromJSON (builtins.readFile ./release.json);
  tag = "v${release.version}";
  base = "https://github.com/thehumanworks/gitregister/releases/download/${tag}";
  package =
    system: hash:
    builtins.derivation {
      name = "gitregister-${release.version}";
      system = "builtin";
      builder = "builtin:fetchurl";
      url = "${base}/gitregister-${tag}-${system}.nar.xz";
      unpack = true;
      outputHash = hash;
      outputHashMode = "recursive";
      outputHashAlgo = "sha256";
      preferLocalBuild = true;
    }
    // {
      pname = "gitregister";
      inherit (release) version;
      meta = {
        mainProgram = "gitregister";
        description = "GitRegister for ${system}, including both command names and manuals";
        platforms = [ system ];
      };
    };
in
builtins.mapAttrs package release.hashes
