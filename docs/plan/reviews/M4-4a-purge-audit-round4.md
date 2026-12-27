# Audit of M4-4a purge, round 4 (`436006b` against `dev` 54705a0), 2026-12-27

Read-only audit by a spec-auditor agent, its third look. Copy: `.work/accept-m44a`.

**FIX.** The purge itself keeps its promises in everything I ran. What stops it:

1. MAJOR: the join is red, two tests of `cli table`.
2. MAJOR: `repair --nothing-running` deletes the only copy of the store when the machine, not the pack, is at fault. New with this packet.
3. MAJOR, known (D80), but the premise for landing before M2-9 is wrong: `dev` does not have this fault. A decision for the architect.
4. MINOR: `sync --json` does not say that a waiting deletion was done.
5. MINOR: six correct lines that no test I ran holds.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-PRIV-002 | yes, in what I ran | yes, with the gaps of finding 5 | 104 `purge::` tests without `steps`, 13 of `steps`, 15 of host `store`, 21 of core `sync`, all green; by hand with both Gits |
| REQ-STORE-007 | no, for a pack without its index | no | findings 2 and 3 |
| REQ-SYNC-004, FORMATS 8 `sync` | text yes, JSON no | no | finding 4 |
| REQ-LEDGER-001 | yes, by reading | not looked at apart | a purge adds a tombstone |

## Findings

**1. MAJOR. The join does not hold.** `cargo test -p gitregister --test cli table`: 14 passed, 2 failed.
- `the_commands_are_listed_in_two_tiers` (`crates/cli/tests/cli/table.rs:224`): the expected group "Sharing" lacks `"purge"` after `"forge"`.
- `every_word_of_the_help_is_printed`: the packet shortened `ABOUT` in `crates/cli/src/help.rs:10`; `dev`'s test wants `dev`'s sentence.
- In a scratch copy I added `"purge"` and put `dev`'s sentence back: 16 of 16 pass, `every_help_fits_on_a_screen` too.

**2. MAJOR. A good pack goes when `index-pack` fails for any reason** (question 4). `crates/host/src/store_io/index.rs:85` makes every non-zero exit `Refused`, and `:42-50` then deletes the pack for `Others::Nobody`.
- Trial, both Gits: a store with one pack, its `.idx` lost, no loose objects, and a limit on the file size so that Git gets a write error. `repair` ends 2, keeps the pack and advises `repair --nothing-running`. That command says "removed 1 unindexed pack", and no pack is left: the ledger and both sessions are gone. Without the limit, plain `repair` makes the index and everything is back.
- When Git is ended by the signal instead, the pack stays (`Killed` is no refusal; Git 2.56.1 only).
- I simulated the disk with `ulimit -f`; I filled none.

**3. MAJOR, known. D80 is new with this packet** (question 3). See below.

**4. MINOR. `sync --json` is silent about a deletion that waited** (question 5). `purge` with the remote away, then `sync` (Git 2.56.1). The text says "deletion of codex:1: done". The JSON of the same run says `published: "nothing to send"`, `tombstones: 0`, `paths: []`, `refs: []`, although the run published the tombstone and deleted the ref. FORMATS 8 calls `records` what was sent and `refs` each session ref that is deleted. `crates/cli/src/sync/command.rs:152-163` keeps `removed.done.sent` out of `done.sent`; `Synced::waited` is printed as text only.

**5. MINOR. Correct lines without a test.** Table under question 1.

## The eleven questions

**1. The rules.** By reading, the seven rules of D70, D75, the three notes of D77 and D86 point 6 are in the code. I made 16 breaks of my own, none from the implementer's list: 9 caught, 7 not.

| Break | Rule | Result |
|---|---|---|
| a file of a newer version is overwritten | 1 | caught, 5 tests |
| the `at` of an earlier file is ignored | 1 | caught, 2 |
| refs that did not go are no failure | 2 | caught, 2 |
| objects that did not go are no failure | 2 | caught, 3 |
| `HEAD` is not named | 3 | caught, 2 |
| `core.commitGraph` on for the question | 3 | **not caught** |
| a session ref here is "nothing" (`taken.rs`) | 4 | **not caught**; perhaps no input shows it |
| a killed writer's draft is "nothing" (`taken.rs`) | 4 | **not caught** |
| an ordered file does not order the remote that is added (`taken.rs`) | 4 | **not caught** |
| a look that no longer counts is an end | 5, D75 | caught, 4 |
| the stamp is read after the look, not before | 5, D75 | **not caught** |
| the ref of a purged session is kept after a push | 6 | caught, 5 |
| no removal here after a late push | 6 | caught, 4 |
| `sync --restore` does not ask after its push | 6, D75 | **not caught**, also not by the 16 tests with `restore` in their name |
| `trusted` moves before the merge | 7 | caught, 1 |
| a copy that cannot be read "brings nothing" | D75, D77 | **not caught** |

- The two `taken.rs` conditions, the order and the stamp were also run together against `steps`: 13 of 13 pass. The commit graph and the unreadable copy were not run against `steps`, and none of the seven against the whole CLI suite or the end-to-end tests.
- The two that matter: the stamp (a push noted during the look would be forgotten) and the draft (its objects would stay and nothing would say so).
- None of my own breaks of rule 4 was caught. That rule 4 is held at all rests on the implementer's 4a to 4h, which I did not repeat.
- D77: note 1, `take_pushed` and step 4 share `Run::merge`; note 2, `records_that_the_own_sync_brought_name_their_remote` passes; note 3, giving up takes the remote out without a look (`purge/here.rs`).

