PACKET: M7-6-release
STATUS: partial
REQS: REQ-TOOL-002, REQ-TOOL-003, REQ-INST-005

## Binary preview

The owner requested downloadable GitHub, Packslip and Nix artifacts after
merging [PR #1](https://github.com/thehumanworks/gitregister/pull/1). The
[preview](https://github.com/thehumanworks/gitregister/releases/tag/v0.1.0-preview.2)
is tagged `v0.1.0-preview.2` at `ddeb1f501326f3f899c98a1db2430428d6fb336b`.
It adds packaging to the merge commit `d88c037`. The product sources,
Cargo manifests and lockfile match that merge. The CLI reports `0.1.0`
and the build revision. See [installation](../../user/getting-started.md)
for commands that need no checkout.

[GitHub Actions](https://github.com/thehumanworks/gitregister/actions/runs/52983429203)
built the native archives on Linux and macOS, each on arm64 and x86-64.
The [archive test](../../../scripts/qa/check-archive.sh) unpacks a new
copy outside the checkout, verifies both command names and manual help,
then runs `init --no-agents` and `sessions` in a disposable repository.
The archive contains two executables and 36 manual pages. Linux uses
the Rust musl targets. The macOS builds have no Apple Developer ID
signature or notarization.

A separate Linux x86-64 build with Rust 1.99.1 produced a byte-for-byte
match for each of the two executables in the GitHub archive. Both the
local and downloaded archives passed the same installation test.

The first preview tag built all four archives. Its signing step rejected
a manual resource with no command name. It did not produce a release.
Qualifying that resource with `git-register` passed local validation.
The second tag rebuilt and tested the archives. A separate job used
GitHub's workflow identity to sign the Packslip bundle. The workflow
has no release write permission.

### Reproduce the Nix archives

Download the four archives and `packslip.sigstore.json` from the same
workflow run into one directory. With the matching Git tag, Packslip,
Nix, jq, tar and xz installed, run the following from this repository.

```sh
bash scripts/ci/nix-archives.sh v0.1.0-preview.2 "$dist"
```

The script checks the signing workflow and tag, project, version and
all four digests before unpacking anything. It serializes each installed
tree as a compressed Nix archive, updates `nix/binary/release.json`
and builds a small flake archive. The flake has no external inputs.
Nix checks the unpacked tree hash on every platform. The same package
is available as `#gitregister-bin` on main. The default source package,
its tests and the gate remain unchanged.

### Stage the preview

Start with an empty GitHub draft marked as a prerelease, targeting the
full build revision. Commit the generated `nix/binary/release.json`
with the flake and push that commit to `release/<tag>`.
The [staging workflow](../../../.github/workflows/stage-preview.yml)
locates the successful tag build, verifies the signed files again and
reproduces the Nix hashes before preparing `SHA256SUMS`. A separate
job checks the draft, tag and commit before uploading the files.
Publishing the draft is a separate step.

Ubuntu's Nix lacked the newer `nix nar pack` command. Switching to
`nix-store --dump` produced byte-identical NARs on all four inputs.
`nix flake check --all-systems --no-build` evaluated both flakes.
Both selected the same output path for each system.

### Published files and installation checks

The cloud CLI could edit the draft but the asset upload returned HTTP 401.
The [staging run](https://github.com/thehumanworks/gitregister/actions/runs/52985454680)
at `f0df1a7` attached all 11 files. The four native archives, Packslip
bundle, four Nix archives, binary flake and checksum list each matched
the corresponding local SHA-256 digest. After publication, downloading
all 11 files and running `sha256sum --check SHA256SUMS` passed all ten
checks. `packslip verify` confirmed the GitHub Actions issuer,
tagged workflow and all four native files again.

The following checks used the public files on Linux x86-64, outside
the source tree. The [installation guide](../../user/getting-started.md#install-the-binary-preview)
has the commands.

- The downloaded native archive passed `scripts/qa/check-archive.sh`.
- Packslip 1.13.0 installed the explicit preview in a fresh user home.
  Both names reported the tagged revision. A disposable Git repository
  passed `git register init --no-agents --json` and `gitregister sessions --json`
  and stayed clean. Packslip warned that it could not detect the Git
  version and that it exports commands only. Git reported 2.56.1. All
  36 manual pages were present. Git help and subcommand help worked
  after setting `MANPATH`.
- A clean Nix 2.34.1 container fetched the flake from the release URL.
  `nix build --no-link` verified the four prebuilt outputs. `nix run`
  and `nix profile add` installed or ran the Linux x86-64 package.
  The profile had both executables and manual pages. A separate
  `nix run` of the repository's `#gitregister-bin` at `f0df1a7`
  printed the same version and build revision.
- Actionlint, ShellCheck, `nixfmt --check`, `cargo fmt --all -- --check`,
  `scripts/qa/req-trace.sh` and `scripts/qa/own-repo.sh` passed.

The [acceptance checklist](../COMPLETION.md) still applies. The owner
has not selected a licence or approved a stable release.

## Original source installation work

- `crates/cli/Cargo.toml` keeps the standalone program as the default run target.
- `crates/cli/src/bin/git-register.rs` builds a second executable from the same entry point for Cargo installs.
- `crates/cli/src/version.rs` takes the package version from Cargo and an optional build revision from `GITREGISTER_REV`. No build script runs Git.
- `crates/cli/src/lib.rs` uses that label for text. The version in JSON, exports and capture metadata stays the package version.
- `crates/cli/src/doctor/facts.rs` compares both programs by the same label.
- `crates/cli/tests/cli/table.rs` checks both names with a revision when supplied.
- `tests/e2e/tests/version.rs` checks the exact label outside a repository.
- `tests/e2e/tests/export.rs` checks the JSON version and exported version independently of the label.
- `docs/user/getting-started.md` describes installation from the local checkout.

## Evidence

- gate: integrated install checks reserved for the lead.
- tests added: `only_a_known_revision_is_shown` passed with the pinned compiler in isolation for known, absent and empty revisions.
- mutation check: changing the nonempty condition to accept only empty revisions failed that test in a scratch copy. The unmodified test passed again.

## Scope of the original packet

The original packet covered source installation. It left packaging and
publication to the lead. The preview above records the later binary work.

## Needs a decision

The owner still chooses a licence and decides whether to tag a stable
release after the remaining checks pass.

## Out-of-scope observations

None.
