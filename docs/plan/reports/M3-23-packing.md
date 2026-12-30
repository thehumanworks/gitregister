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

## Not done / known gaps

Integrated tests and the two growing-session trials with each Git are pending.

## Needs a decision

None.

## Out-of-scope observations

None.

GATE-BLOCKED: the [integration record](verification-integration.md) lists the model timeouts.
