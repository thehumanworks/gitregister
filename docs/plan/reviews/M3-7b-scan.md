# M3-7b `scan`: how it was checked

A complex change (DECISIONS D98): no review agent. After the implementer's two parts, two fresh passes from the committed checkpoint, the second narrow; beside them black-box tests written from the specification. All three passes are used.

| Found by | Faults corrected |
|---|---|
| The model, before the code | two rules of the packet that lose links |
| A trial by hand | a recorded session was not taken when it grew; the hint named a fixed date; `init` and `resume` did not name `scan` |
| Pass 2 | unreadable and deleted reflogs; retries counted over all rounds; Git processes for each amend; nothing said of what was captured before a failure; a marker of an unknown session counted for another; a full queue |
| Black-box tests | a first install showed zeros and named no way to older sessions |
| Pass 3 | a session excluded since its capture still got links (drain too); a marker without a name went to a sub-session |

## Evidence on the merged tree (`origin/main` e5e3eff, commit e1cb620)

- `scripts/gate fast`: PASS.
- `cargo build --workspace && cargo test -p e2e --no-fail-fast`: 563 passed, 0 failed, with both Gits.
- `nix build` (run without the `setpriv` prefix): passes.
- Trial by hand with the built binary in a `mktemp -d` repository: init, scan, dry run, scan twice, an amend, pause, a commit through the hooks, `purge` and a scan after it (the session stays away), `verify`, `status`. No byte of the other project's transcript under `.git`.
