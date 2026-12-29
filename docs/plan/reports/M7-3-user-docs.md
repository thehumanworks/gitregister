PACKET: M7-3-user-docs
STATUS: partial
REQS: REQ-SYNC-009, REQ-PRIV-002, REQ-PRIV-003, REQ-CAPTURE-004, REQ-INST-005

## What changed

- `docs/user/getting-started.md` takes a checkout through installation and a synthetic first session.
- `docs/user/what-is-recorded.md` explains capture, redaction, pause and local privacy.
- `docs/user/reading-history.md` covers attribution, checks, the viewer and forge commands.
- `docs/user/sharing.md` describes levels, consent, signing, pending work, automatic sync and recovery.
- `docs/user/deleting.md` covers withdrawal, purge, scrub, leaks and the four ways a deletion can need another pass.
- `docs/user/agents.md` explains the three integrations and supplies generic Cursor and OpenCode transcripts.
- `docs/user/compatibility.md` names the transport trials and distinguishes local stand-ins from untested live services.
- `docs/user/troubleshooting.md` lists each doctor check with its remedy.
- `docs/user/reference.md` describes settings, environment variables, statuses and local files.
- `tests/e2e/tests/docs.rs` runs the console blocks with a temporary home, two repositories, the actual Git subcommand and shell-free filters. It checks the exact output and compares command coverage with the executable's full help.

## Evidence

- gate: integrated run reserved for the lead.
- tests added: `user_guide_runs_every_command_under_git`. The test passed an isolated pinned rustc metadata check. Static checks found 42 invocations of 35 commands, including scrub, across 21 tested console blocks, no skipped blocks and no broken relative links.
- mutation check: pending the integrated binary.

## Not done / known gaps

The end-to-end guide requires the integrated scrub command and the binary of all the other packets. The lead will run it against both Git versions. Live GitHub and GitLab remain untested.

## Needs a decision

None.

## Out-of-scope observations

None.
