PACKET: M5-1-reading-core
STATUS: done
REQS: REQ-LINEAGE-002, REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-FORGE-003, REQ-LINK-004 (also named by tests: REQ-LINK-009, REQ-NFR-007)

## What changed
- `crates/core/src/message.rs` (new): `read` gives `Said {sessions, names_more, co_authors}`; `KNOWN_AGENTS`, `is_agent`, `MAX_NAMED`.
- `crates/core/src/query.rs`: `named_sessions` gives `NamedSession {key, has_entry}`.
- `crates/core/src/resolve.rs` (new): `resolve(ledger, commit, said, Statement, at)` gives a `Resolution` (named, candidates, from, has_itself, written with records, left_out with reasons, may_be_incomplete). `Statement` is either the message with candidates or a range, so `--accept-candidates` with `--from` cannot be expressed.
- `crates/core/src/check.rs` (new): `linked`, `transcripts`, `signed`, `outcome`, and `linked_sessions` (whose transcripts the shell must collect). What was not read is one private enum, `Unread`; each policy has a match over it without a wildcard, and the inputs are taken apart field by field, so a new field or kind does not compile until each policy has decided.
- `crates/core/src/trailer.rs`: `NAME` and `is_line_feed` are visible in the crate. No change of behaviour.
- `crates/core/src/lib.rs`: the three modules.
- `crates/core/tests/{message,resolve,check}.rs` (new), `crates/core/tests/query.rs` (three tests more).

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, no test failed). Only this report was added afterwards; the hand-made breaks below were undone and compared byte for byte.
- tests added: 8 in `message.rs`, 10 in `resolve.rs`, 12 in `check.rs`, 3 in `query.rs`.
- mutation check, `scripts/qa/mutants.sh`, no survivor and no timeout in the results counted:

| File | Mutants | Caught | Do not compile | Missed |
|---|---|---|---|---|
| `message.rs` | 21 | 19 | 2 | 0 |
| `resolve.rs` | 21 | 17 | 4 | 0 |
| `check.rs` | 74 | 49 | 25 | 0 |
| `query.rs` | 45 | 31 | 14 | 0 |

  Three things about these runs. They ran only the tests of the changed files, which is stricter than the whole suite. The first run ended nine mutants of `query.rs` by its limit of 24 s on the busy machine; I ran that file again with 400 s, and the table has the second run. I stopped both runs by hand once the files in the table were complete, so the script never printed its own closing line; the numbers are from its result files. `trailer.rs` was not finished (7 of 41, all caught).
- mutation check by hand: cargo-mutants does not change the tables that say what an unread thing means, so I broke 12 rules one at a time. Each was caught. For example `linked_effect`, `Unread::Queue => Effect::None`: `linked_by_what_is_there_and_what_was_not_read` fails. `obstacle`, `pair.voids() > 0` to `pair.withdrawn()`: `nothing_is_written_for_a_pair_that_was_withdrawn` fails.
- verification (V packets): does not apply.

## Not done / known gaps
- Tests were written before the code of each module, but I ran them for the first time together with it. That they can fail is shown by the breaks above, not by a red run before the code.
- `check.rs` has 664 lines, above the 400 of the skill. The packet lists this one file; a directory `check/` was not mine to add.
- `scripts/gate full`, the e2e package and Kani were not run.
- The linear time of `read` is tested by eleven hostile messages of 10 MiB that would not end in a quadratic reader, not by a measured bound.

## Needs a decision
Nothing stops this packet. Points 1 to 3 should be settled before M5-4 and M5-5. For each I took the reading named and recommend it.

1. **A range that holds the commit itself, when that commit has no session.** FORMATS §8 gives every item of `leftOut` a `session`, and a squash made without hooks has none, so the document cannot say `is the commit itself`. M5-4 acceptance 3 is this case. `Resolution::has_itself` carries the fact, so the text form can say it. For `--json`, FORMATS needs `session` optional there, or a key of its own.
2. **`transcripts`: a session linked only through commits with a newer-format record or unread links.** D54 point 2 says that purged, scrubbed and damaged stay violations; it also says that an unknown record can withdraw a link and that a violation is said only of what is certain. I took the second: such a session gives no violation, and the commit's own item says why (status 2). One other commit of the range that was read whole and links the session makes it a violation again.
3. **`transcripts`: a queue that was not read, with every known transcript good.** The table of §5.7 makes it matter only for `never captured`, so the policy holds. The general sentence ("what something unread could change") could be read against it, because a waiting event can link another session. I followed the table.

Smaller choices between two readings:

