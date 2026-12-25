# M4-2c-sync: `sync` publishes what a remote may have

Milestone: M4    Agent: implementer    Depends on: M4-2b-share-fetch

## Goal

`git register sync` brings a remote and a clone to the same records: it receives (M4-2b), selects what the remote lacks and may have (M4-1), publishes the ledger and then the transcripts, and says exactly what went and what is held back and why. `--dry-run` shows the same without sending or writing. After this packet two clones share links and, at level `all`, transcripts through a plain bare remote.

## Requirements

- REQ-SYNC-001: nothing is sent to a remote without a consent that stands; after a change of URLs nothing is sent until `share` again.
- REQ-SYNC-002: a transcript is only ever sent to a remote that also has its ledger entry.
- REQ-SYNC-003: `sync [<remote>]` fetches, merges and publishes for the enabled remotes; `--dry-run` sends nothing and lists exactly what would be sent: each record, each session with its size and redaction count, what is held back and why, and the destination URLs.
- REQ-SYNC-004: only records about published commits are sent; a session with other, unpushed commits keeps its newer transcript local.
- REQ-SYNC-005: a push rejected because the remote moved is resolved by fetch, merge and retry, a bounded number of times; a push refused for lack of permission is reported once, remembered, and not retried until the user runs `sync` again.
- REQ-LEDGER-005: `sync --accept <remote>` accepts a replaced or missing history. REQ-SYNC-006: `sync --restore <remote>` publishes the records again from the local store.
- REQ-PRIV-001, REQ-PRIV-004 (`private`, `allow` decide what goes), REQ-PRIV-005 (shared records hold no free text), REQ-NFR-006, REQ-NFR-008 must hold.

## Design

Fixed: ARCHITECTURE §5.5 whole (the table of eligibility, steps 5 to 7 with the four cases where step 7 holds back, "The commands", "What a push did"), §7.5; FORMATS §8 `sync`, §6 `remote-error`; DECISIONS D45 (points 7 and 16), D46. The decisions are M4-1's functions (`commits_to_ask`, `select`, `after`, `session_push`, `sessions_to_visit`, `standing`, `effective`); this packet executes them and decides nothing itself. If a case of §5.5 has no function, say so and add it to `crates/core/src/sync/` with its tests, not to the command.

