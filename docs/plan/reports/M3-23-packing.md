PACKET: M3-23-packing
STATUS: partial
REQS: REQ-STORE-007, REQ-CAPTURE-008, REQ-NFR-004, REQ-INST-006, REQ-INST-003

## What changed

- `crates/core/src/drain/{packed,mod,state}.rs` defines the weight in KiB and the canonical note. The input saturates at the kernel limit and both comparisons are strict.
- `crates/host/src/store_io/pack.rs` reads the four counts together. `crates/cli/src/drain.rs` records the first weight before preparation and the last after any outcome, and adjusts for a lighter store. It calls the same packing code as repair. D85 applies to both writes when locks are unsupported.
- `crates/host/src/store_io/{leftovers,loose}.rs` recognizes an empty loose object by its exact name and length. A person who says nothing is running authorizes its removal without locks in step 3, before giving packs their indexes (Store.tla, Look and Remove). D96 point 7 covers the other files in step 5. `crates/host/src/transport/fetch.rs` tidies before both attempts and refuses to fetch on a filesystem without locks when a Git lock under refs/register stays (D94).
- `crates/cli/src/doctor/{facts,checks}.rs` uses the same rule as a drain. Doctor and `repair/leftovers.rs` count the empty files as unfinished.
- `verification/models/README.md` maps the model promises. The generated tests in `crates/core/tests/drain/due.rs` count the steps of Due.tla separately from the note. The CLI tests in `crates/cli/tests/cli/drain/due.rs` give a real Git stated counts through Disturbed when crossing a limit. The host tests include the new config lock from M2-9. The old process and leftover tests now distinguish a look from a packing.

## Evidence