4. `resolve --write` records `trailer` for every session the message names, also one that a hook linked already ("for each session a commit's message names"; other evidence is a new observation). `named` leaves that session out, so a document can have it in `written` and not in `named`.
5. Where several reasons hold, the order is `is the commit itself`, `withdrawn`, `already recorded`, then `candidate not accepted` or `not stated`. So the last two are said only where another command line would record it.
6. `candidates` and `from` list an origin's sessions as they are, also those whose pair with the commit is withdrawn; `leftOut` says so. The document's `from` lists the commit itself when it has sessions.
7. `linked` with an unread queue and a pair that was withdrawn: not checked, as the table says ("the commit lacks the link"), although an event cannot undo a withdrawal.
8. A named session without a link is always `no link to the named session`, also when the commit has no link at all, because that reason names the `resolve` command. `no link` is for an address.
9. A newer-format record about a session makes its transcript not checked, whatever its state, except purged: a purge is for good.
10. A `Co-authored-by` line that is not UTF-8 is not read ("a line that is not UTF-8 is not the line looked for"), so a Latin-1 name beside an agent's address gives no mark. A line without a name before the address is read.
11. `signed` counts a commit once for each remote that has it. A remote whose history is given empty is `no remote ledger`.

## Out-of-scope observations
- `check.rs` could be split into inputs and words on one side and the three policies on the other, when a packet lists the directory.
- "Fixed sentences" of what a policy does not establish: ARCHITECTURE §5.7 has them inside running text. I made five sentences of it, in `Policy::does_not_establish`; if the acceptance tests compare them whole, FORMATS should have them word for word.

# Round 2

After the audit and DECISIONS D58. Where this section differs from the one above (the file list, questions 1 to 4, the line about `check.rs`), this one counts.

## What changed
1. `transcripts` never holds over an unread queue: one item `queue not read` for the range. A session that counts as never captured has its own item `queue not read` beside it, because the item names the session. Purged, scrubbed, damaged and `no remote has it` stay violations.
2. `LeftOut::session` is optional. It is `None` in one case: the range has the commit itself, and that has no session. The item then has that commit as origin, comes last in `left_out`, and is there once. `Resolution::has_itself` is gone. `Written` and `LeftOut` now hold `session`, `evidence` and `origin` directly.
3. A session linked only through a commit that was not read whole is not judged. `a_purged_session_is_judged_through_a_commit_that_was_read_whole` pins both halves, for a newer-format record and for unread links, in both orders of the commits.
4. New reason `already linked`: a pair with a link that counts and is not `derived` gets no observation. Tested for `agent`, `assisted`, `rewritten` and `manual`, in the three ways of `resolve`.
5. The order of the reasons is that of FORMATS §8, and `Reason` lists them in it.
6. `RemoteLedger::history` is `Whole(commits)` or `NotRead`. There is no value for a part of a history, so a part cannot be judged. `NotRead` gives `history not read` for that remote.
7. `KnownAgent` is gone, because nothing reads the name. `KNOWN_AGENTS` is the three addresses.
8. `check.rs` is now the directory `crates/core/src/check/`: `input.rs`, `verdict.rs`, `unread.rs`, `linked.rs`, `transcripts.rs`, `signed.rs`. The longest file has 269 lines.
9. `message::read` is tested with 10 MiB of distinct co-author addresses, in falling order.

**How the shell tells "no ledger" from "empty" (for M5-5).** The list `remotes` has a remote exactly when the store has the ref `refs/register/remotes/<remote>/ledger`. A remote without that ref is left out, and an empty list is what gives `no remote ledger`. A ref names a commit, so the history of a listed remote has one commit at least. `Whole` with an empty list therefore contradicts itself; it gives `history not read`, not `no remote ledger`, and never holds. The shell passes `NotRead` whenever Git failed or the list was cut.

**The five sentences**, word for word as in `Policy::does_not_establish`. The tests compare them whole.

- `linked`:
  - "`linked` does not see an agent's commit that carries no mark."
  - "A link says that a session was recorded with a commit, not that the session wrote its changes."
- `transcripts`:
  - "`transcripts` does not compare a transcript with what the agent did."
- `signed`:
  - "`signed` says who published the ledger, not that its records are true."
  - "`signed` does not cover a link that is not published yet."

## Evidence
- red first: the tests for rules 1 and 4 failed against the code of round 1 before I changed it. The tests for the new types could not compile before.
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, on the final files; only this section was completed afterwards). The run before it failed in one test under load, named below; I changed nothing between the two.
- tests: `message.rs` 8, `resolve.rs` 11, `check.rs` 16, `query.rs` 18 (3 of them of this packet).
- mutation check, `scripts/qa/mutants.sh` with a limit of 400 s and the tests of `message`, `resolve` and `check`, run to its end:

| Files | Mutants | Caught | Do not compile | Missed |
|---|---|---|---|---|
| `check/*.rs` | 77 | 52 | 25 | 0 |
| `resolve.rs` | 25 | 21 | 4 | 0 |
| `message.rs` | 21 | 19 | 2 | 0 |

  The run itself missed one, `resolve.rs:164:66: replace == with != in resolve`: no test had a range where the commit itself has no session and another commit has one. I added that case and ran this mutant again: caught. The table counts it so. `query.rs` and `trailer.rs` did not change in this round.