- `sync` drains first (as `show` does), then for each remote: `receive` (M4-2b), then, when the consent stands, steps 5 to 7.
- **Published commits**: the heads come from the look of step 1 (or a second look at the `commits` remote); `Standing` for each commit of `commits_to_ask` from the code repository (ancestry of the heads that the code repository has; heads it lacks are skipped and counted). Few Git processes: one `rev-list`/`merge-base` plan for all commits, not one process per commit; state the count in the report for 1, 100 and 10,000 links.
- **Step 6**: the commit is built in the store (parent the remote's ledger, tree its records plus the selection: `after`), pushed with the fetched commit as the expected value. `End::Moved` → back to step 1, at most five times in all, then `kept moving`. `End::Refused` → once more for that ref (D45 point 7: the caller's second try), then the `error` file with kind `refused` and the next remote. After `Taken`: merge the pushed commit into the local ledger and move the store's ref and `trusted`.
- **Step 7** only after step 6 was taken or had nothing to do: for each session of `sessions_to_visit`, read the remote's session ref (fetch it into the store when it differs from `refs/register/remotes/<remote>/sessions/…`), ask `session_push`, build the tree in the store, push with the remote's value as the expected one (creation: absent; deletion included), then write or delete the store's ref for it. `LookAgain` goes back to step 1 and counts as a try. Sessions are pushed in one `push` call where their changes are independent; a second try pushes only the refused ones (the report of M4-2a says how `at` behaves then: keep the first answer of a URL that already took a deletion).
- **A tombstone that arrives** (step 4, with M4-2b's cleanup) also removes its snapshot from the store's refs of remotes: a ref `refs/register/remotes/<remote>/sessions/…` whose tree holds a snapshot that the merged ledger no longer calls current is deleted (the next visit of that remote fetches its rewritten ref). Test it with acceptance 8.
- **Several push URLs** make a remote unfit (DECISIONS D50): `sync` publishes nothing there, says `unfit` and names the setting, and still fetches. Transport reads the result for each URL all the same; where a URL did not take a push, it is named (without credentials) and the remote is not done.
- **A branch called like the ledger** (D45 point 16): when the ledger push is refused and the look shows such a branch, the message names it and says that it has to be deleted on the remote.
- **`--dry-run`**: steps 1 to 5 with nothing written (no ref, no state file, no merge; D46 point 4). The selection is computed against the union in memory. What it lists must equal what a `sync` right after it sends: one test compares the two documents.
- **`--accept`, `--restore`** as "The commands" says. Where there is nothing to accept or to restore, the command says so and goes on as a plain `sync`; the two exclude each other; `--restore` sends nothing without a consent that stands (D50 point 6).
- **Remembered refusal**: a plain `sync` removes `error` before it tries. (The automatic sync that respects it is M4-5; give it one function to ask.)
- Output: text and `--json` as FORMATS §8. Never a title, a prompt, a path of a file in a transcript, or a URL with credentials. Status as "The commands" says.

From the transport review (M4-2d, after this packet was written): `Transport::push(&remote, changes, lock)` never waits. With `None` it takes the store lock itself, only in a partial clone; with a lock that the caller holds it lends that lock to Git, in any clone, so a slow push would hold up the drains: `sync` hands its lock over only when `is_partial_clone` says yes, and treats `StoreError::Busy` as the step that is tried again (step 6's retries), never as a failure of the remote. The six leases cost about 1 KiB of command line for each ref: one push carries at most 200 refs, and `sync` sends the session refs in as many pushes as that needs (each ref stands alone; the ledger went before). `TransportError::NotCommit` and `NotWhole` after a fetch are an `invalid` remote, as a tree that fails validation.

Added on 2026-12-24 (audit of M4-2b): the automatic sync runs for a remote whose `error` file has the kind `incomplete` and skips every other kind (ARCHITECTURE §5.5, Auto; FORMATS §6 `remote-error`); a sync that then succeeds removes the file. `sync` reports `keptOlder` as `fetch` does. Tests: a connection cut once, then a push, and the automatic sync has merged; a remote that stays `incomplete` is tried once at each push and nothing is printed.

## Files

May create or change: `crates/cli/src/sync/**`, `crates/cli/src/sync.rs`, `crates/cli/src/{lib,parse,help}.rs` (wiring), `crates/cli/tests/cli/sync/**`, `crates/core/src/sync/**` and `crates/core/tests/sync/**` (only for a case without a function, or a bug with a failing test first), `crates/host/src/store_io/**`, `crates/core/src/plan/**` and `crates/host/src/code_commands.rs` only where building the published commit, the session tree or the ancestry question needs something they lack (say what and why), `crates/host/src/fake.rs`.
Must not change: `crates/host/src/transport/**`, `crates/core/src/sync/transport/**`, `share`, `fetch` and `receive` beyond a bug with a failing test first, the drain, `docs/**` other than your report.

## Acceptance

Each with two clones (A, B) and a bare remote in a scratch directory, real Git, both Gits where the harness allows it.

1. Without `share`: `sync` sends nothing (the remote has no `refs/register/*`), says `not shared`, status 0. After `git remote set-url`: `share again`, nothing sent, status 2.
2. Level `ledger`: A links a pushed commit, `sync`; B `sync`; B's `show` prints the link. The remote has the ledger and no session ref. A link to an unpushed commit stays local and is listed as held (`unpublished`); after `git push` and `sync` it goes.
3. Level `all`: the transcript goes after its entry; B's store has the session ref of the remote after `sync`. A session with pending work keeps its newer snapshot local until the work is pushed or `allow` is run. `private` keeps links and transcript local; a mixed-scope session waits for `allow`.
4. `--dry-run`: the remote, every ref of the store and every state file are byte for byte as before; its document's `records`, `transcripts`, `refs` and `held` equal those of the `sync` that follows.
5. Race: A and B both `sync` new records at once (drive the order: B publishes between A's look and A's push) → A retries and both sets are on the remote; with a remote that moves five times, `kept moving` and status 2.
6. Refused: a remote whose `pre-receive` hook declines `refs/register/*` → tried twice, `error` file with kind `refused`, reported once, status 2; a second plain `sync` removes the file and tries again. A refusal for a moment (the directory of a neighbouring session ref removed during the push, as in the spike's test) is taken at the second try without a word.
7. Replaced and missing history: after the remote's ledger was replaced, `sync` says `replaced` and sends nothing; `sync --accept origin` goes on from the new one and the local records are published again by the selection. After `git push --mirror` from a clone without the store's refs (the ledger is gone), `sync` says `missing`; `sync --restore origin` brings the ledger and, at level `all`, the session refs back, each equal to what the store knew.
8. Removal: a snapshot that the remote's ledger no longer calls current (replaced by a newer one; scrub and purge are M4-4, so build the tombstone with the test harness) leaves the remote's session ref at the next `sync`, also for a session that is now `private`; a ref with nothing left is deleted.
9. The four cases where step 7 holds back, each a test (a snapshot without any entry while the ledger moved and while it did not; a session with a record of unknown format; a tree of a newer format, with and without a purge tombstone; conflicting entries).
10. A remote with two push URLs: `unfit` in `published`, nothing sent to either, the ledger still fetched, status 2. (The reading of each URL's result is tested in the transport, M4-2a.)
11. A branch `refs/heads/refs/register/ledger` on the remote: the message names it; nothing is written to it.
12. A second `sync` with nothing new starts no push (count the Git processes) and says `nothing to send`.
13. Nothing in any output or state file of these tests holds a title, a prompt or a password (search the outputs for the fixtures' marker strings).
14. `scripts/gate fast` passes; mutation check on the changed lines; a hand trial with the built binary whose output is in the report (levels `ledger` and `all`, a dry run, a held-back session).

## Out of scope

Signing the published commit (M4-3: leave one place where it will be signed), `purge` and `scrub` (M4-4), transcripts on demand, shallow and partial clones beyond what M4-2a's fetch already gives, `sync --after-push` and `register.<remote>.auto`, `status`/`doctor` lines about remotes (M4-5), the black-box matrix (M4-6), ssh and http(s).

Added on 2026-12-25 (report of M4-2b round 5): `RemoteError::at_url` gets the URL as it is configured, not one that is already in its shown form (a shown URL that is shown again can lose a part of a path with an `@`). And find out whether `refs/register/remotes/<remote>/…` in the store has the problem that the state directory had: two remote names that differ only in the case of their letters, or a rename that changes only the case, on a file system that takes them for one (loose refs are files). If so, such a name is unfit there as well (ARCHITECTURE §5.5 already refuses it for `share` and `fetch`); a test.

Added on 2026-12-25 (report of M4-2b round 6): `Consent::shown()` in `crates/core/src/sync/consent.rs` (from M4-1) has a rule of its own, `for_people`, that leaves an address without `://` whole, with its user and password. No command calls it today, only a test. `sync` prints nothing from it: it goes, or it calls `shown_url`, and its test follows. And when the fetch and the push URL differ only in the hidden part, `share` says that they differ only in the name or password; for two repositories directly under a host with an `@` in their names (`a@v2.git`, `b@v2.git`) say instead that they differ in a part that is not shown.

Added on 2026-12-25 (fourth audit of M4-2b), and it answers the question above about remote refs: yes. After `fetch origin` merged a ledger and the remote was then renamed to `Origin`, both pieces of advice that the refusal gives (remove the directory, rename it) end in `git update-ref` failing with status 128, because the store still has `refs/register/remotes/origin/ledger` and this file system takes the two names for one (`crates/cli/src/advice.rs`). Nothing is lost, but the user has no way on. Make a way: the refusal's advice must work when followed, also after a fetch (the refs of the old name are moved or removed with the state directory, under the lock), with a test that follows the message's own words with both Gits.

Added on 2026-12-25 (report of M4-2b round 7):
- The host now answers `Words::Passed(text)` or `Words::HeldBack { status }`, and `read_push` gives `NotTaken(None)` for a remote whose words are held back: `sync` handles both. `At.url` of a push report comes from Git's `To` line; for such a remote print the configured URLs through `shown_url` instead.
- The sentence for held-back words says today that the URL has a password or a name that is not plain; ARCHITECTURE §5.5 now says "may hold a password", because an `@` in a path holds the words back too. Bring the sentence in line, in `fetch` and `share` as well.
- The advice after a rename only in case now says what works today (giving the remote its old name); its test fails once this packet makes the other two ways work, and is then turned round.
- For a plain remote, a part of a URL's query that a helper prints on its own stays in the words; §5.5 has no rule for it. Look at it with the http(s) tests of M7.

Added on 2026-12-25 (fifth audit of M4-2b, verdict ACCEPT with five MINOR; these three are the first work of this packet, tests first, both Gits):
- "Plain" also asks that `share` hides nothing of the URL but the plain name (ARCHITECTURE §5.5, "And `share` must hide nothing else"). The audit's cases, whose words show what `share` hides: `ssh://ada:<password>/x` (the host was forgotten), `ssh://ada:<password>%2540host.example/x`, `ssh://host.example/x?token=<secret>` (text, `--json` and the `error` file). Build the check on the shown form itself, so that the two cannot part ways again, and test that as a property: for any URL, when the words are passed on, the shown form differs from the URL by at most one plain name and its `@`.
- `share <remote> none`: the second read without `config.worktree` (§5.5). The audit's case: `.git/config` includes at its end a file with `register.<remote>.share=ledger`, the main worktree's `config.worktree` has `none`, a linked worktree exists; today status 0 and the linked worktree still reads `ledger`.
- No command-line test has `pushInsteadOf`: only a core test catches a check that ignores the push form. Add one.

Added on 2026-12-25 (report of M3-13): with `push.gpgSign=true` and a remote that takes signed pushes, the push runs the user's `gpg.program` and fails when that fails (status 128, both Gits); in a background sync it could wait for a passphrase. The form stays (ARCHITECTURE §5.5: whether a push is signed is the user's). Test with a stand-in `gpg.program`: a sync at the command line passes its failure on as a failed push; a background sync with a `gpg.program` that never returns ends by the time limit that holds for a credential helper (D57) and leaves the marker.

## Round 2 (2026-12-25, the audit: no BLOCK, 3 MAJOR, 6 MINOR; the auditor's trials are `.work/_scratch/audit-m42c/audit.rs` with their logs)

Work in a clone of the joined tree (`.work/accept-m42c` at `04a525a`, which is today's dev with round 1), not in the older copy.

1. MAJOR: `--restore` sends transcripts that a plain `sync` holds back (`restore.rs:183-190`, a rule of its own): a session with a tombstone of a newer format, a sub-session of a purged session, two entries for one snapshot (trials a1 to a3). One rule in `core::sync` says what is held back, and `--restore` asks it.
2. MAJOR: in a partial clone the gate is asked before the wait for the store's lock (`pushed.rs:73`, `:104`), so `private` or `share <remote> none` run during the wait is ignored (trial a4). The lock first, then the gate.
3. MAJOR: a push that reached nobody is said and remembered as `refused` (`pushed.rs:149`; `Pushed.no_answer` is never read; trial c1). ARCHITECTURE §5.5 "What a push did" now says: no line for the ref and the old value at the look is `unreachable`, nothing is remembered; the new value at the look is taken.
4. MINOR: the gate compares the URLs too (`gate.rs:27, 129`; trial a5: `set-url` and `share` between two pushes sent the transcript to a repository without a ledger), and the local ledger that the selection was made from (trial d1: a tombstone or a `mixed` entry recorded between the merge and the pushes). §5.5 lists what is compared.
5. MINOR: no output says "nothing was sent" or "nothing is sent to it" beside `sent:` (trials a4, b2, and the old Git in a partial clone).
6. MINOR: with a Git older than 2.45 in a partial clone `--restore` sends nothing either (§7.3), and a plain run that merged does not say `fetched: incomplete`.
7. MINOR: `ledger` in the document names the commit after the push (`view.rs:20`, trial c2); the words for a busy lock after a push do not say "nothing was fetched" (`receive.rs:158`).
8. Decided: `--restore` and sessions that are `private` now. §5.5: when the trusted ledger commit holds a record of such a session, `--restore` sends nothing, names the sessions and the two ways on (`allow <session>`, or `sync --accept <remote>`), status 2 (REQ-PRIV-004; trial b1). A state that cannot be read counts as `private`. Tests for a remote that lost its ledger and for a new repository after `set-url` and `share`.
9. Decided: `share` writes no setting that already has its value (the configuration file keeps its bytes and its time): compare first, in `settings::set`. The tester's three sharing tests wait for this.
10. Decided: a partial clone with a Git older than 2.45 stays as built (§7.3; M7-5 item 28 looks for a way).
11. Corrected: the Design sentence above that says a kept session ref goes when the ledger "no longer calls current" what it holds should say that a tombstone removes it (the code is right, and so is acceptance 8 for the remote). Two tests that are missing for acceptance 8: a snapshot replaced by a newer one leaves the remote's ref at level `ledger`, and for a session that is `private` now.
12. Tests for the breaks that nothing catches (the auditor's list): `commits` not compared in the gate; `--restore` without its check for replaced snapshots, and for tombstones; a push without a known result taken as success, for the ledger and for the sessions; a session ref that moved is ignored; content for a ref that could not be fetched is not held back; `Busy` ends the run instead of a new try; a partial clone's push without the lock; a push error is remembered; `--accept` at every try, not only the first; a listing of `state/sharing` that fails counts as empty; a dry run sets `register.<remote>.fetch`; a dry run moves the refs of a renamed remote, or does not look for them; and the dry-run guard in `publish.rs`, which a dry run whose fetch of a session ref is cut does reach (trial a7).
