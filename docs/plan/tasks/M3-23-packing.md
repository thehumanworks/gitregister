# M3-23-packing: a drain packs everything, and only when it is worth it
Milestone: M3 (hardening of the drain)    Agent: implementer    Depends on: `M4-4a` with its point 10 (the question which loose files are no object, and `repack.packKeptObjects=true` in `Store::pack`), `M2-9` (the keys of the store's `config`, the index that a drain gives a pack, and what `Store::pack` prunes: two weeks with locks, nothing without)

## Goal
A drain can no longer delete the last whole copy of an object, and a store into which large sessions are captured stays small, without packing after every answer of an agent.

## Requirements
REQ-STORE-007 (what was reported is never lost), REQ-CAPTURE-008 and REQ-NFR-004 (no hook waits, the drain fails open), REQ-INST-006 (what a killed writer left is put in order).

## Model
`verification/models/store/Due.tla` (when a drain packs) and `verification/models/store/Store.tla` (what it does then). Decisions: D102, D96 points 7, 9 and 10. Each step that this packet builds is a step there:

| In the code | In the model |
|---|---|
| the drain asks whether the store is due | `Due`: `IsDue`, `Decides` |
| a command waits, the look fails, or the note cannot be written: nothing is packed | `Due`: `GivesWay`; `Store`: `SkipGc` |
| the note before, and the note after | `Due`: `Decides`, `NotesAgain` |
| the store is not due and lighter: the note is written | `Due`: `Decides` |
| the look or the note after the packing fails: the first note stands | `Due`: `IsKilledThen` |
| a note that is not there, or that cannot be read | `Due`: `LosesNote` |
| the note is not flushed to the disk | `Due`: `ReachesDisk`, `PowerCut` |
| the keys, where one is missing | `Store`: `WriteKeys` |
| an index for a pack that has none | `Store`: `GiveIndexes` |
| which loose files are no object, and their removal | `Store`: `AsksFiles`, `ClearsFiles`; `Due`: `Clears` |
| the one `git gc` | `Store`: `StartGc` to `GcEnds`, `GcFails`; `Due`: `GetsThrough`, `Fails` |
| empty files go with the other leftovers | `Store`: `Look`, `Remove` |
| `sync` and `fetch` remove leftovers before their `git fetch` | `Store`: `Look`, `Remove`, as "tidy" and "tidying" |

The property tests carry `NothingIsPackedForNothing`, `AsMuchAgainMakesItDue`, `AStoreThatGrowsIsPacked` (`Due`), and `ADrainCanPack`, `WhatIsNeededIsNeverDeleted`, `RefsNameWhatIsThere` and `ACommandFailsForAReason` (`Store`), each with `// model: <module>.<name>`. If the code needs a step that the model does not have, stop and say so.

## Design
ARCHITECTURE §5.1 "Leftovers" and "Packing", §4.5; FORMATS §6, `packed`.
1. **The rule, pure, in `core`** (`crates/core/src/drain/packed.rs`). *The weight* of a store in KiB, from four numbers of `git count-objects -v`: `size` + `size-pack` + 12 × `count` + 2,048 × `packs`. *The note*, a state file like `Tried` with the type `packed` and one number, `kib`; `packed` joins the types in `state.rs`, and what is said there of `Parsed::Newer` ("never written over") gets this one exception. *Two questions* about a note and a weight. Is the store due? When the weight is more than the note by more than 102,400, and by more than a quarter of the note. At exactly 102,400, and at exactly a quarter, it is not. Is it lighter? When the weight is less than the note. No numbers of Git's make a sum overflow: the weight stops at `MAX_INT` of the kernel (2^53 − 1), the largest integer of a canonical value, so the note can always be encoded.
2. **The look, in `host`** (`store_io/pack.rs`): `git count-objects -v` in the store, once, and from it `count`, `packs`, `size` and `size-pack`. A line that is missing or no number is an error. `Store::pack`, which asks for `count` today, uses the same function.
3. **`pack` in `crates/cli/src/drain.rs`**, called where it is called today: after a write, when nothing is left to do, once in a turn, not when a command waits, never in a drain that a command runs. In this order:
   - It looks (2). When that fails, it ends.
   - It reads the note. One that is not there is 0, and so is one that cannot be read, whatever the reason: damaged, empty, larger than such a file may be, of a newer version, no right to read it. That is no failure.
   - When the store is not due, it writes the note if the store is lighter, and ends.
   - When it is due, it writes the note. When that fails, it ends.
   - It does what belongs to packing: the keys, where one is missing (`M2-9`); an index for each pack that has none (`M2-9`); where there are locks, the loose files that are no object go, with the function of `M4-4a`, point 10; `Store::pack`. At the first of these that fails it goes to the next point. A pack that can get no index is such a failure.
   - It looks again and writes the note with the weight of then, whether the packing ended well or not, and whether the store is lighter or heavier now.
   Each failure, also one of the last point, is one line in the log with the operation `drain-pack`, as today, and changes nothing of how the drain ends. The note is written as `state/tried` is (`write_unsynced`): nobody waits for the disk, and in a register that was deleted meanwhile the host writes nothing. The arguments with `--auto` go.
4. **Empty files** (`store_io/leftovers.rs`): a file under `objects/<2 hex>/` with the name of a loose object and a size of 0 is a new kind of leftover, and `tidy` removes it before anything is written. It has a fixed name, so without locks it stays, and only `tidy_undisturbed` removes it. It is not one of the lock files for which a write without locks stops (`stays` in `tidy_and_find`).
5. **Before every `git fetch` into the store** the same `tidy` runs, under the lock (`crates/host/src/transport/fetch.rs`, which `sync` and `fetch` call). Today nothing tidies there. `transcript --fetch` (`M4-5a`) does the same. Whichever of the two packets lands second has that part and its test.
6. *Option, if the architect takes it:* `doctor` asks the rule of 1 and 2 in place of the number of files in `objects/17`. When the store is due it says "due to be packed; the next capture does it" and advises nothing. "packed well enough" stays.

The implementer's choice: names in the code, and how a test makes a store due. Three ways need no large store: 51 small packs; an answer to `git count-objects` in the test machine `Disturbed`; or, where the size itself is to be seen, one blob of 101 MiB that does not compress.

**The words.** `repair` and `doctor` count an empty file under "unfinished file", so nothing new is printed. The log keeps its one word, `drain-pack`.

## Files
May create or change: `crates/core/src/drain/{packed,state,mod}.rs`, `crates/core/tests/drain/{due,main,vectors}.rs`, `crates/host/src/store_io/{pack,leftovers,apply}.rs`, `crates/host/src/transport/fetch.rs`, `crates/host/tests/store/**`, `crates/cli/src/drain.rs`, `crates/cli/tests/cli/**`, with point 6 `crates/cli/src/doctor/{facts,checks}.rs`, and what `transcript --fetch` needs for point 5; `docs/plan/reports/M3-23-packing.md`.
Must not change: `Store::pack`'s arguments for Git, but for `pack.windowMemory` if the architect takes it; the order of the drain's other steps; how long anybody waits for `lock`.

## Tests that change
The first three are in `crates/cli/tests/cli/drain/leftovers.rs`, the last in `crates/cli/tests/cli/processes.rs`.

| Test | Why |
|---|---|
| `a_store_with_many_loose_objects_is_packed` | It plants 30 objects in `objects/17`, because Git takes that directory for the 256th part. Now all are counted. |
| `a_store_is_not_packed_while_a_command_waits` | The same helper, `plant_many`. |
| `a_failure_to_pack_is_logged_and_changes_nothing_else` | The drain starts no `gc` when the store is not due, so the store has to be due. |
| `a_drain_starts_the_same_for_any_register` | Its list `WRITTEN` has `gc`. A drain that writes and is not due starts `count-objects` in its place. |

With point 6 also the two tests of `crates/cli/tests/cli/doctor.rs` that are about `objects/17`.

## New tests, by name
All that start Git run with both Gits. Those with real Git and no other place are in the new file `crates/cli/tests/cli/drain/due.rs`.

*The generated runs* start no Git. The test has a store of its own, which is a weight. It does the drain's steps in the order of point 3 and asks the two questions of point 1. The runs have to reach notes on both sides of 400 MiB, where the quarter becomes the limit. In a script of such runs 200 of them, with 60 steps each, showed every part of the rule that was taken out.

The test keeps what the promises count as `Due.tla` does: by the steps, and never by what the code under test writes. (In a script that began the counts again whenever the note was written, three parts of the rule could go, and nothing failed.)

| The test keeps | What adds to it, or sets it | It begins again at |
|---|---|---|
| `came` | each capture, of a drain or of a command | (a) |
| `counted` | the same | (a), (b), (c) |
| `smaller` | somebody else makes the store lighter; a packing got through, and its drain is killed or cannot write before the second note; a power cut brings back a note that says more | (a), (b), (c) |
| `grown` | a `git gc` that makes the store heavier, whoever runs it | (a), (b), (d) |
| `lost` | the note is gone or cannot be read; a power cut brings back one that says less | (a), (b), (d) |

(a) A drain begins to pack. (b) That packing has ended, well or not, and the drain lives and can write. (c) A drain looks, the store is not due, and `smaller` is set. (d) A drain looks, and the store weighs less than the note. When the store weighs less than the note and the drain cannot write, that look counts for nothing.

- `NothingIsPackedForNothing`: when a drain begins to pack, `came` and `grown` together are more than the limit, or `lost` is set. The limit, here and below, is the one by the note that the drain has just read.
- `AsMuchAgainMakesItDue`: when a drain looks while `counted` is more than the limit and `smaller` is not set, the store is due.
- `AStoreThatGrowsIsPacked`: at the end of a run hooks go on and nothing more goes wrong. Then what waits is packed.

| Test | Where | What it holds |
|---|---|---|
| `a_store_is_due_by_what_it_weighs_more` | `crates/core/tests/drain/due.rs` | the edges: 102,400 and 102,401 more than a note of 0 and of 409,600; a quarter, and one more, of a note of 1,000,000; a lighter store; numbers of Git's near the largest `u64` |
| `small_files_weigh_more_than_their_size` | the same file | 6,400 loose objects of 4 KiB, or 50 packs of nothing, weigh 102,400; one more makes the store due |
| `a_drain_packs_again_only_when_as_much_has_come` | the same file, generated: captures, packings that fail, are killed or get through, that make the store lighter or heavier, a `repair` in between, a note that is lost, older or cannot be written, in any order | `NothingIsPackedForNothing` |
| `as_much_again_makes_the_store_due` | the same runs | `AsMuchAgainMakesItDue` |
| `a_store_that_grows_is_packed_at_last` | the same runs; at the end hooks go on | `AStoreThatGrowsIsPacked` |
| the vectors of `packed` | `crates/core/tests/drain/vectors.rs` | FORMATS §6 |
| `a_session_that_grows_is_packed_by_its_size` | `due.rs` with real Git | few objects, more than 100 MiB; and that a round of 100 objects, which makes a pack at once, counts with its size |
| `a_gc_that_fails_is_not_tried_after_the_next_answer` | the same | beside a needed object that is gone: one try, one line in the log, none after the next capture, and a second try when as much has come again |
| `what_a_packing_leaves_does_not_make_the_store_due` | the same, the older Git | after a packing that leaves more than the limit loose, the next drain packs nothing. The same after one that makes the store heavier by more than the limit, because a newer Git had packed it before (the note after the packing is written then too) |
| `what_comes_after_a_repair_counts` | the same | `repair` makes the store smaller; from the next drain on as much as the limit makes it due |
| `nothing_is_packed_when_the_note_cannot_be_written` | the same | no `gc`, no key written, one line in the log |
| `a_note_that_cannot_be_read_counts_as_none` | the same | damaged, empty, too large, of a newer version: a store over the limit is packed once, the note is right and of version 1 afterwards, and the next drain packs nothing |
| `a_drain_that_is_not_due_only_looks` | the same | one `git count-objects`, no `gc`, nothing written |
| `a_drain_that_packs_keeps_the_last_whole_copy` | the same | `WhatIsNeededIsNeverDeleted`, `RefsNameWhatIsThere`: a damaged copy in a pack, a whole loose one |
| `a_drain_that_packs_removes_what_is_no_object` | the same | the second part of `ADrainCanPack` |
| `a_kept_pack_costs_no_whole_copy`, its half for a drain | `crates/cli/tests/cli/repair.rs` | `WhatIsNeededIsNeverDeleted` |
| `a_write_over_an_empty_file_can_be_read` | `crates/host/tests/store/leftovers.rs`, and once for each program in `crates/cli/tests/cli/`: `import`, `link`, a hook's drain, the drain of `repair`, `purge` | `RefsNameWhatIsThere`: the empty file has the name of the blob, the tree or the commit that is written next |
| `a_fetch_beside_an_empty_file_gets_through` | `crates/cli/tests/cli/fetch/`, `sync/`, and for `transcript --fetch` where that is there (point 5) | `ACommandFailsForAReason` |
| `an_empty_file_waits_for_the_word_without_locks` | `crates/host/tests/store/leftovers.rs` | it stays for every other writer, and that writer goes on |
| `no_kill_makes_a_later_command_fail` | `crates/cli/tests/cli/interrupted.rs` | `ACommandFailsForAReason`: a command killed at each step, then each command once |

## Acceptance
1. The tests above, those with Git with both Gits; each is red with its part taken out.
2. By hand, with the built binary and each Git: ten captures of a growing 30 MiB session. The report says how large the store was after each, how often a drain packed, for how long, and what `state/packed` said.
3. The same with the last copy of a needed object cut in half after the second capture: one line `drain-pack` in the log for each 100 MiB that come, and no `gc` in between.
4. A drain that finds nothing to write starts no Git for all this, and one that writes and is not due starts as many as before (`git count-objects` takes the place of `git gc --auto`).
5. `scripts/gate fast` passes.

## Out of scope
How long one packing takes, and what a command does that meets one: it gives up after 10 seconds, as beside anybody who has `lock` (D102, point 8). An event that comes meanwhile waits for the drain to look again, as today. Two weeks for a Git without `gc.cruftPacks`. A damaged file that is not empty under the name of what is written next (M7-5, item 124).
