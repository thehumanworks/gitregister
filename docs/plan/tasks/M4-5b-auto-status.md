# M4-5b-auto-status: the automatic sync after a push, and what `status` and `doctor` say about remotes

Milestone: M4    Agent: implementer    Depends on: M4-2c-sync, M4-3-signing, M4-4a-purge

## After D83 point 3 and D86 point 2 (2026-12-27), which count where this packet has one remote
A push to R is followed for each remote whose `commits` remote is R (R itself too, unless it follows another): `pre-push` writes one `pushed` event for each of them, with that remote's name, and starts one detached process, which waits for the pushing Git once and then syncs those of them whose `auto` is true, one after another; each run clears only its own remote's markers. The hook is called with R; which remotes follow R the process (or the hook, if that keeps it inside its time: measure) finds from the configuration, so the hidden way in may take R alone. A push to a remote that follows another starts nothing for it and writes no marker for it. The model's configuration for the test with a second remote is `Sharing.follow.cfg`; promises `EveryPushIsFollowedEverywhere`, `AWaitingPushIsShownEverywhere` (three breaks that only that configuration notices: a sync started for the pushed remote only, a marker for the pushed remote only, a run that clears the markers of every remote).

## Goal

With `register.<remote>.auto` true, a `git push` to that remote is followed by a background sync that publishes what became shareable, without ever delaying, failing or interrupting the push or the user. `status` shows for each remote what is shared, what waits and what went wrong, and `doctor` names what the user has to fix.

## Requirements

