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
Read ARCHITECTURE §5.7 from "What a message says" to the end of `check`, FORMATS §7 "Reading" with the agent-mark table, FORMATS §3.1 (the evidence rules of `derived`), FORMATS §8 (`named`, `resolve`, `check`), DECISIONS D52. Load the skill `verifiable-rust`.

Fixed (names may differ where the crate's habits ask for it; the meaning may not):

1. `crates/core/src/message.rs`: `read(message: &[u8]) -> Said`. `Said` has the named session keys in the order of the message, each once, at most 64, and whether more were there; and the addresses of every `Co-authored-by` line, lower-cased. Bytes in, never a panic, linear time: a message is any bytes (not UTF-8, 10 MiB of one line, only CRs). `trailer::add` stays as it is; where both need the same notion of a line or of the name, share it.
2. `message::KNOWN_AGENTS` (the table of FORMATS §7) and `is_agent(address, more: &[String]) -> bool`, without regard to ASCII case.
3. `query`: the sessions that a commit names and has no link to that counts, without withdrawn pairs, with `isKnown`, from a `Ledger`, a commit and a `Said`. In the order of the message.
4. `crates/core/src/resolve.rs`: from the ledger, the commit, its `Said`, the commits of `--from` (in their order) and the candidates (origins with equal patch ID), with the two switches `write candidates` and nothing else: what is written (`trailer` / `range` with origin / `patch-id` with origin) and what is left out with its reason (`withdrawn`, `already recorded`, `candidate not accepted`), exactly as FORMATS §8 `resolve` lists them; and the `Link` records for what is written, with the time given by the caller. The sessions of an origin are those of its pairs that count. A record that this function makes must pass the record validation that the crate already has; a test says so for each evidence.
5. `crates/core/src/check.rs`: one function per policy from values to `{result, checked, failures, not_checked}` with the closed reasons of FORMATS §8, and the document's result with the precedence of ARCHITECTURE §5.7 (violated, then not checked, then holds). Inputs are plain values that a shell can collect: for `linked` each commit of the range with its `Said`, author and committer address, its pairs and whether a newer-format record touches it; for `transcripts` each linked session with the state of each current snapshot (the states of FORMATS §8 `transcript.state`, plus whether `--fetch` was given and found nothing); for `signed` each remote with the outcome for each published commit. The fixed sentences of "does not establish" are constants here, one list per policy.

Yours: the types, the module layout inside these files, the tests' fixtures.

## Files
May create or change: `crates/core/src/message.rs`, `crates/core/src/resolve.rs`, `crates/core/src/check.rs`, `crates/core/src/query.rs`, `crates/core/src/trailer.rs` (only to share), `crates/core/src/lib.rs`, `crates/core/tests/{message,resolve,check,query}*`, `docs/plan/reports/M5-1-reading-core.md`.
Must not change: `crates/core/src/sync/**`, `crates/core/src/drain/**`, `crates/core/src/record/**`, `crates/core/src/ledger/**` (other packets work there; if you need something from them that is missing, say so in the report and build on what is there).

## Acceptance
1. Tests named for each requirement above; each would fail without the behaviour.
2. `message::read`: a table test with at least these lines: the plain trailer; lower-case and upper-case name; CRLF; leading blanks; the line inside a squash body between other paragraphs; `Agent-Session: key trailing words` (not read); a key inside a sentence (not read); an invalid key (not read); the same key twice (once); 65 keys (64 and the mark); `Co-authored-by: Name <A@B.c>` and one with text after `>` (not read). A property test: any bytes, no panic, and every key returned occurs in the message as a whole line.
3. `linked`: a commit that names session K and is linked to K holds; linked only to another session is `no link to the named session`; a withdrawn pair does not count; an address mark with any link holds; a `derived` link counts; a candidate and a named-only session never count.
4. `resolve`: nothing is ever proposed for a withdrawn pair; writing twice gives `already recorded` the second time for each evidence; `--from` with a commit that has two sessions gives two records with that origin.
5. `scripts/gate fast` passes; the mutation line for the three new files is in the report, no survivor unexplained.

## Out of scope
Every command, every Git call, every word that is printed (M5-2 to M5-5). The forge commands.
