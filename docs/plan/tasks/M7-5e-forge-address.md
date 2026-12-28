# M7-5e-forge-address: two small ends of the address of a forge
Milestone: M7    Agent: implementer    Depends on: M7-5b (on main)

## Goal
Item 136 of `docs/plan/tasks/M7-5-hardening.md`, and the port of a pipeline for a remote with ssh, are closed.

## Requirements
- REQ-FORGE-005: which forge a remote is on. REQ-NFR-006: nothing private goes elsewhere.

## Design
1. **136.** curl takes `https:///host/group/project` for `https://host/group/project`, so such a remote works with Git. See what `address` in `crates/core/src/forge.rs` makes of it, of `http:///…`, and of four slashes, which curl refuses. What Git reaches is read as that host and project; what Git refuses names no host. `ssh:///…` has an empty host for Git and stays without one. A test first.
2. **The port of a pipeline.** A remote with ssh has no web port, so it is matched with the server of a GitLab pipeline by the host alone, and the API is then asked on the usual port. When the pipeline names another port (`CI_SERVER_PORT`), the API of that remote is asked there. The invariant of DECISIONS D100 point 4 stays: a token goes to a host only if it is public, the pipeline's, or named by a setting that holds. A public host (`gitlab.com`) never gets a port from the environment. Look at what else reads the host of the project (the count of hosts for `register.forge`, the sentences, `--hostname` for `glab`), and say what each does now.

## Model
none: reading an address, no protocol.

## Files
May change: `crates/core/src/forge.rs`, `crates/core/tests/forge*.rs`, `crates/cli/src/forge.rs`, `crates/cli/src/forge/ask.rs`, `crates/host/src/forge.rs` if the port has to go there, `tests/e2e/tests/forge*.rs`, `tests/e2e/src/forge.rs`.

## Acceptance
Each point has a test that fails first; the property about where a token goes covers both; `scripts/gate fast`; the end-to-end targets `forge` and `forge_comment`; the sentences for ARCHITECTURE section 5.11 stand in the report.

## Out of scope
`doctor` (item 135 waits for `purge` and `transcript --fetch`).