- Gate blocked. See the [integration record](verification-integration.md#protocol-checks-req-ver-007).
- tests added: `a_store_is_due_by_what_it_weighs_more`, `small_files_weigh_more_than_their_size`, `a_drain_packs_again_only_when_as_much_has_come`, `as_much_again_makes_the_store_due`, `a_store_that_grows_is_packed_at_last`, `the_weight_of_the_store_has_one_encoding`, `a_session_that_grows_is_packed_by_its_size`, `a_gc_that_fails_is_not_tried_after_the_next_answer`, `what_a_packing_leaves_does_not_make_the_store_due`, `what_comes_after_a_repair_counts`, `nothing_is_packed_when_the_note_cannot_be_written`, `a_note_that_cannot_be_read_counts_as_none`, `a_drain_that_is_not_due_only_looks`, `a_drain_that_packs_keeps_the_last_whole_copy`, `a_drain_that_packs_removes_what_is_no_object`, `a_failed_look_leaves_the_last_good_note`, the drain half of `a_kept_pack_costs_no_whole_copy`, `a_write_over_an_empty_file_can_be_read`, `a_fetch_beside_an_empty_file_gets_through`, `an_empty_file_waits_for_the_word_without_locks`, `no_kill_makes_a_later_command_fail` and `the_store_is_due_when_the_next_drain_will_pack`.
- The [focused regression tests](verification-integration.md#packing-and-command-counts)
  caught both changes to their inputs. Full mutation coverage remains open.
- verification (V packets): existing models, unchanged.

## Ten captures of a growing session

The [trial](../kit/trials/drain-packing.py) drives the built binary's
Claude Code Stop hook in a new temporary repository. The first
transcript has 30 MiB of synthetic text. Each of the next nine turns
appends about 160 KiB. The script waits for the detached drain to give
up the store lock after measuring the store, checks the session ref
and transcript size, and compares the new note with D102's rule.

The second run cuts the only loose copy of another synthetic session's
transcript in half after turn two. The session must remain referenced.
Each packing attempt must fail and write one `drain-pack` line. There
must be no attempt between threshold crossings. Both runs forward
Git commands to the Git on `PATH`. Only the temporary repository is
changed. Run from the repository root in the pinned shell.

```sh
binary="$PWD/target/release/gitregister"
trial=docs/plan/kit/trials/drain-packing.py
for git_dir in "$(dirname "$(command -v git)")" "$(dirname "$GITREGISTER_OLD_GIT")"
do
    PATH="$git_dir:$PATH" python3 -I "$trial" "$binary"
    PATH="$git_dir:$PATH" python3 -I "$trial" "$binary" --damage
done
```

`store_KiB` is the size on disk from `du -sk`. The next two columns
are the D102 weights before and after the packing decision. A zero
note includes a note that has never been written. The time is the
elapsed time of Git's `gc` in seconds. The last column counts log
lines since the trial began.

The first trial of the driver used `7b852c5` and the earlier installed
release binary from `2d1ddc2` on Git 2.56.1. In the damaged store, turns
4 and 8 reached weights of 122,668 and 247,604 KiB. Each attempted
one `gc`, with exit 128 and a single new log line. No other turn tried
to pack. All ten session updates arrived. The final store used 309,884
KiB and the note still said 247,604 KiB. The driver writes compact JSON
so that capture's whitespace removal cannot bring a 30 MiB input below
the intended size.

### Both Git versions on the installed release

The four runs on 30 December used the driver at `7b852c5` and the
[installed release](verification-integration.md#installed-release-binaries)
from `b26d14d`. Each cell gives the store size on disk followed by
the weight saved in `state/packed`, both in KiB. “Cut” refers to the
other session's damaged object, introduced just after turn two.

| Turn | 2.56.1 intact | 2.56.1 cut | 2.34.8 intact | 2.34.8 cut |
|---:|---:|---:|---:|---:|
| 1 | 30,464 / 0 | 30,460 / 0 | 23,532 / 0 | 23,532 / 0 |
| 2 | 60,892 / 0 | 60,888 / 0 | 46,996 / 0 | 47,000 / 0 |
| 3 | 91,484 / 0 | 91,464 / 0 | 70,576 / 0 | 70,572 / 0 |
| 4 | 44,728 / 48,744 | 122,188 / 122,668 | 94,276 / 0 | 94,276 / 0 |
| 5 | 75,656 / 48,744 | 153,104 / 122,668 | 116,996 / 119,176 | 118,076 / 118,660 |
| 6 | 106,704 / 48,744 | 184,160 / 122,668 | 140,952 / 119,176 | 142,040 / 118,660 |
| 7 | 137,912 / 48,744 | 215,372 / 122,668 | 165,016 / 119,176 | 166,100 / 118,660 |
| 8 | 45,880 / 49,897 | 246,712 / 247,604 | 189,204 / 119,176 | 190,264 / 118,660 |
| 9 | 77,428 / 49,897 | 278,232 / 247,604 | 213,508 / 119,176 | 214,552 / 118,660 |
| 10 | 109,120 / 49,897 | 309,904 / 247,604 | 237,668 / 240,114 | 238,948 / 240,096 |

The following table lists every `git gc`. “Before” and “after”
are the weights from `count-objects -v` in KiB. The elapsed times
include contention on this machine.

| Git | Object | Turn | Before | After | Seconds | Exit |
|---|---|---:|---:|---:|---:|---:|
| 2.56.1 | Intact | 4 | 122,676 | 48,744 | 236.092 | 0 |
| 2.56.1 | Intact | 8 | 173,680 | 49,897 | 320.547 | 0 |
| 2.56.1 | Cut | 4 | 122,668 | 122,668 | 0.887 | 128 |
| 2.56.1 | Cut | 8 | 247,604 | 247,604 | 1.259 | 128 |
| 2.34.8 | Intact | 5 | 118,664 | 119,176 | 77.594 | 0 |
| 2.34.8 | Intact | 10 | 240,608 | 240,114 | 113.929 | 0 |
| 2.34.8 | Cut | 5 | 118,660 | 118,660 | 0.616 | 128 |
| 2.34.8 | Cut | 10 | 240,096 | 240,096 | 0.748 | 128 |

All 40 captures advanced the growing session's ref and retained the
other session's ref. No failed event remained. Both intact stores
passed `git fsck --full --no-dangling`. The damaged stores each
logged one `drain-pack` error on each attempt. There were no calls
to `gc` between threshold crossings and no additional errors.

Git 2.34.8 first crossed the threshold on turn five and retained
237,668 KiB after its second successful packing. Success does not
imply an immediate fall in the occupied space. D102 uses the observed
weight after the attempt to decide when to try again.

## Not done / known gaps

The integrated test runs and the full mutation inventory are separate
from these four command trials. The fast gate remains open.

## Needs a decision

None.

## Out-of-scope observations

None.

GATE-BLOCKED: the [integration record](verification-integration.md) lists the model timeouts.
