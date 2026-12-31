PACKET: M3-22
STATUS: partial
REQS: REQ-CAPTURE-009, REQ-STORE-007, REQ-NFR-004, REQ-PRIV-004

## What changed

- `host/src/files.rs` and Host implementations give each writer a separate temporary when locks are unavailable. Only old private temporaries are candidates for cleanup.
- `cli/src/drain/announce.rs` uses one directory per drain. A competing drain gives way. A resumed drain can publish state only by renaming a file out of its own directory. If another drain retired that directory while the first was asleep, the late write cannot replace the new state.
- The drain writes its state through that directory before removing the corresponding events. With locks it uses the ordinary path. Repair waits for the announcements it saw and takes over only on the terms of D94. No removal announces itself.

## Evidence

The historical trial in [MODEL-announce](MODEL-announce.md) lost an event in 22 of 60 pairs and ended at `stop` instead of `end` in all 20 sleep trials. These are the modeler's measurements.

The added regressions include `two_writers_that_find_no_locks_can_both_finish`, `two_hooks_and_two_pauses_at_once_lose_no_write` (200 pairs of each), `a_drain_that_was_taken_over_replaces_nothing`, `a_repair_waits_for_the_first_drain_before_putting_events_back` and `repair_removes_old_temporaries_of_drains_and_hooks`. The generated `drains_without_locks_in_any_order_lose_no_event` nests two or three drains at Host calls and cuts or ages a drain. Set `GITREGISTER_ANNOUNCE_CASES=100000` for the extended run.

### A sleeping writer on Linux

At `6c7da97`, the first drain started from a synthetic Claude Code
`Stop` event. The [trial driver](../kit/trials/drain-sleep.rs) held
it immediately before `git update-ref --stdin`. A `SessionEnd` event
then started a separate drain. Each round began with a fresh home
and repository, one queued event and one announcement.

| Second clock | While the first drain waited | After it resumed | Rounds |
|---|---|---|---:|
| 61 minutes ahead | `end`, no events or announcements | Same session bytes and inode, still `end` | 20/20 |
| Same clock | No state yet, two queued events, one announcement | `end`, no events or announcements | 20/20 |

The two drain process IDs differed every time. All 40 rounds ended
with one session ref. The first drain logged `drain-write` only after
a takeover. The stock binary with ordinary Linux locks also handled
a sequential `Stop` and `SessionEnd`, leaving no queued events or
`state/drains/` directory.

The driver uses the production `register_cli::run`, real Git and
`RealHost`. It delegates lock refusal to the suite's `unsupported`
helper, offsets the clock of one process and waits at the Git call.
This checks the protocol on a simulated lockless host. No machine
clock or filesystem setting changes.

Run the [paired trial](../kit/trials/drain-sleep.py) from the repository
root in the pinned shell. It builds the CLI offline and links the
driver against those same libraries in a temporary directory.

```sh
CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_PROFILE_DEV_DEBUG=0 \
  python3 -I docs/plan/kit/trials/drain-sleep.py
```

The copy of the trial committed in `f0fd940` passed both sets of
20 again against the `6c7da97` libraries.

### Concurrent writers and repair

The focused run on the same revision used a separate driver with the
crate's dev libraries and the unchanged test bodies. All twelve passed.
They included the eleven fixed cases in `drain::unlocked` and
`repair::beside::a_killed_drain_is_not_in_the_way_when_nothing_is_running`.
The two-hook test observed 400 queued events after 200 pairs and
both pauses completed in all 200 pairs. Repair waited for an active
drain, left a held one alone and took over a killed one when asked.
The ordinary lock case made no announcement. The fixed takeover
trace also passed 20 isolated repeats.

This command selects those cases with Cargo and leaves the generator
for its own run.

```sh
cargo test --locked --offline -p gitregister --test cli -- \
  drain::unlocked a_killed_drain_is_not_in_the_way_when_nothing_is_running \
  --skip drains_without_locks_in_any_order_lose_no_event
```

### Extended schedule trial

All 100,000 seeds from 0 through 99,999 passed on Linux in
518 min 47.642 s. The focused driver invoked the unchanged body of
`drains_without_locks_in_any_order_lose_no_event` with the dev
libraries used above. The [generator](../../../crates/cli/tests/cli/drain/unlocked/schedules.rs)
uses a simulated host. It interleaves two or three drains, including
interruption and expiry. After the last drain runs alone, the state
must equal the result of folding every event, and no event may still
be queued. Run that selection with Cargo using

```sh
GITREGISTER_ANNOUNCE_CASES=100000 cargo test --locked --offline \
  -p gitregister --test cli -- \
  --exact drain::unlocked::drains_without_locks_in_any_order_lose_no_event
```

## Not done / known gaps

The model assumes one answer about lock support for this register.
It does not cover a register shared by file systems that disagree on
that answer. The full mutation and gate checks remain open.

GATE-BLOCKED: the [integration checks](verification-integration.md)
record protocol configurations that timed out.

## Needs a decision

None.

## Out-of-scope observations

M2-9 joins repair to this protocol. M4-8 handles the separate rule for a removal without locks.
