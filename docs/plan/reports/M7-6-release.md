PACKET: M7-6-release
STATUS: partial
REQS: REQ-TOOL-002, REQ-TOOL-003, REQ-INST-005

## What changed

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

## Not done / known gaps

Cargo install, Nix package, changelog, revision of the flake build and integrated gates belong to the lead. No tag, publication or deployment was attempted.

## Needs a decision

The owner chooses a licence, release tag and binary destinations. Until then there is no licence grant or release. Once the owner approves version 0.1.0 and the tested commit, the owner can tag that commit with `git tag -a v0.1.0 -m 'gitregister 0.1.0' <approved-commit>` and publish only the tag with `git push origin refs/tags/v0.1.0`. Binary publication depends on the destinations selected.

## Out-of-scope observations

None.