- REQ-SYNC-008 (SHOULD): with `register.<remote>.auto` true, a push to that remote is followed by a background `sync` for it. A rejected or dry-run push publishes nothing, the user's push is never delayed or failed, and no other command ever publishes.
- REQ-SYNC-005: a refused push is reported once, remembered, and not retried until the user runs `sync` again.
- REQ-QUERY-009: `status` answers in one screen, among the rest: what is unpublished for each remote, what failed last and whether it will be retried.
- REQ-LEDGER-004 (hooks never sign: the background sync may, it is no hook, but never asks), REQ-NFR-003 (a hook's time), REQ-CAPTURE-008 (a hook never fails a Git command), REQ-PRIV-001 must hold.

## Design

Fixed: ARCHITECTURE §5.5 "Auto" (with the three differences), §5.1 (how the drain is started detached: the same way), §4.5; FORMATS §6 `remote-error`, `purging`, §8 `status`; DECISIONS D49 point 4.

- **The hook** (`pre-push`) does what it does today and, when `register.<remote>.auto` is true for the remote it was called with, starts `gitregister sync --after-push <remote> --pid <process ID of the pushing Git>` detached, in the way the drain is started; reading one configuration value must keep the hook inside its time (measure it; the hook reads the configuration once already if it does: say what you found). A push to a URL without a remote name starts nothing.
- **The waiting.** The process waits until the Git that pushes is gone: by the process ID when the platform lets it observe one without `unsafe` (say how: a poll of `kill -0` through a child is not acceptable in a loop faster than 100 ms; a `ps -p` every 200 ms up to ten minutes is), otherwise a fixed 5 s. Then `sync` for that remote with the three differences of §5.5. `--after-push` and `--pid` are not in the help: they are the hook's way in, and by hand they work and say nothing.
- **The log line**: time, `auto-sync`, the remote's name, the value of `published`, and the numbers sent; nothing from outside.
- **`status`** gets a block for each remote that has `share`, `fetch` or a file under `remotes/<remote>/`: the level and whether the consent stands (`share again` with what changed), when its ledger was last fetched, how many records the local ledger has that the store's copy of the remote's ledger lacks ("as of the last sync"; no network, no walk of the code repository), a push that no sync followed (`pushed`), the remembered error with its kind and age and the command that tries again, and the number of unfinished deletions (`purging/`). In `--json`: `remotes`, an array of `{remote, level, consent, fetchedAt?, notThere, hasPushWaiting, error?, purging}` (FORMATS §8 `status` has it since D50, with `changed`; build that).
- **`doctor`** gets checks, each with what to do: a remote with `share` set and no consent; a consent whose URLs changed; an unfit remote that is shared; a `trusted`, `error` or `purging` file that cannot be read; `auto` true while `core.hooksPath` or the installation has no `pre-push` hook of ours; signing required and no key that Git can find (`user.signingkey` empty with a format that needs one).
- Nothing here contacts a remote except the background sync itself.

D57 (after this packet was written): the automatic sync sets `GIT_ASKPASS` and `SSH_ASKPASS` to a program that fails without asking and `GCM_INTERACTIVE=never` (a test: an askpass program that writes a marker file is never started); it writes one `log` line for each run, also a good one, without the remote's name; a run that did not reach the remote writes no `error` file and leaves the `pushed` marker, so `hasPushWaiting` stays true; it signs as `sync` does.

## After the model of sharing (2026-12-27, DECISIONS D78 point 5)
1. The automatic sync waits for the lock as `sync` does; it does not end because another program holds it. Acceptance 7 changes with it: two pushes in a row, and a push right after a commit whose drain still runs; the remote ends with everything, and no `pushed` marker is cleared by a run that looked before the push it belongs to.
2. A run clears only the markers that it read before its look at the remote, and of those only the ones whose push had ended by then. The marker names the Git that pushes (`pusher`, FORMATS §6); one without it counts as ended after the fixed time that the automatic sync waits.
3. The automatic sync does not remove the remembered error before it tries, which a person's `sync` does; `fetch` removes only an error of a kind that a fetch can have (built with `M4-7`).
4. Two programs of one clone are now the usual case. The promises for that are in `Sharing.beside.cfg`: `ADoneSyncIsNoted`, `TrustedNeverGoesBack`, `NoFalseAlarm`, each with a property test in `crates/cli/tests/cli/sync/meanwhile.rs`.
5. Decided (D83 point 3, the model's second round: `EveryPushIsFollowedEverywhere`, `AWaitingPushIsShownEverywhere`): `pre-push` to R writes one `pushed` event for each remote whose `commits` is R, R itself included, and starts one detached process that does those with `auto`, one after another; each run clears only its own remote's markers. Tests `every_push_is_followed_by_a_sync` and `a_marker_goes_only_with_a_sync_that_saw_its_push` (`Sharing.auto.cfg`), and one with a second remote that follows the first one's commits.

**Rules 3 and 11 of D99.** *Rule 3.* An automatic sync reads `remotes/<remote>/error` once more just before it asks for a signature (`make_ledger` in `crates/cli/src/sync/signed.rs`, after the hold of the lock and before `Store::sign`), and ends when one is there with a kind other than `incomplete`; the run's directory goes then too. A `sync` that a person typed never does. *Rule 11.* An automatic sync ends when another sync of the clone waits for the key of that remote. It may step back only when that run will surely see its push. So either the last look of the run that waits asks also whether a `pushed` marker of the remote is newer than its selection, and it starts again then; or the marker stays, and the next automatic run follows it. Every push is followed; after a No, or when the run that waited was killed, the push is shown as waiting in `status`. The rule does not hold on a file system without locks, because nobody can tell there that a run waits. A `sync` that a person typed never steps back. The model `Signing` gets the rule before it is built, with the promise that every push is followed. The directory of a run does not say today for which remote it is: the rule needs that, in `about` or in a file of its own. Tests, from the rows in `verification/models/README.md`: `an_automatic_sync_leaves_the_key_alone_after_a_failure` and `a_sync_by_hand_asks_the_key_again`. `status` does not show a remembered `unsigned` yet, nor any other kind: that is the block for each remote in this packet. *The line of a waiting key.* `make_ledger` always gives it today. An automatic sync has to give `Store::sign` a `waits` that does nothing.

## Files

May create or change: `crates/cli/src/hook/git.rs` (the start, small), `crates/cli/src/sync/**` (`--after-push`), `crates/cli/src/{parse,help}.rs`, `crates/cli/src/status*`, `status/**`, `crates/cli/src/doctor/**`, `crates/core/src/sync/**` only for a pure function that `status` needs (what the remote's copy lacks), `crates/host/**` for the detached start and the waiting if the drain's cannot be reused as it is (say why), tests beside each, `tests/e2e/tests/hooks.rs` only by a new test.
Must not change: the other hooks, the drain, transport, formats, `docs/**` other than your report.

## Acceptance

1. `auto` true, level `ledger`: `git push origin main` returns at the speed of a push without it (measured, both in the report), and within the test's patience the remote has the ledger with the link of the pushed commit. `git push --dry-run` and a push that the remote rejects publish nothing new.
2. `auto` false or unset: no process is started (recording host and an e2e test that looks for the process).
3. The remembered error: the remote refuses → one `error` file, one log line; three more pushes start the process and it ends without a look (count the Git processes); `sync` by hand clears it.
4. Signing required and the signing program fails → `unsigned` remembered, the signing program is called once in four pushes.
5. Nothing asks: a fake `ssh` on the `PATH` records its arguments (`-o BatchMode=yes` present when the user set no ssh command; the user's `core.sshCommand` used unchanged when set); a credential helper that would prompt is never reached with a terminal (standard input is the null device).
6. The hook never fails the push: with a register that cannot be written, a missing binary on the detached start, and a lock held for a minute, `git push` ends 0 in its usual time.
7. Two pushes in a row, and a push right after a commit whose drain still runs: the second background sync waits for the lock (point 1 of "After the model of sharing"), and the remote ends with everything.
8. `status` for: never shared; shared and all there; records waiting; URLs changed; an error remembered; a purge unfinished; a push waiting. Each a test of the text and of `--json`. `status` starts no process with a URL and stays inside its time on the measuring fixture.
9. Each `doctor` check has a test with the sentence that says what to do.
10. `scripts/gate fast`; mutation check; hand trial in the report.

## Out of scope

A daemon, a schedule, retries with a delay, publishing from any other hook.

**Added 2026-12-28 (model `AutoSync`, DECISIONS D103).** Build rules 1 to 14 of `docs/plan/reports/MODEL-auto-sync.md`, with `rounds` for rule 11 of D99, and the changes to the code of M4-3 that the report lists; where this packet says otherwise about rules 3 and 11, the report and ARCHITECTURE §5.5 count. The nine properties named in `verification/models/README.md` get property tests. The way to find the pushing Git (rule 1) was tried on Linux only: on macOS ask `ps`, and say that it was not tried.
