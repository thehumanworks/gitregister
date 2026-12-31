{
  description = "Prebuilt GitRegister commands and manuals";
  outputs = { ... }: {
    packages = builtins.mapAttrs (_: package: { default = package; }) (import ./packages.nix);
  };
}