**2. Changed expectations.** None is bent to fit the code. I read the diffs of `cut`, `failed`, `others`, `left`, `here`, `remotes`, `state` and `fetch::ended`; each follows the rule that the table names. The new bound of `fetch::ended` (280 calls) is wide against the 220 to 233 that the report counts. I did not compare every host test in the table.

**3. D80.** `dev` has no code that gives a pack an index: `index-pack` is there only as `--stdin` in `transport/fetch.rs:204`. STATUS says the same ("Not in the code on `dev`"). `dev` has the neighbouring fault, that every writer removes `gc.pid` (`leftovers.rs:30`).
- New places that give an index: `Store::tidy` and `tidy_undisturbed` (`repair`), and `remove_unreferenced` (`purge`, a tombstone that arrives, `sync` and `fetch` with an open file, a late sender).
- Also wider: `remove_unreferenced` removes `gc.pid` and at once runs a full `git gc --prune=now` (`unreferenced.rs:24-39`). ARCHITECTURE 5.6 says that this gc is refused while a person's gc lives.
- By D80 the index fault needs a person's `git gc` of the older Git at work in the store, and a pack without its index.
- The look alone does not help while writers remove `gc.pid`: the next command finds none. The two belong together. Either bring both forward, or land with the fault written down as new.
- By reading and from D80 only. The guard hook refused my race of a person's gc against `purge`, and I did not reword it.

**4. The pack.** New with this packet; `dev` never touches such a pack. Lost is everything that only that pack has, at worst the whole store. Smallest rule I would trust: a pack goes only when all that gitregister's refs reach is there without it (`git rev-list --objects` over our refs ends 0); otherwise it stays and is named. That covers a full disk and a damaged only copy, and reads no words of Git. Checked with both Gits: 0 for a whole store, 128 when the only pack has no index, 128 when one blob is missing. ARCHITECTURE 5.1 has to say it too.

**5. "sent: 1 transcript" beside "deletion: done".** Right in both forms. I crossed a `sync` with a purge of the same clone, both Gits: the remote did take the transcript, the text also says "transcripts of codex:1 on the remote: deleted", and the JSON has it in `transcripts` and as `deleted` in `refs`. ARCHITECTURE 5.6 asks only for the deletion. The JSON is wrong in the other case, finding 4.

**6. `steps.rs`.** 255 s as the only cargo run of mine, at a load of 24 to 28 from other work, so not alone on the machine. 253 s user and 399 s system time: starting Git processes bounds it, not our code.
- 13 tests: nine with 2 seeds of 5 steps each, one kill at every write in two passes, three crossings at every push and every fourth lock request.
- Three run for more than 60 s and set the end: the kill sweep and the two `sync` crossings.
- Proposal: in the fast gate the nine seeded tests as they are, the kill sweep at every third write, and lock requests at every twelfth; everything in `scripts/gate full`. `scripts/qa/test.sh` has no such switch today, and `#[ignore]` is forbidden, so it needs one, for example a variable that `full` sets. I did not try the smaller numbers.

**7. Without locks.** As ARCHITECTURE 5.1 says of today. `take_lock` (`place.rs:108`) gives `Unsupported`, `purge.rs` goes on, and nothing in `purge` or `sync/leaving.rs` reads or writes `state/drains/`; only a drain announces itself (`drain.rs`, `turn`). The sentence "until then" names `repair` and `purge`; a `sync` or `fetch` that does the removal does not announce itself either.

**8. What comes back.** Only `state/sessions/<id>`. Tried with a Claude Code session, both Gits: purge, then a longer transcript, `Stop`, `SessionEnd` and two drains. The file has provider, native ID, transcript path, working directory, times and phase; no content, no prompt, no path of an edited file. A second `purge` removes it. No test says this.

**9. Privacy.** Clean, both Gits. After the purge the marker and the name of an edited file are in no object of the store, no other file below `register/`, and nothing that a ref of the remote reaches. 17 commands, each with and without `--json`, printed neither. The remote's repository still has the unreferenced objects until its own gc, as 5.6 says. The test remote was a local bare repository.

**10. Scope.** Nothing without an entry: `purge` with `--dry-run` and `--give-up`, its JSON members, `purgingHere`. `status --json` gives only `{remote, purging}` for each remote; FORMATS 8 lists more, and the code says so. "`git register repair`" beside "`gitregister repair`" is `dev`'s style in `host`, which does not know the program's name; cosmetic. No new dependency, no change to a manifest, the flake, the scripts or `verification/`.

**11. Notes of round 2.** Closed: MAJOR 1 (ordinary writers leave the pack; findings 2 and 3 are what replaced it), MAJOR 2 (`a_session_that_a_purged_one_started_is_not_lost` passes), the four holes of D65 (`d65_1` to `d65_4` pass), MINOR 2 (`--no-deref`). MINOR 1: the errors of refs and objects are held now (two breaks above); the draft has a new line without a test; the crash files and the check of the drafts in `pushed.rs` I did not break again.

FORMATS 8 `purge` still says of `isRemoved` that "the content is still in this clone"; 5.6 and the code say that it is not known.

## Not verified

- The gate, the end-to-end package, the whole CLI suite, `cargo mutants`, Linux, a real file system without locks, a full disk.
- D80 and any race with a real `git gc`.
- The implementer's 52 breaks and hand trial; the model itself.
- The guard hook refused two commands: the race above, and a first privacy script that had a `git push` in it. The first was dropped. For the second I wrote another trial whose remote is a bare clone, so that no code is pushed. An earlier trial (finding 2) did push between two repositories of one `mktemp -d`.

Acceptance copy unchanged but for `target/`. Scripts and logs: `.work/_scratch/audit-m44a/r4/`; the breaks there are undone, the two lines of finding 1 are still in `tree/`.
