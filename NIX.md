# Nix Guidance

## Build with Bazel

From the repository root, with Nix flakes enabled:

```sh
nix develop -c bazel build //:gitregister
nix develop -c bazel test //...
./bazel-bin/gitregister/bin/gitregister --version
```

`//:gitregister` builds the native default flake package. Bazel asks Nix for
the derivation of the actual Git checkout, so the lock file, sources, build
settings and embedded revision all participate in the build key. Nix runs
the Rust build and package tests in its own build environment. The Bazel
output is a link to that exact store path, not a second build of the binary.

`//:installed_test` depends on that output and checks both command names,
their version and the installed manuals. It needs no cache credentials.
`nix build` and the offline Cargo build remain available without Bazel.
The flake pins Bazel 9. When updating Bazel, regenerate its module lock
with `bazel build --lockfile_mode=update --nobuild //...` in the dev shell.

## Public binary cache

To use the public `bloodline` cache for the default package, add these lines to `nix.conf`:

```ini
extra-substituters = https://bloodline.cachix.org
extra-trusted-public-keys = bloodline.cachix.org-1:QolpmqqtHdxb/BfTy74uV2wrN7uZZy5qNTbF00U11JU=
```

Run `nix build` from a clean checkout of a cached commit. The package includes the Git revision, so a different commit or a dirty checkout can trigger a local build. No token is needed to download binaries.

The [Nix binary cache workflow](.github/workflows/nix-cache.yml) builds `x86_64-linux`, `aarch64-linux` and `aarch64-darwin` on every push to `main`, including merges. To publish a trusted revision manually, select **Actions → Nix binary cache → Run workflow**.

Each runner runs `bazel test //:installed_test` and checks the resulting store path against its platform's flake output. Only the push step uses the `CACHIX_AUTH_TOKEN` repository secret. Each job then downloads and verifies the signed package from the public cache. For local maintenance, the token is also available through dotenvx in `.env`.

## Todo
- Update README.md to reference the public cache.
