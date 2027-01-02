# The tests that kept the Nix cache empty, 2 January 2027

REQ-SYNC-002, REQ-SYNC-006, REQ-SYNC-007, REQ-INST-006, REQ-PRIV-002, REQ-PRIV-003, REQ-QUERY-009.

17 tests of `crates/cli/tests/cli` failed on Linux in CI, and the same 17 on macOS. Commit `6a5249a` fixes them.
16 more failed on macOS alone.

## Faults of the product

- `sync --dry-run` named a ledger commit that it had not written.
- `sync` left out of its report what a deletion at the remote had merged in the same run.
- A scrub that waits at a remote, of a session that the register does not name, was answered with the advice to purge. That deletes more.
- `repair` stopped at a copy of a remote's ledger that `git ls-tree` refuses.
- `repair --nothing-running` did not count the `gc.pid.lock` that it removed.
- macOS only: a push marker whose process ID is above 99,999 was taken for a push at work, because `ps` fails for such a number.

## Tests that had fallen behind

The number of checks of `doctor`, the state files of a remote and the marker of a push (D103), the order of `repair`, and the
moments at which a fetch takes the lock. Each still checks what it did, with the moment or the name that the specification has now.

On macOS: there is no `/dev/full`, so the test writes to a pipe that nobody reads. On a disk that folds case, a renamed directory is
seen by every look.

## Known limits

- On APFS, Git cannot delete a packed ref whose name is not UTF-8, since its lock file cannot have that name. `repair` still prints
  the command, which then fails and changes nothing. The two tests check that.
- `a_commit_during_uninstall_does_not_fail` failed on a busy Mac (load 10 to 30): the first start of a new hook took more than the
  second that `uninstall` waits ([M3-14](M3-14-commit-during-uninstall.md)). It passes alone, and on the Mac runner of GitHub.

## Evidence

- macOS, all of `gitregister`: 1,763 of 1,779 command tests passed after `6a5249a`. The other 16 passed after the macOS changes, run
  with their groups. The whole suite was not run again after those.
- `register-host`, `register-core` and `register-render`: passed before the macOS changes. Clippy and the format: clean after them.
