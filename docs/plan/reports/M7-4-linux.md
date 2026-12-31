# M7-4. Linux validation

Requirements REQ-NFR-003, REQ-TOOL-001, REQ-TOOL-002 and REQ-TOOL-003. See
[compatibility](../../user/compatibility.md) for what a user can rely on.

## Machine and tools

Linux 6.18.64 x86-64, overlayfs, four CPU equivalents. The cloud machine
provides Docker. A local container provided Nix 2.34.1 and the tools of
the locked flake, including Rust 1.99.1, Git 2.56.1 and Git 2.34.8.
Cargo ran offline. The working directory was mounted at the same absolute
path in the container and the build used its own home. No trials here
exercised ext4 directly, a power loss, a live forge, macOS or arm64.

## Lock after spawn

Run from the repository with the dev shell active. Pick a temporary
directory on the filesystem in question.

```sh
trial=$(mktemp -d)
rustc --edition 2024 docs/plan/kit/trials/lock-after.rs -o "$trial/lock-after"
"$trial/lock-after" "$trial" "$(type -P true)"
```

The caller holds an exclusive lock while starting a child. As soon as
`spawn` returns, it drops the held file and asks a separate open file
for the lock without first waiting for the child. A busy result starts
a bounded retry. Every child is reaped.

| Program | Launches | Busy on first attempt | Longest observed wait after a busy result |
| --- | ---: | ---: | ---: |
| Absolute path of GNU coreutils 9.12 `true` | 12,000 | 0 | 0 ns |
| `true` found on PATH | 12,000 | 0 | 0 ns |

This run detected no delay. It does not establish that every future
attempt will succeed. Keep the bounded lock retry in D41.

## Both Gits in the sandbox

M7-5 item 18 was marked done in the earlier sorting report. On the
GitHub baseline `c90b674` the development shell set the old-Git
variables, but the package checks and the sandboxed gate did not.
Several tests silently skipped the second run. The three derivations now
take the same two variables from `testGit` in `flake.nix`. Missing
configuration fails each two-version helper. Git 2.34.8 stays off PATH
so a first run cannot accidentally pick the second binary. Check this
in the dev shell with

```sh
git --version
"$GITREGISTER_OLD_GIT" --version
"$GITREGISTER_TEST_OLD_GIT" --version
```

The three answers were 2.56.1, 2.34.8 and 2.34.8. A dry run of
`nix build --dry-run --no-link --no-update-lock-file .#default .#checks.x86_64-linux.gate`
on the clean tree at `e2f5cf2` resolved both derivations. The first
attempt on a changing checkout ended during source collection. Use
an unchanging checkout for the Nix checks.

For actual test, package and gate outcomes see the
[completion checklist](../COMPLETION.md). The earlier
[sandbox run](M7-4b-sandbox-tests.md) predates this integration.

## Platform checks on the integration branch

`nix flake check --no-update-lock-file --no-build --all-systems` passed at
`deba3fe`, `c1e2d16`, `9efe962` and `6ee3c98`. It evaluated the
package, gate and dev shell for x86-64 Linux,
arm64 Linux and arm64 macOS. The command evaluates only systems the flake
declares. An explicit evaluation of the locked Nixpkgs compiler for
`x86_64-darwin` failed because Nixpkgs 26.11 dropped that target. The
flake has no Intel Mac output. REQ-NFR-003 still needs native verification
of the standalone Cargo build on that platform.

On this cloud kernel Nix could not create the namespaces needed by
`--option sandbox true --option sandbox-fallback false`. The failure
preceded compilation and was reproducible outside the command sandbox.
An ordinary Nix run with fallback enabled cannot certify the strict
sandbox condition of REQ-TOOL-002.

After the Linux host restarted, `3d04787` passed flake evaluation
for all three declared systems again. The following offline build
failed before compilation with the same missing namespace support,
including on a repeat outside the command sandbox.

```sh
nix flake check --offline --no-update-lock-file --option sandbox true \
  --option sandbox-fallback false --max-jobs 1 --cores 2 -L
```

At draft `3ca8ec0`, `nix flake check --no-build --all-systems --offline --no-update-lock-file`
evaluated the same three platforms in 37.76 seconds. The pinned
toolchain ran with the disposable checkout explicitly named in a
temporary Git configuration. All six gate and package derivations
evaluated and Nix returned status 0. The same command passed again on
draft `8984099` in 46.44 seconds. These checks only evaluate the build
instructions for the three platforms.
