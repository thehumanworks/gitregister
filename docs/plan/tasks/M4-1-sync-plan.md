# M4-1-sync-plan: what a remote may receive, as functions of values
Milestone: M4    Agent: implementer    Depends on: M1 (the ledger), M3-0 (families)

## Goal

Everything `sync` decides, without Git: whether the consent for a remote still stands, which records are eligible for it, which snapshots go, what is held back and why, and what is written to a session ref on the remote. After this packet the shell packet (M4-2) only resolves URLs, runs `ls-remote`, `fetch` and `push`, and asks Git which commits are published. This is the code that decides whether private text leaves the machine: a wrong answer here cannot be taken back.

## Requirements

- REQ-SYNC-001: nothing is sent to a remote until the user enabled sharing for it; if its URLs later change, nothing is sent until `share` is run again.
- REQ-SYNC-002: what is shared is chosen per remote (nothing, ledger records, or records and transcripts); a transcript only ever goes to a remote that also has its ledger entry.
- REQ-SYNC-003 (the list, not its printing): `sync --dry-run` lists each record, each session with its size and redaction count, and what is held back and why.
- REQ-SYNC-004: only records about published commits are sent; a session that has other, unpushed commits keeps its newer transcript local until they are pushed or the user allows it.
- REQ-PRIV-004 (the sharing part): `private <session>` keeps its links and its transcript from ever being shared; `allow <session>` shares a session that is held back by default (mixed scope).
- REQ-NFR-007: a record of unknown format is never published to a remote that does not have it, and its session's content and ref are left alone.

## Design

Read ARCHITECTURE §5.5 whole, §5.6, and FORMATS §3.0, §3.3, §3.4 and §4 before you design. New module `crates/core/src/sync/` (pure). The names below are fixed where they cross to M4-2; the inside is yours.

### 1. Consent

- `Level`: `None`, `Ledger`, `All`, ordered. `Level::parse(text)` reads the value of `register.<remote>.share`; another value is an error that the caller shows, and nothing is sent.
- `Consent`: the state file `state/remotes/<remote>/consent`, `t` = `consent`, `v` 1, keys `at`, `level` (`ledger` or `all`), `fetch` and `push` (arrays of URL strings, sorted, without repeats, each 1 to 4,096 bytes, `push` not empty), and optional `commits` (a remote name: the value of `register.<remote>.commits` when it was given). Encode and parse as the other local files (`core::event` is the pattern; a well-shaped file of a greater `v` is "newer", and then nothing is sent).
- `standing(stored: Option<&Consent>, level, resolved now: fetch URLs, push URLs, commits) -> Standing`: `Never` (no file, or the level is `None`), `Changed(what)` with `what` one of `Urls`, `Level` (the configured level is greater than the one consented to), `Commits`, or `Good(level)` where the level is the configured one (it may be lower than the one consented to: a person may lower it in the configuration without `share`, never raise it).
- A URL can hold a password. `Consent` has no `Debug` that prints one and no function that returns a URL for a message other than `shown()`, which gives each URL without the part between `://` and `@`.

### 2. The sharing state of a session

- State file `state/sharing/<session id>`, `t` = `sharing`, `v` 1, keys `at`, `state` (`never` or `allow`).
- `effective(session, ledger, states) -> Sharing` with `Never`, `Allow` or `Default(shared: bool)`: the session's own state; without one, that of the nearest session above it that has one (`Ledger::ancestors`); without any, the default, which is not shared when any entry of the session that this version can read says `scope` `mixed`, and shared otherwise. "Any entry" and not "the current one": a false or later entry can make a session more private, never less.

### 3. What is asked about commits

- `commits_to_ask(local, remote, states) -> BTreeSet<CommitId>`: the commits of the links that could go or could hold something back, and no others (a session that is `Never` asks nothing).
- The answer for each: `Standing::Published`, `Local` (the code repository has it, a local branch or a `HEAD` reaches it, and it is not published) or `Other` (not in the repository, or reached by nothing local). M4-2 gets these from Git; here they are a map.

### 4. The selection

`select(input) -> Selection`, where the input is the local ledger, the remote's ledger as fetched in this run, the level, the sharing states, the map of section 3, and for each session the snapshots whose content is local and the snapshots that the remote's ref holds. The rules are the table "Eligible for R" and step 5 of §5.5, with these readings, which are decisions:

- A Tombstone goes when its session has any record on the remote *or selected in this run*, so an entry never arrives without the tombstone of its snapshot.
- The entry of a scrubbed snapshot is eligible like any other (it has no text, and it still counts for replacement); its content is never sent.
- For a sub-session the links of its root and of every session between count as its own, for "some link is on R or eligible" and for pending work.
- A record of unknown format is never selected. A session with one among its entries or tombstones sends no content and is listed as held back.
- With level `Ledger` no snapshot is selected, and none is listed as held back for that reason: the level is said once.

`Selection` gives, in a fixed order (path order for records, session key then snapshot ID for content): the records to send as paths into the local ledger; the snapshots to send with the size and the redaction count from their entry; and everything held back, each with one reason from a closed set (`Private`, `MixedScope`, `Unpublished` with the number of commits, `PendingWork` with the number of commits, `Purged`, `UnknownFormat`, `Conflict`, `NoContentHere`, `NoLinkShared`). A session's entry that is held back is listed once, not once per snapshot. No type here holds transcript text, a title or a URL.

