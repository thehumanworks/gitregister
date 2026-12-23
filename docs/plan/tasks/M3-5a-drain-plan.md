# M3-5a-drain-plan: what the drain decides, as functions of values

Milestone: M3    Agent: implementer    Depends on: M3-1-link-decision, M3-4 part a (`core::event`, `core::marker`), M3-2-adapter-claude (the `Facts` of a transcript).

## Goal

`core::drain`: every decision the drain makes, as pure functions from values to values, so that the two packets that follow (M3-5b sessions, M3-5c commits) only read files, run Git and write what these functions say. After this packet a test can state a queue of events, the local state and what the transcripts hold, and read off what would be captured, linked, kept, deleted and logged, without a repository.

## Requirements

- REQ-CAPTURE-009 (work happens after the hook, and again before a query), REQ-CAPTURE-008 (a failed event is kept, then set aside; nothing is lost), REQ-LINK-008 (one link decision for hook, session end and scan), REQ-LINEAGE-001 (the part "an event of a commit that no longer exists is dropped"), REQ-NFR-004 (processing a commit under 1 s: this packet makes that possible by saying what need not be read again).
- ARCHITECTURE §5.1 (all of it), §5.2 (the list "What the table leaves open", above all "Decided again"), §5.3 ("A session that only a marker names", sub-sessions), §4.5 (state files). FORMATS §6 (events; the state files `sessions`, `facts`, `tried`, which this packet implements).

## Work

### 1. The queue (`drain::queue`)

From the listing of `events/` (names, and for each the bytes or the fact that it could not be read) to a batch:

- A name that is not an event name, bytes that do not decode, and a file that could not be read are *damaged*: to be moved to `events/failed/`.
- An event of a newer version is *left*: not read, not moved, not counted as a failure; an older build never destroys what a newer one queued.
- The rest in the order of FORMATS §6: `session` events, then `commit`, then `rewrite`, each by name. `pushed` events are not the drain's and are left.
- At most 10,000 events make one batch; the rest wait for the next round, oldest first. The result says whether more wait.

### 2. Sessions (`drain::sessions`)

- Folding `session` events into the state `sessions/<session id>` (FORMATS §6): a function from the state as it is (or none) and the session's events of the batch to the new state. Events of one session are applied by `at`, then by name. A `start` after an `end` opens the session again. The result is the same for any order in which two drains see the events of a session, as long as each sees them once; a property test says so, and one says that applying a batch twice changes nothing.
- Which sessions to capture: those with an event of phase `stop` or `end` in the batch. While `paused` holds, none.
- What a session's event is *settled* by (it may be deleted): for `start`, the state is written; for `stop` and `end`, the state is written and the capture's result is one of: stored (entry in the ledger and snapshot in the session tree), unchanged, purged, or refused for a reason that another try cannot change (too large, breaks a limit of FORMATS §5, not a transcript of this session, excluded). A transcript that is missing or unreadable, and a Git error, are failures (section 5).

### 3. The facts kept for linking (`drain::facts`)

The link decision needs, for each session, its parent, its first and last time, its edits and its shell calls. Reading a 30 MiB transcript again at every commit would break the one second of REQ-NFR-004, so the drain keeps exactly that in `facts/<session id>` (FORMATS §6), next to `captured/<session id>` and valid under the same rule (same path, size and modification time).

- The type of the state value, its canonical encoding and decoder, and the function from an adapter's `Facts` to it, with the limits of FORMATS §6 (a limit reached sets `partial`).
- The value holds no text of the transcript other than paths and hex words (`core::link::HexWords` from M3-2: sorted, distinct, lower case, 7 to 64 digits): a command is kept as one bit (it names a Git command that commits, by the rule of §5.2). It is made from the facts of the stored, redacted transcript (`core::capture` already reads them from there), never from the file as the agent wrote it. Change the input types of `core::link` so that a `link::Session` can be built from this value alone, and move nothing else of the rule; its tests keep saying what they say.
- A function from this value to the `link::Session`.

### 4. Commits (`drain::commits`)