- hand breaks, 12 of 12 caught. For rule 1: the queue only supplies, only adds, or unsettles. For rule 3: an unread commit unsettles nothing. For rule 4: no such rule, `derived` counts too, only `agent` counts. For rule 6: a history that was not read is passed over, an empty one holds, the reason is `no remote ledger`. Two more are for the item without a session. For example, `Effect::MayAddOrSupply` to `Effect::MaySupply` in `transcripts.rs` makes `transcripts_never_holds_over_an_unread_queue` fail.

## Not done / known gaps
- `scripts/gate full`, the e2e package and Kani were not run.
- My copy has the specification from before D58, so the traceability step ran against the older text. The IDs that the tests name are in both.

## Needs a decision
none

## Out-of-scope observations
- `hook::git::a_push_of_many_refs_succeeds` (`crates/cli/tests/cli/hook/mod.rs:105`) asserts that an event is less than 600 seconds old. It failed once here in a gate run in which the CLI tests took 1,750 s on the loaded machine. Alone it passed in 70 s, and the next whole gate passed. No code outside `core` uses what this packet adds. I did not change it.

# Round 3

After the audit of round 2. Where this section differs from those above (the sentence about `signed`, `MAX_NAMED`), this one counts.

## What changed
1. **Cost of `resolve`, links.** `resolve.rs` makes one value per pair (`Recorded`: withdrawn, linked by a hook or a person, or the set of origins with the tags of their `derived` evidence). Each observation is one lookup in it.
2. **Cost of `resolve`, unknown classes.** `ledger/mod.rs`: a `Ledger` now holds the set of commits and sessions that a record of unknown format is about. It is built once, when the ledger is read or merged. `has_unknown_format_of_commit` and `has_unknown_format_of_session` answer from it and say the same as before. I took the lookup and not a query for a set of commits, because `resolve` and `commit_sessions` are called once for each commit: a walk per call would still be one for each commit of `resolve <range>`, `show` and `log`. No public function was added.
3. **Co-author lines** are read as bytes. A name that is not UTF-8 no longer hides the address. An address that is not UTF-8 is that of no agent and is not returned. The rule for named sessions is the same as before.
4. **The first sentence of `signed`** is now "`signed` is about the signatures on the commits of the published ledger, which Git judges with the keys this user trusts; it does not say that a record is true." The other four are unchanged.
5. **The order of reasons**: `the_commit_itself_comes_before_a_withdrawal`.
6. **Visibility.** No later M5 packet names a use for `Item::new` or `message::MAX_NAMED`. `Item::new` is visible inside `check` only, `MAX_NAMED` is private.

## Time of `resolve`, old and new
One call each on the loaded machine, in the test profile (optimized):

| Case | Round 2 | Now |
|---|---|---|
| `--from` over 20,000 commits of one session, second time | 0.67 s | not measured at this size |
| The same over 200,000 commits | 88 s | 1.7 s |
| `--from` over 20,000 commits, ledger with 20,000 unknown classes | 218 s | 0.017 s |

For the first case 20,000 commits do not tell old from new, so the test has 200,000. Both tests allow 30 s. That is a time and proves nothing about growth; a comment at the bound says so.

## Evidence
- red first: the class test failed against the round 2 code after 218 s, the link test after 88 s.
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, on the final files). The run before it failed in one host test under load, named below; I changed nothing between the two.
- tests added: 3 in `tests/resolve.rs`, 1 in `tests/message.rs`, 1 in `src/ledger/tests.rs` (the set survives an insert and a merge).
- mutation check, `scripts/qa/mutants.sh` with a limit of 400 s:

| File | Mutants | Caught | Do not compile | Missed |
|---|---|---|---|---|
| `resolve.rs` | 24 | 19 | 5 | 0 |
| `message.rs` | 22 | 20 | 2 | 0 |
| `ledger/mod.rs` | 41 | 28 | 13 | 0 |

  The run had the library's own tests and those of `resolve`, `message`, `query`, `ledger` and `ledger_properties`. It missed one, `replace Ledger::is_empty -> bool with true`, in a function that I did not change. With all tests of the crate it is caught, and the table counts it so. In `check/verdict.rs` only a sentence and a visibility changed; I did not run its mutants again.
- hand breaks, 7 of 7 caught: the set is lost in a merge, holds the class for the key, or holds known records too; `withdrawn` comes before `is the commit itself`; the origin does not matter; the evidence does not matter; a co-author line must be UTF-8.

## Not done / known gaps
- `scripts/gate full`, the e2e package and Kani were not run.
- My copy has the older specification, so the traceability step ran against that.

## Needs a decision
none

## Out-of-scope observations
- `killed::a_git_that_lost_its_writer_keeps_the_lock_until_it_ends` (`crates/host/tests/store/main.rs:112`) waited its 120 s for a lock and failed in one gate run on the loaded machine. Alone it passed in 30 s, and the next whole gate passed. I did not change it.
