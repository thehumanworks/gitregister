# M4-2b-share-fetch: `share` and `fetch`

Milestone: M4    Agent: implementer    Depends on: M4-1-sync-plan, M4-2a-transport, M2-6-verify-repair

## Goal

A user can enable sharing for a remote and see exactly what that means (`share`), and can bring another clone's ledger into their own (`fetch`): looked at, fetched into the store, validated against what was trusted, merged by union. After this packet two clones can read each other's links through a bare remote once somebody has put a ledger there by hand (publishing is M4-2c). The receiving half is one function that M4-2c's `sync` calls.

## Requirements

- REQ-SYNC-001: nothing is sent until `share <remote>`; the command shows every URL the name resolves to for fetch and push, what will be sent, and what is known and not known about who can read it there, then records the choice; if the URLs later change, nothing is sent until `share` again. (This packet: the view, the consent, the configuration. That nothing is sent without it is M4-2c's.)
- REQ-SYNC-002: what is shared is chosen per remote (`none`, `ledger`, `all`); a remote that holds no code can take the records for another remote's commits (`register.<remote>.commits`).
- REQ-SYNC-006: fetched data never replaces local data: each remote's state is kept apart, validated, and merged into the local ledger by gitregister.
- REQ-SYNC-007: `fetch [<remote>]` fetches the ledger from any remote without enabling sharing. (On-demand transcripts are M4-5.)
- REQ-LEDGER-005: a remote's ledger that does not descend from the last one accepted from that remote, or that is gone, is not merged and not treated as empty; it is reported as replaced or missing.
- REQ-LEDGER-002 (the union never fails), REQ-PRIV-001 (the only network operations are those of Transport), REQ-NFR-006 (an error names the operation and a ref, never content), REQ-NFR-008 (text from outside is escaped) must hold.

## Design

Fixed (read these first): ARCHITECTURE §5.5 "Consent is for a destination", "The commands", steps 1 to 4, "Transport"; §4.5 (the files under `state/remotes/<remote>/`); §7.2 (limits), §7.5 (output, status, escaping); FORMATS §6 rows `consent`, `trusted`, `remote-error` and §8 `share`, `fetch`; DECISIONS D45, D46. The report `docs/plan/reports/M4-2a-transport.md` has the interface of `register_host::transport::Transport` and what its caller has to know.

- **Pure first.** What can be a function of values goes into `crates/core/src/sync/`: the parsers and writers of `trusted` and `remote-error` (as `consent.rs` does it, with `Parsed` for a newer version), the decision of step 3 as one function (inputs: the trusted commit or none, whether the store's ref for the remote exists, what the look found, whether the fetched commit descends from the trusted one, what the check of its new commits said, whether `accept` was asked; output: merge, unchanged, no ledger, replaced, missing, invalid), and the sentences of the `share` view. The consent itself, `standing`, `Level` and the selection exist (M4-1); do not rewrite them.
- **The receiving half** is one function in `crates/cli/src/sync/` (new module), something like `receive(machine, layout, remote, Accept) -> Received`, that does steps 1 to 4 and that both `fetch` and (later) `sync` call. Its result carries what M4-2c needs afterwards: the remote's ledger as read, the merged local ledger, what the look saw (the branch and tag heads when they were asked for), and the numbers of what arrived.
  - Step 2 uses `Transport::fetch` with the store's lock, with `tip` the commit of `refs/register/remotes/<remote>/ledger` when the store has it.
  - Step 3 uses what `verify` already has for a ledger's history (`Store::check_history`, `check_ledger`, `earlier`); if those cannot answer "only adds records since the trusted commit, each valid or of unknown format, at the path of its hash, within the limits", say what is missing and add it there, not a second checker.
  - Step 4 in one store plan where the plan allows it: the ref `refs/register/remotes/<remote>/ledger`, the merge commit (both parents; nothing when the remote's ledger is already contained), then `trusted`, then the local cleanup that M4-1's `local_cleanup` and `arrived` decide (snapshots that a tombstone removes). A crash between any two of these must leave a state that the next run completes: test each gap.
  - The lock is held while the fetch writes and while the merge is written, not during a look.
  - What does not finish writes `state/remotes/<remote>/error` as FORMATS says (not for a remote that cannot be reached), and a run that finishes removes it.
- **`share`** as "The commands" says, word for word in behaviour; the wording of the sentences is yours, plain and short, and the same in every run. It reads the remote through `Transport::remote` (no network) and refuses what `check_push` refuses, with the setting named. Writing the three configuration keys goes through the host's command list for the code repository (`crates/host/src/code_commands.rs`): allow exactly `config --local register.<remote>.<key> <value>` for the three keys, nothing wider. The consent file is written with owner-only permissions, like every state file that can hold a URL.
- **`fetch`** as "The commands" says. For each remote one line: the name, what was fetched, what arrived by kind; a remote that was not done gets a line on standard error that ends with what to do (`sync --accept <remote>`, `sync --restore <remote>`, the setting to change, try again later).
- URLs are shown without the part before `@`, without query and fragment (FORMATS §6 `consent`); `Remote` has no `Debug` on purpose, keep it so. Words of Git or of the remote are escaped (§7.5) and cut to 1,024 bytes.
- `--json` for both, as FORMATS §8.
- Yours to choose: module layout under `crates/cli/src/sync/`, names, the text layout.

## Files

May create or change: `crates/core/src/sync/**`, `crates/core/tests/sync/**`, `crates/cli/src/sync/**` (new), `crates/cli/src/share.rs`, `crates/cli/src/fetch.rs` (new), `crates/cli/src/{lib,parse,help,config}.rs` (the wiring and the three keys only), `crates/cli/tests/cli/{share,fetch}/**` and the test harness lines they need, `crates/host/src/code_commands.rs` (the three `config` forms), `crates/host/src/store_io/**` and `crates/core/src/plan/**` only where step 3 or 4 needs something they lack (say what and why in the report), `crates/host/src/fake.rs`.
Must not change: `crates/host/src/transport/**` and `crates/core/src/sync/transport/**` (report what you need; one exception, see acceptance 9), `crates/core/src/sync/{select,push,consent,sharing}.rs` beyond a bug with a failing test first, the drain, `docs/**` other than your report, anything of `sync` itself (M4-2c).

## Acceptance

1. `share origin ledger` in a scratch repository with a bare remote: prints both URLs, the level sentence, the three sentences about readers, writes the three keys and then the consent; a second run says `unchanged`. `share origin` afterwards changes nothing; after `git remote set-url` it renews. `share origin none` removes the consent and keeps `fetch`. `share origin` with nothing configured writes nothing and exits 0. A URL with a password is never printed with it, in text, `--json`, or an error.
2. A test kills `share` between the configuration and the consent (or drives the two steps apart): nothing is enabled (`standing` is not `Good`).
3. Each unfit remote of §5.5 (mirror, more than one push URL, a fetch mapping over `refs/register/`, `ext::`, `fd::`, no URL, empty URL, a hook name that cannot be turned off) and an unknown remote: status 2, the setting named, nothing written.
4. `fetch origin` with two clones and a bare remote (put a ledger on the remote with plain Git from the first clone's store in the test): the second clone's `show` then prints the first clone's link. The code repository of the second clone is byte for byte as before (refs, objects, `FETCH_HEAD`, configuration except `register.origin.fetch`).
5. The step-3 cases, each a test with the expected `fetched` value, status and `error` file: no ledger on the remote (done, status 0); unchanged; fast-forward; a ledger that does not descend from the trusted one (`replaced`: nothing merged, no ref moved); a ledger that is gone (`missing`); a new commit that removes or changes a record (`invalid`); a record that is not at the path of its hash; a record over the limits; a record of unknown format (merged, counted in `newerFormat`); a `trusted` file that is damaged; a `trusted` file that is lost while the store's ref is there.
6. A tombstone that arrives removes the local snapshot it names and `fetch` says how many (`removedHere`).
7. Crash gaps of step 4 (after the ref, after the merge, after `trusted`): the next `fetch` ends in the same state as an uninterrupted one.
8. The store's lock held by another process: `fetch` says `busy` for that remote, status 2, nothing written. A remote that cannot be reached: `unreachable`, no `error` file.
9. A branch on the remote called `refs/heads/refs/register/ledger` (ARCHITECTURE §5.5, "What a push did"): `fetch` is not confused by it. If `Seen` does not let a caller know that such a branch exists, add the smallest read-only accessor for it to `crates/core/src/sync/transport/listing.rs` (M4-2c names the branch in a message) and say so.
10. Decision function of step 3: a property test over its inputs (it never answers "merge" for a ledger that does not descend from a trusted one unless `accept` was asked).
11. `scripts/gate fast` passes; mutation check on the changed lines with no survivor you cannot explain; a hand trial with the built binary (two clones, one bare remote) whose output is in the report.

## Decided after this packet was written (DECISIONS D50)

ARCHITECTURE §5.5 and FORMATS §6, §8 changed on 2026-12-24; read them again rather than this list, which only says where to look. `fetch` and a `share` that sets a level make the store when there is none. `share`: the three sentences about readers have fixed words; without `--commits` the key stays; a consent renewed for other URLs keeps `trusted` and names `sync --restore`; one sentence when the push URL is spelled differently from the fetch URL. `fetch` without a name and with no remote enabled: status 0 and the two commands named. `fetched` is `unfit` only for a setting that stops the fetch (the two transports, the URL cases, the hook name); a mirror, several push URLs and the refspec are fetched as usual. With status 2 the document has `error` as well as each remote that was not done. The message for `missing` names the differing URLs as a possible cause.

The refusal of more than one push URL is not Transport's: `check_push` and its tests with two push URLs stay as they are (the configuration can change after the check, and Transport must still read each URL's result). It is a check of its own beside it, a pure function in `crates/core/src/sync/` that `share` asks here and `sync` asks in M4-2c.

The acceptance tester's tests for these commands are in your copy (`tests/e2e/tests/sharing.rs`, `tests/e2e/tests/transport.rs`, `tests/e2e/src/scene.rs`; packet M4-6a). Those that need only `share` and `fetch` must pass when you report; say which still fail and that each fails for want of `sync` alone. Do not change them: where one seems wrong, say so in the report with the place in the specification.

## Out of scope

`sync` and everything that sends (M4-2c), `--accept`/`--restore` as options (the function takes the parameter; the options are M4-2c's), signing (M4-3), `purge`/`scrub` on remotes (M4-4), transcripts on demand and `sync --after-push` (M4-5), `status` and `doctor` lines about remotes (M4-5), ssh and http(s) remotes.

Added on 2026-12-25: the architect's orders for rounds 4 to 7, after ARCHITECTURE §5.5 and §7.1 changed with the audits, allowed changes in `crates/host/src/transport/**`, `crates/core/src/sync/transport/**`, `crates/host/src/environment.rs`, `crates/cli/src/advice.rs` and `crates/cli/src/table.rs`, which the list above does not name or names as not to change (asked by the fourth audit).