- **Waiting.** A `commit` event of a worktree in which a rebase, a cherry-pick sequence or `git am` is under way is left for a later round (the caller says whether one is; this function only uses the answer). An event whose commit is no longer reachable from `HEAD` of any worktree or from any ref is settled without a link.
- **Candidates.** From a `commit` event, the session states and the worktrees of the repository to the sessions whose facts the caller must load: every session with a directory inside this worktree (the innermost worktree decides, as in §5.2) whose last event is not older than 30 days before the commit, at most 64, the latest first; and the session a marker names. For a named session without a state the result asks the caller to look for its file (§5.3); when it is not found the decision goes on without it.
- **Sub-sessions.** The sessions given to the link decision are the candidates and every sub-session the caller found for them; this function takes them as given and checks the limits of §5.3 (1,000 for a session, 16 levels), counting what is over.
- **The decision.** `core::link::decide` on the commit's data (which the caller reads from Git: the changed paths, and for each the time of the previous commit that changed it; ask only for paths that some loaded session edited, and say which), then:
  - a `tool-commit` that rests on the words of the command alone is not recorded while another candidate that is open (not `ended`) has facts whose last time is before the commit (§5.2 "Decided again");
  - the link records to add are those of the decision that the ledger does not already have for that commit and session with the same kind and evidence.
- **Settled.** A `commit` event is deleted when its records are in the ledger (or there are none to write) and no candidate that is open has facts that stop before the commit, or when the event is older than one day. Until then it stays and is decided again in a round in which a capture of one of those sessions made a new snapshot; in other rounds it is skipped without reading anything.

### 5. Failures (`drain::tried`)

The state `tried` (FORMATS §6) and its rule: an event whose handling failed is counted; at the third failure it is to be moved to `events/failed/`; entries of events that are gone are dropped. Each failure gives one log line of the fixed form (§4.5): operation, kind from the closed set, numbers, IDs; the function returns the line's parts as a value, and the type has no place for text.

### 6. One round as a value (`drain::round`)

A value that the shell fills step by step and that says at each point what to do next (read these files, ask Git this, capture these sessions, apply this plan, write these states, delete or move these events). The shape is yours; what matters is that a test can drive it with invented answers, that every answer the shell can give is a case of a closed type, and that the plan it ends with uses `core::plan::StorePlan` and `core::capture` as they are.

## What is there to build on

- `core::event` (accepted with M3-4 part a): `event::parse(bytes) -> Result<Parsed, EventError>` with `Parsed::Known(Event) | Newer`, `EventName::parse` and its order, `event::is_local_type` (the shape of `t` that FORMATS §6 gives every local file: the state files use it too), `Phase`, `AbsolutePath`. `core::marker::Markers`.
- `core::link` (M3-1, and `HexWords` from M3-2). `adapters::Facts` with `title`, `unpaired`, the calls' `HexWords`; `claude_transcripts` and `candidate.rs` for the file a marker names (the Codex function comes with M3-3, which is running: take the candidates as a value, not the function).
- `core::capture` (M2-4) and `core::plan` (M2-2, M2-2b).

## Files

- `crates/core/src/drain/` (new), the `mod` line in `crates/core/src/lib.rs`, `crates/core/tests/drain/`.
- `crates/core/src/link/` and `crates/core/tests/link/`: only the change of section 3.
- `crates/core/src/event.rs`, `marker.rs`: only if a function is missing; say which.
- Nothing in the shell crates, `docs/spec`, `scripts`, `verification`.

## Acceptance

- For each rule of sections 1 to 5 a table test whose rows are the rule's sentences, and the properties named in section 2. One more property: whatever the batch, every event of it ends in exactly one of *settled*, *kept*, *left*, *damaged*, and nothing is settled whose links or capture the given store state does not have.
- A scenario test for each row of "Decided again": the commit right after the call started (only `files` is recorded, the event stays); the transcript then has the call's end and output (the `tool-commit` record is added, the event goes); two open sessions where the one with the words is not the one that committed (nothing is recorded early, the right session gets the link later); nothing ever arrives (the event goes after one day with what was decided).
- A marker that names a session without a state asks for the file; found and not found both have a test.
- The encodings of the three state files round-trip, refuse what FORMATS §6 does not allow, and report a newer version as such. A test reads `docs/spec/vectors/local.json`: every case of `folds` (the events in the order given, and in at least the reverse order, fold to `state`, whose encoding is `state_hex`) and of `states` (accepted values decode and encode back to the same bytes; refused ones are refused). A vector that disagrees with the code is a finding to report, not a file to change.
- No function here can be made to return text of a transcript: say in the report how the types make that so.
- `scripts/gate fast` green; the mutation check on the new files with every survivor killed or explained.
- The report: the public API in a few lines (what M3-5b and M3-5c will call, in order), each decision you took where this packet was silent, and what you could not check without a repository.

## Out of scope

- Anything that reads a file, runs Git or takes the lock (M3-5b, M3-5c). `rewrite` events (M3-7; here they are left in the queue). `scan` (M3-7). `register.exclude` and the commands `pause`, `resume`, `private` (M3-6; here "excluded" and "paused" are answers the caller gives). Packing.
