{
  description = "gitregister: agent sessions linked to Git commits, stored in Git";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs =
    { self, ... }@inputs:
    let
      inherit (inputs.nixpkgs) lib;

      supportedSystems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];

      forEachSupportedSystem =
        f:
        lib.genAttrs supportedSystems (
          system:
          f {
            inherit system;
            pkgs = import inputs.nixpkgs { inherit system; };
          }
        );

      # On Darwin man is supplied by the operating system. The shell and
      # tests need a parser for the generated pages on every platform.
      manualsFor =
        pkgs: [ pkgs.mandoc ] ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.man-db ];

      # Everything the scripts, the gate and the agents call. Add a tool here,
      # never to a host profile (REQ-TOOL-001).
      toolsFor =
        pkgs:
        [
          pkgs.rustc
          pkgs.cargo
          pkgs.clippy
          pkgs.rustfmt
          pkgs.rust-analyzer
          pkgs.cargo-mutants
          pkgs.tlaplus # DECISIONS D66: TLC checks the models of the protocols in verification/models (scripts/qa/tla.sh)
          pkgs.git
          pkgs.glab
          pkgs.jq
          pkgs.shellcheck
          (pkgs.python3.withPackages (py: [ py.pyyaml ])) # vectors, HTML and CI template tests
          pkgs.actionlint
          pkgs.cmark-gfm # tests of render: the Markdown reader of the forges, as a reference
          pkgs.zstd # DECISIONS D36: `scan` and `import` unpack a compressed transcript with it; the tests make such files
          pkgs.hostname # tests of repair: the machine's name as Git writes it into gc.pid
          pkgs.openssh # tests of signing: `ssh-keygen` makes a key and Git signs and verifies with it (DECISIONS D47)
          pkgs.bashInteractive
          # The shells whose hook scripts `init` adds lines to (ARCHITECTURE 5.9): the tests run the text in each.
          pkgs.dash
          pkgs.zsh
          pkgs.ksh
          pkgs.coreutils
          pkgs.findutils
          pkgs.diffutils
          pkgs.gnugrep
          pkgs.gnused
          pkgs.gawk
        ]
        ++ manualsFor pkgs
        # The tests look at processes with `ps` (who is left, who waits for whom). macOS has
        # its own in /bin; a NixOS machine has it only as a part of the system.
        ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.procps ];

      # The model checker and its own Rust toolchain (nix/kani.nix). Dev shell only:
      # the product never builds with it, and the sandboxed fast gate does not need it.
      kaniFor = pkgs: pkgs.callPackage ./nix/kani.nix { };

      # The oldest supported Git stays off PATH. Both sets of tests require
      # its absolute name in the dev shell, package and sandboxed gate.
      gitOldFor = pkgs: pkgs.callPackage ./nix/git-old.nix { };
      testGit = pkgs: {
        GITREGISTER_OLD_GIT = "${gitOldFor pkgs}/bin/git";
        GITREGISTER_TEST_OLD_GIT = "${gitOldFor pkgs}/bin/git";
      };

      # Only what cargo needs, so a change to docs or scripts does not rebuild the product.
      rustSources = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./Cargo.toml
          ./Cargo.lock
          ./crates
          ./tests
          # Reference vectors: tests read them (docs/spec/FORMATS.md).
          ./docs/spec/vectors
          # Tests run the examples in both pipelines and the user guides.
          ./docs/ci
          ./docs/user
        ];
      };

      # What the gate reads besides the sources.
      gateSources = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./Cargo.toml
          ./Cargo.lock
          ./crates
          ./tests
          ./scripts
          ./verification
          ./docs/spec
          ./docs/ci
          ./docs/user
          ./docs/plan/required.txt
        ];
      };

      # Nix builders on macOS cannot execute the setuid /bin/ps. Use the
      # unprivileged Darwin tool for the hook and its real-process tests.
      darwinPs =
        pkgs:
        lib.optionalString pkgs.stdenv.hostPlatform.isDarwin ''
          substituteInPlace crates/host/src/pushing.rs \
            --replace-fail '"/bin/ps"' '"${pkgs.darwin.ps}/bin/ps"'
        '';

      # A consumer's overlay can supply its own Rust and Git. Keep one recipe
      # for that package, the default package and the executable application.
      packageFor =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "gitregister";
          version = (lib.importTOML ./Cargo.toml).workspace.package.version;
          src = rustSources;
          postPatch = darwinPs pkgs;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [
            "--package"
            "gitregister"
          ];
          # Cargo creates a package cache even for an offline build. A
          # single-user builder can otherwise create /homeless-shelter
          # and leave Nix unable to start a second build after a failure.
          preUnpack = ''
            export HOME="$TMPDIR/home" CARGO_HOME="$TMPDIR/cargo"
            mkdir -p "$HOME" "$CARGO_HOME"
          '';
          # Plain source archives have no revision. No build script invokes Git.
          GITREGISTER_REV = self.rev or (self.dirtyRev or "");
          inherit (testGit pkgs) GITREGISTER_OLD_GIT GITREGISTER_TEST_OLD_GIT;
          nativeCheckInputs = [
            pkgs.git
            pkgs.jq
            pkgs.cmark-gfm
            pkgs.python3
            pkgs.zstd
            pkgs.hostname
            pkgs.openssh
          ]
          ++ manualsFor pkgs
          ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.procps ];
          postInstall = ''
            "$out/bin/gitregister-man" "$out/share/man/man1"
            rm "$out/bin/gitregister-man"
          '';
          doInstallCheck = true;
          installCheckPhase = ''
            runHook preInstallCheck
            expected="gitregister $version"
            if [ -n "$GITREGISTER_REV" ]; then
              expected="$expected ($GITREGISTER_REV)"
            fi
            bash ${./scripts/qa/check-install.sh} "$out" "$expected"
            runHook postInstallCheck
          '';
          meta = {
            mainProgram = "gitregister";
            description = "Record local coding-agent sessions and follow their Git commits";
            platforms = supportedSystems;
          };
        };
    in
    {
      packages =
        let
          binaries = import ./nix/binary/packages.nix;
        in
        forEachSupportedSystem (
          { pkgs, system }:
          {
            kani = kaniFor pkgs;
            git-old = gitOldFor pkgs;
            default = packageFor pkgs;
            gitregister-bin = binaries.${system};
          }
        )
        // {
          # This host can fetch a native binary even though Nixpkgs dropped its SDK.
          x86_64-darwin.gitregister-bin = binaries.x86_64-darwin;
        };

      apps = forEachSupportedSystem (
        { system, ... }:
        let
          package = self.packages.${system}.default;
        in
        {
          default = {
            type = "app";
            program = "${package}/bin/gitregister";
            inherit (package) meta;
          };
        }
      );

      overlays.default = final: _prev: { gitregister = packageFor final; };

      devShells = forEachSupportedSystem (
        { pkgs, system }:
        {
          default = pkgs.mkShell {
            inherit (testGit pkgs) GITREGISTER_OLD_GIT GITREGISTER_TEST_OLD_GIT;
            packages = toolsFor pkgs ++ [
              (kaniFor pkgs)
              pkgs.bazel_9
              pkgs.dotenvx
              self.formatter.${system}
            ];
            # scripts/lib/devshell.sh looks for this to know it is inside the shell.
            GITREGISTER_DEVSHELL = "1";
            # cargo looks for `cargo-clippy`, `cargo-fmt` and other subcommands in
            # $CARGO_HOME/bin before PATH, so with the user's own ~/.cargo the gate ran
            # the host's clippy and rustfmt, not the pinned ones (REQ-TOOL-001). A cargo
            # home of our own has no bin directory; the product has no dependencies, so
            # nothing is ever downloaded into it.
            shellHook = ''
              export CARGO_HOME="''${XDG_CACHE_HOME:-$HOME/.cache}/gitregister/cargo-home"
              mkdir -p "$CARGO_HOME"
            '';
          };
        }
      );

      checks = forEachSupportedSystem (
        { pkgs, system }:
        {
          package = self.packages.${system}.default;

          # The fast quality gate, in the sandbox: no network, no host tools.
          gate = pkgs.stdenv.mkDerivation {
            name = "gitregister-gate";
            src = gateSources;
            postPatch = darwinPs pkgs;
            inherit (testGit pkgs) GITREGISTER_OLD_GIT GITREGISTER_TEST_OLD_GIT;
            nativeBuildInputs = toolsFor pkgs;
            GITREGISTER_DEVSHELL = "1";
            buildPhase = ''
              export HOME="$TMPDIR/home" CARGO_HOME="$TMPDIR/cargo"
              mkdir -p "$HOME" "$CARGO_HOME"
              patchShebangs scripts
              scripts/gate fast
            '';
            installPhase = ''
              touch "$out"
            '';
          };
        }
      );

      formatter = forEachSupportedSystem ({ pkgs, ... }: pkgs.nixfmt);
    };
}
