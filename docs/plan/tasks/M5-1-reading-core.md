# M5-1-reading-core: what a message says, what `resolve` records, what `check` decides, as functions of values
Milestone: M5    Agent: implementer    Depends on: none (core only)

## Goal
The decisions of M5 exist in `crates/core` as pure functions with tests: reading a commit message for named sessions and agent marks, the sessions a commit names without a link, the records `resolve --write` makes, and the verdict of each `check` policy. The commands of M5-2 to M5-5 then only fetch values and print.

## Requirements
- REQ-LINEAGE-002: a commit without a link falls back to the `Agent-Session` lines of its message, marked as such.
- REQ-LINEAGE-003: equal patch IDs give candidates, never links, and never satisfy a policy.
- REQ-LINEAGE-005: fallback results reach the ledger only as `derived` links that `resolve --write` records.
- REQ-FORGE-003: `check` with policies `linked`, `transcripts`, `signed` and three results.
- REQ-LINK-004: recording a logical link that exists is a no-op.

## Design
Read ARCHITECTURE §5.7 from "What a message says" to the end of `check`, FORMATS §7 "Reading" with the agent-mark table, FORMATS §3.1 (the evidence rules of `derived`), FORMATS §8 (`named`, `resolve`, `check`), DECISIONS D52 and D54 (D54 changed several rules of D52: where they differ, D54 and the specification as it is now count). Load the skill `verifiable-rust`.

Fixed (names may differ where the crate's habits ask for it; the meaning may not):

1. `crates/core/src/message.rs`: `read(message: &[u8]) -> Said`. `Said` has the named session keys in the order of the message, each once, at most 64, and whether more were there; and the addresses of every `Co-authored-by` line, lower-cased. Bytes in, never a panic, linear time: a message is any bytes (not UTF-8, 10 MiB of one line, only CRs). `trailer::add` stays as it is; where both need the same notion of a line or of the name, share it.
2. `message::KNOWN_AGENTS` (the table of FORMATS §7) and `is_agent(address, more: &[String]) -> bool`, without regard to ASCII case.
3. `query`: the sessions that a commit names and has no link to that counts, without withdrawn pairs, with `hasEntry` (the ledger has a SessionEntry of that session), from a `Ledger`, a commit and a `Said`. In the order of the message.
4. `crates/core/src/resolve.rs`: from the ledger, the commit, its `Said`, the commits of `--from` (in their order) and the candidates (origins with equal patch ID), and whether candidates are accepted: what is written and what is left out with its reason, exactly as the table and the three rules of ARCHITECTURE §5.7 `resolve` and the list of FORMATS §8 say (with `--from` only `range` links are written and the named sessions are `not stated`; a pair with any Void, open or answered, is `withdrawn`; `already recorded` is said of an observation whose evidence a link of the same commit, session and origin already holds, so the same logical link with another evidence is written; a commit of the range that is the commit itself is `is the commit itself`); and the `Link` records for what is written, with the time given by the caller. The sessions of an origin are those of its pairs that count. A record that this function makes must pass the record validation that the crate already has; a test says so for each evidence.
5. `crates/core/src/check.rs`: one function per policy from values to `{result, checked, failures, not_checked}` with the closed reasons of FORMATS §8, and the document's result with the precedence of ARCHITECTURE §5.7 (violated, then not checked, then holds). Inputs are plain values that a shell can collect: for `linked` each commit of the range with its `Said`, author and committer address, its pairs, and what was not read about it (a newer-format record, unread links); for `transcripts` each commit's unread marks likewise, and each linked session with, for each of its current snapshots, its state (FORMATS §8 `transcript.state`) and what a fetch gave when one was asked (found, no remote has it, a remote not reached); for `signed` each remote with the outcome for each commit of its ledger's history (accepted, not signed, not accepted, could not be verified). All three take whether the range is cut and whether the queue was read to its end. The rule that decides between violated and not checked is one sentence of ARCHITECTURE §5.7 ("A policy holds only when…") and the table's last column: write it so that a new kind of "not read" cannot be forgotten by one policy (one type for what is unread, matched without a wildcard). The fixed sentences of "does not establish" are constants here, one list per policy.

Yours: the types, the module layout inside these files, the tests' fixtures.

## Files
May create or change: `crates/core/src/message.rs`, `crates/core/src/resolve.rs`, `crates/core/src/check.rs` or `crates/core/src/check/**`, `crates/core/src/query.rs`, `crates/core/src/trailer.rs` (only to share), `crates/core/src/lib.rs`, `crates/core/tests/{message,resolve,check,query}*`, `docs/plan/reports/M5-1-reading-core.md`.
Must not change: `crates/core/src/sync/**`, `crates/core/src/drain/**`, `crates/core/src/record/**`, `crates/core/src/ledger/**` (other packets work there; if you need something from them that is missing, say so in the report and build on what is there).

## Acceptance
1. Tests named for each requirement above; each would fail without the behaviour.
2. `message::read`: a table test (each key returned comes from a line that, as a whole, has the form of FORMATS §7) with at least these lines: the plain trailer; lower-case and upper-case name; CRLF; leading blanks; the line inside a squash body between other paragraphs; `Agent-Session: key trailing words` (not read); a key inside a sentence (not read); an invalid key (not read); the same key twice (once); 65 keys (64 and the mark); `Co-authored-by: Name <A@B.c>` and one with text after `>` (not read). A property test: any bytes, no panic, and every key returned occurs in the message as a whole line.
3. `linked`: a commit that names session K and is linked to K holds; linked only to another session is `no link to the named session`; a withdrawn pair does not count; an address mark with any link holds; a `derived` link counts; a candidate and a named-only session never count.
4. `resolve`: one test for each row of the table of ARCHITECTURE §5.7 and each reason of FORMATS §8. Nothing is ever proposed for a pair with an open Void, nor for one whose Voids are all answered; writing twice gives `already recorded` the second time for each evidence; a `range` observation of a logical link that has only `patch-id` evidence is written; `--from` with a commit that has two sessions gives two records with that origin, and leaves the named sessions as `not stated`; a range that holds the commit itself leaves that one out.
5. `check`: a decision table test for each policy over every combination of (the thing is there, is certainly missing, is missing) with (nothing unread, a newer-format record, unread links, the range cut, the queue not read): the result is `violated` only in the rows where D54 point 2 says that the violation is certain. An empty range holds with `checked` 0. A diverged session with one good and one damaged snapshot is violated and names the damaged snapshot.
6. `scripts/gate fast` passes; the mutation line for the three new files is in the report, no survivor unexplained.

## Out of scope
Every command, every Git call, every word that is printed (M5-2 to M5-5). The forge commands.
