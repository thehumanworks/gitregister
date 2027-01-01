# Nix Guidance

## Public binary cache

To use the public `bloodline` cache for the default package, add these lines to `nix.conf`:

```ini
extra-substituters = https://bloodline.cachix.org
extra-trusted-public-keys = bloodline.cachix.org-1:QolpmqqtHdxb/BfTy74uV2wrN7uZZy5qNTbF00U11JU=
```

Run `nix build` from a clean checkout of a cached commit. The package includes the Git revision, so a different commit or a dirty checkout can trigger a local build. No token is needed to download binaries.

The [Nix binary cache workflow](.github/workflows/nix-cache.yml) builds `x86_64-linux`, `aarch64-linux` and `aarch64-darwin` on every push to `main`, including merges. To publish a trusted revision manually, select **Actions → Nix binary cache → Run workflow**.

Only the push step uses the `CACHIX_AUTH_TOKEN` repository secret. Each job then downloads and verifies the signed package from the public cache. For local maintenance, the token is also available through dotenvx in `.env`.

## Todo
- Update README.md to reference the public cache.
