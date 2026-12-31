# Changelog

## 0.1.0-preview.2

- Install prebuilt GitRegister commands and manuals on Linux and macOS, on x86-64 or arm64. The [installation guide](docs/user/getting-started.md#install-the-binary-preview) covers the GitHub archives, signed Packslip manifest and Nix binary flake.

## 0.1.0 (unreleased)

- Record coding sessions through Git and agent hooks or import existing transcripts. Inspect the evidence for an attribution, including edits, amendments and rebases.
- Browse the register with `git register log`, `show`, `sessions`, `blame` and `why`, or start a read-only viewer on loopback. Export Agent Trace records and inspect contribution statistics.
- Keep records in a private Git store. Choose per remote whether to share links alone or include redacted transcripts. Fetch a missing transcript on demand.
- Withhold a session, scrub sensitive snapshots or purge a session’s content. A purge leaves a deletion record. It cannot remove the agent’s source file or guarantee erasure from independent copies and backups.
- Inspect and repair local storage, verify ledger history and signatures, and check policies for a commit range. Preview or update a single pull request or merge request comment. Example pipelines are in [docs/ci](docs/ci).
- Install both `gitregister` and `git-register` using Cargo or Nix. See the [installation and first session guide](docs/user/getting-started.md) for commands and manual pages.
