# M7-3-user-docs: the user documentation
Milestone: M7    Agent: implementer (writes no product code in this packet)    Depends on: every command packet of M4, M5 and M6

## Goal
`docs/user/` is what a user reads after the README: how to start, what is recorded and what leaves the machine, how to share, how to delete and what deletion cannot do, how to read history, each agent, and what was tested where. Every command line in it is run by a test, so the documentation cannot show something the binary does not do.

## Requirements
- REQ-SYNC-009: the documentation has a table of what was tested (transports, hosts).
- REQ-PRIV-002, REQ-PRIV-003: the limits of deletion are said where the user decides to share: what a purge and a scrub remove, where copies can remain (another clone, a forge's caches, a backup), and that a secret that was published is to be rotated.
- REQ-CAPTURE-004: sessions of agents without an adapter (Cursor and Grok Build, OpenCode) are recorded through the generic format; the documentation says how.
- REQ-INST-005: errors say what to do next (the documentation's troubleshooting page lists each `doctor` line with its fix).

## Design
Fixed pages, plain Markdown, one topic each, written with the `human-readable-writing` rules of this repository's skills where they exist (short sentences, the command first, then what it prints):
- `getting-started.md`: install, `init`, the first recorded commit, `show`, `sessions`, `transcript`.
- `what-is-recorded.md`: the store inside `.git`, redaction and the detectors (by kind, not by grammar), what a trailer is, `pause`, `resume`, `private`, `status`.
- `sharing.md`: `share` and its three levels, what each level sends, `fetch`, `sync`, the dry run, signing, the automatic sync after a push, a history that was replaced (`--accept`, `--restore`).
- `deleting.md`: `unlink`, `purge`, `scrub`, what stays where, what to do after a leak (rotate first).
- `reading-history.md`: `log`, `blame`, `why`, `resolve`, `check`, `stats`, `export`, the forge commands, the viewer.
- `agents.md`: Claude Code, Codex (its hooks run only after the user reviews them in `/hooks`; a commit finds its session without them), Antigravity, and the generic format with a worked example each for Cursor or Grok Build and OpenCode (how to export a session there is said only as far as `docs/research/more-agents.md` has a source for it; otherwise the page gives the generic format and one example file).
- `compatibility.md`: the table of Git versions, transports and hosts, each cell `tested` (with the test that shows it), `tested by hand` or `not tested`. Nothing is called tested that no test or recorded trial shows. Live GitHub and GitLab rows stay `not tested` until the owner provides test repositories.
- `troubleshooting.md`: every line `doctor` can print with its fix; a credential helper that opens its own window cannot be stopped by gitregister (D57); file systems without locks; Codex's sandbox and `.git`.
- `reference.md`: exit statuses, configuration keys, environment variables, files under `.git/register` by name and purpose.

A test (`tests/e2e/tests/docs.rs`) reads every fenced block marked `console` in `docs/user/`, runs the lines that start with `$ ` in a temporary repository with the built binary, and compares what the block shows with what is printed, with a small fixed set of placeholders (`<id>`, `<time>`, `<path>`). A block marked `console,norun` is not run and the test counts them: at most ten in all.

## Files
May create or change: `docs/user/**`, `tests/e2e/tests/docs.rs`, `tests/e2e/src/docs.rs`
Must not change: `README.md` (the readme-keeper links to these pages by itself), `docs/spec/**`, any product crate. A place where the product's words are wrong or unclear goes into the report as a list for the message pass, not into a workaround in the documentation.

## Acceptance
1. Each page exists and every command of the command table is shown at least once in a block that the test runs.
2. `cargo test -p e2e --test docs` passes with both Gits.
3. Every claim of `compatibility.md` names its test or trial; `scripts/qa/req-trace.sh` passes.
4. The pages say nothing that PRODUCT.md lists as a non-goal, and promise no deletion that ARCHITECTURE 5.6 does not make.

Added on 2026-12-27 (DECISIONS D77): the page on deletion names the four things that stay open after a purge, as ARCHITECTURE §5.6 lists them (a `sync` killed between its push and its note; a clone that has not learned of the purge and pushes after everybody's last look; a push that a server applies after its sender asked; a lost ledger put back by a clone that has not learned of the purge), each with what puts it right.

Added on 2026-12-27 (DECISIONS D78): the page on sharing says that `private`, `allow`, the level and pending work speak for the clone in which they are set (a colleague's clone that has the records sends them on to the remotes that it shares with; a second clone of one's own can send a transcript that tells of commits the first has not pushed); that a withdrawal goes to a remote that has the link, also of a private session; that a session of mixed scope bars `--restore` in every clone whose user has not allowed it, so that often only its owner can restore; and what `private` and `share none` do not stop (a push that is under way; what a remote already has).

## Out of scope
A website, screenshots, the man pages (M7-2), changing messages of the product.
