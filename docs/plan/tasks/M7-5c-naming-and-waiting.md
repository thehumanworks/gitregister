# M7-5c-naming-and-waiting: the hardening list, third group
Milestone: M7    Agent: implementer    Depends on: M7-5a

## Goal
Items 49, 50 and 51 of `docs/plan/tasks/M7-5-hardening.md`, as DECISIONS D100 points 1 to 3 decide them. A person can name a session by the ID that their agent shows them, sees each session of a commit once, and knows why a command does not answer at once.

## Requirements
- REQ-QUERY-010: a session is named by its key, by at least 8 digits of its session ID, or by at least 8 characters of the agent's own ID, when exactly one session fits. When several fit, the refusal lists their keys.
- REQ-QUERY-001 (`show`), REQ-INST-005, REQ-NFR-004.

## Design
1. **50.** The one place is `crates/cli/src/named.rs`, which every command that takes a session uses; say in the report if one does not. A name with a colon is a key, as today. Without a colon it can be the start of a session ID (hexadecimal, 8 to 64) or the start of the agent's own ID (at least 8 characters, compared as they are: the part of the key after the first colon). The sessions that either reading finds are counted together: one is taken, several are refused with their keys, none keeps today's sentences, which name the third way too. A purged session and one that only a link names count as they do for digits today. Where the ledger is too large to be read whole, only what can be told without reading it whole is answered; a name that could mean a session that nobody sees there is refused as a start of digits is today, never guessed. `private` and `purge` act on what was named: a wrong session must be impossible, so there is a property test: over random ledgers, a name that is taken fits exactly one session by both readings.
2. **49.** `show` prints one row for a session of a commit: the decision that counts, by the rule that `log`, `blame` and `sessions` use already. `--all` prints every record as today. `--json` does not change. See what the evidence and the kind on the one row are, when a first decision was `assisted` and the second `agent`, and that no evidence is lost without a word: the row says how many more there are, with `--all`.
3. **51: moved, it waits for signing** (`Machine::messages`, the architect, 2026-12-28; the last of the list). A command that a person typed and that waits for the lock of the register says once on standard error, after one second, that it waits for another gitregister command, and how long at most. Never a hook, `drain`, or a `sync` that a hook started; never on standard output; nothing with a lock that comes within the second. The time comes from the machine's clock as the loop has it, so the test is without a real wait. `--json` keeps its standard output as it is.

## Model
none for 49 and 50: they read. 51: `verification/models/drain` has the wait for the lock; a sentence on standard error is no step.

## Files
May create or change: `crates/cli/src/{named,show,place,private}.rs`, `crates/cli/src/show/**`, `crates/core/src/query/**`, `crates/render/src/**` for the row, their tests, `tests/e2e/**`; one sentence of the help in `crates/cli/src/table.rs` where it says how a session is named.
Must not change: `crates/cli/src/{sync,drain,scan,purge,repair,verify,transcript,code}*`, `crates/host/src/**`, `crates/adapters/**`. When one of them must say something for point 3, write it in the report.

## Acceptance
1. Tests that failed first, by name. The property of point 1 with 10,000 cases, and once with 200,000.
2. A trial by hand of all three with the built binary.
3. `scripts/gate fast` and the e2e targets of the commands.
4. The sentences for ARCHITECTURE §7.5 (51, and how a session is named), §5.7 (`show`) and FORMATS §8, if something there is not true any more.

## Out of scope
Every other item.
