# M3-14-commit-during-uninstall: a commit that overlaps `uninstall` does not fail
Milestone: M3    Agent: implementer    Depends on: M3-11-register-stays-deleted

## Goal
A `git commit` that runs while `gitregister uninstall` removes the hooks ends as it would without gitregister. Today it can fail: the audit of M3-11 saw Git say "prepare-commit-msg died of signal 9" or "No such file", status 1, in 26 of 60 commits with a plain `uninstall` (Git 2.56.1) and 7 of 60 with `--delete-data` (Git 2.34.8); the code before M3-11 does it too (18 of 60), and without a running `uninstall` it was 0 of 100.

## Requirements
- REQ-CAPTURE-008: a hook never fails or blocks a commit.
- REQ-INST-004: `uninstall` removes what `init` installed.

## Design
First find the cause and write it into the report, with both Gits: why does the system send signal 9 (is a hook file changed in place while a shell reads it, is the file a link or a copy of something that is replaced, is it macOS only), and which step gives "No such file" (Git has looked for the hook and the file goes before it is run). ARCHITECTURE §5.9 says what `uninstall` does to a hook file: it removes the marker lines and what is between them, and deletes a file of which then only the first line is left.

Fixed: a hook file is never changed in place; a new content takes the name in one step (write beside it, rename), so that whoever runs the file gets the old content or the new one, both whole. What is the implementer's choice, to be argued in the report: how the deletion of a file that is ours alone is done so that a Git which has already found the hook does not fail (Git's own behaviour when a hook goes between its look and its run decides what is possible; if a window remains that only Git could close, measure it and say so). If the cure needs a rule that §5.9 does not have (a file left behind, a wait), stop and ask with the measurements.

## Files
May create or change: `crates/core/src/install/**`, `crates/cli/src/install/**`, `crates/cli/src/uninstall.rs` or where the hook files are written and removed, their tests, `tests/e2e/tests/` (one new file); for acceptance 5 also `crates/cli/src/init.rs` and its tests.
Must not change: the hook's own program, the formats, other commands.

## Acceptance
1. The cause is in the report, for both Gits, with the trial that shows it.
2. A test that fails on today's code: commits in a loop while `uninstall` runs (plain and `--delete-data`), both Gits; no commit fails that would not fail without gitregister. If a window remains, the test states its measured bound and the report says why it cannot be closed.
3. `init` over existing hooks and `uninstall` still leave a foreign hook's own lines byte for byte (the existing tests).
4. Gate, e2e after `cargo build --workspace`, mutants of the changed lines.

5. From round 2 of M3-11 (ARCHITECTURE §5.9, known limits): `init` over what a drain's Git left of a deleted register (`register/store.git` with files of Git and neither `HEAD` nor `config`) fails today with "directory not empty (os error 66)" and advice about permissions. It says instead that what is left of a deleted register is in the way and names `gitregister uninstall --delete-data`, status 2, and creates and deletes nothing. A test with such leftovers (made by hand in the test, both shapes: only empty directories, and a file under `objects/pack`), and one that the named command followed by `init` works.

6. From the second audit of M3-11: when `sync` is on dev by then (packet M4-2c), it ends like `fetch` when its register goes while it works (the one sentence, status 2, no setting left; ARCHITECTURE §5.9), with a test; if it is not on dev yet, the report says so.

## Out of scope
The agent hook files (`~/.claude/settings.json` and the like), which no commit runs.