`after(remote, local, selection) -> Ledger`: the remote's records plus the selected ones (the tree of the commit that is pushed). It is a union that cannot fail here; if `merge` returns an error, return it.

### 5. A session ref on the remote (step 7)

`session_push(input) -> Push` for one session, where the input is the remote's ledger *after* the ledger was published, the remote's tree as `Absent`, `Newer`, `Invalid` or the set of snapshots it holds, the snapshots selected for it, and whether the remote's ledger was looked at again and had not moved. `Push` is `Nothing`, `Write(snapshots, of which new)`, `Delete`, `LookAgain`, or `Leave(why)` with the four cases of step 7 as a closed set. Rules beside those four: a snapshot that the remote holds and its ledger still calls current stays, whatever the sharing state now is; one that the ledger no longer calls current is dropped; a tree with nothing left is deleted; a readable purge Tombstone deletes the ref whatever its tree is; an `Invalid` tree is replaced only when there is something to write, and is reported either way.

`sessions_to_visit(...)`: the sessions for which step 7 does anything at all (something selected, or a ref on the remote whose tree may hold what is no longer current), so M4-2 fetches no ref it need not.

### 6. After a merge (step 4)

`local_cleanup(merged ledger, the snapshots each local session ref holds) -> ` for each session `Keep`, `Rewrite(snapshots)` or `DeleteRef`, and the counts that `sync` prints (voids and tombstones that arrived). If `core::plan` or `core::session_tree` already decides this for a local capture, call it; do not write the rule twice.

## Files

May create or change: `crates/core/src/sync/**`, `crates/core/src/lib.rs` (the module line), `crates/core/tests/sync/**`, `crates/core/tests/sync.rs`.
Must not change: `crates/core/src/ledger/**` beyond adding a read-only accessor that you name in the report; the record model; `docs/spec/**`; the vectors.

## Acceptance

1. `scripts/gate fast` passes. No panicking construct, no I/O, no clock.
2. A scenario test for each row below, by name, each building a small local and remote ledger with the test helpers that `crates/core/tests` already has. Each states the whole expected `Selection` (sent and held back), not one field:
   1. a link to a published commit and its repo-scope session: link, entry and snapshot go;
   2. the same with level `Ledger`: records go, no content;
   3. the commit is not published: nothing goes, held back as `Unpublished`;
   4. two links of one session, one published and one `Local`: the published link goes, the entry and the content wait as `PendingWork`; with `allow` they go;
   5. the same where the second commit is `Other` (dropped work): no pending work, everything of the first goes;
   6. `private`: nothing of the session goes, its link neither;
   7. mixed scope without a state: held back as `MixedScope`; with `allow` it goes; one `mixed` entry among two makes the session mixed;
   8. a sub-session without a link whose root has a published link: its entry and content go with the root's; with `private` on the root nothing of either goes; with `private` on the sub-session only the root goes;
   9. a void of a published link: goes; a void of a link whose commit is not published: waits;
   10. a purged session with records on the remote: the tombstone goes, nothing else; without any record on the remote: nothing goes;
   11. a scrubbed snapshot with its replacement: both entries and the tombstone go together, only the replacement's content goes;
   12. a record of unknown format in the local ledger that the remote lacks: not selected; one in `sessions/` of a session: that session's content is held back as `UnknownFormat`;
   13. a snapshot with two different entries: not sent to a remote that does not hold it;
   14. a current snapshot whose content is not local: `NoContentHere`, and its entry still goes;
   15. everything already on the remote: the selection is empty, and `select` on the result of `after` is empty too (property test over generated ledgers: a second run sends nothing).
3. Property tests over generated ledgers and answers: (a) nothing of a `Never` session is ever in a selection, at any level and with any answers; (b) every selected link or void names a `Published` commit; (c) every selected snapshot has its entry on the remote or selected, and its session has no purge tombstone; (d) `after` contains the remote's records byte for byte; (e) raising one commit from `Local` to `Published` never removes anything from the selection of a session without `private`.
4. `session_push`: a test for each of the four cases of step 7, for `LookAgain` followed by the same call with "had not moved", for a purge over a `Newer` tree, for the empty tree, and a property test that a `Write` never contains a snapshot that the given ledger does not call current.
5. `standing`: every row of a table of your making (no file, level none, URLs changed in fetch only, in push only, order of URLs changed (not a change), level raised, level lowered, `commits` added, removed, changed, file of a newer version), and `shown()` hides `user:password@` and leaves a URL without one as it is.
6. The mutation check on `crates/core/src/sync/` (output under `.work/m41-mut`): every survivor killed or explained.
7. In the report: the table of state file keys as you built them; every place where §5.5 was unclear or two sentences disagreed, with the reading you took; and how the types keep text and URLs out of the selection.

## Out of scope

Running Git, resolving URLs, `ls-remote`, the retry loop, signatures, the check that a fetched ledger only adds records (M2-6 has `history`, M4-2 calls it), printing the dry run (M4-2), `purge` and `scrub` themselves (M4-4), `--restore` and `--accept` (M4-2).
