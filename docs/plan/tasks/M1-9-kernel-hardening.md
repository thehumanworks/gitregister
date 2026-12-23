# M1-9-kernel-hardening: what the reviews and the proofs left for the kernel

Milestone: M1    Agent: implementer    Depends on: V-2 (accepted)

## Goal

The last open points of the kernel before milestone M1 closes: output limits that are checked before memory is spent, the names of temporary refs built and parsed in the kernel like every other name, a record path that refuses the class `format` itself, and an exhaustive test of the canonical codec that covers what the model checker could not reach. Nothing a user sees changes.

## Requirements

- REQ-VER-003 (the kernel properties K2, K4, K6 of ARCHITECTURE 8.3), REQ-STORE-005 (limits are checked, not trusted).
- ARCHITECTURE 8.3 and 8.4 (the paragraph on K2 names the test of point 4 below), FORMATS 1, 2, 3.0, and the review `docs/plan/reviews/M1-kernel-records.md`, finding 3.

## Work

1. **Limits before allocation** (review of M1, kernel finding 3). The canonical writer and `Assembler::json_string` build a whole escaped string and then compare its size with the limit: for a moment up to six times the piece is in memory. Both now stop as soon as the output would pass the limit. No answer changes: what was refused is refused with the same error, what was accepted gives the same bytes. Tests first: for each, a piece just under, at and over the limit in its escaped form (control characters, which grow sixfold), and a property that the result is the same as the old order of work gives (keep the old order as a function in the test).
2. **Temporary refs in the kernel.** `core::plan::TempRef` builds and parses `refs/register/tmp/...` names by hand. The grammar moves into `kernel::names` beside the other builders and parsers: a builder from the parts (the three numbers of a run and a session ID, or what the type holds today) and a parser that accepts exactly what the builder builds. `core::plan::TempRef` keeps its public API and calls the kernel; no caller of it changes, and no name changes by a byte (a test compares old and new for the cases of `crates/core/tests/plan.rs` and for a few thousand generated ones before the old code goes).
3. **`format` is no class.** `names::is_class` and `names::parse_record_path` accept the word `format`, which FORMATS 3.0 keeps for the file `format` at the top of a ledger; today only the ledger reader refuses it. The kernel refuses it itself. The ledger reader's own check stays, and its test with the vector stays green.
4. **The canonical codec, exhaustively.** A test of the kernel (`crates/kernel/tests/`) that runs `decode` and `encode` over every text of three small sets and compares with a grammar written in the test, apart from the codec: every sequence of up to 9 tokens of `{ } , : "a" "b" 0`; every sequence of up to 8 tokens of `[ ] { } , : "a" 0`; every string body of up to 7 characters of the alphabet `\ u 0 1 a f "`, U+001F, U+0000 and `é`. `decode` accepts exactly the texts of the grammar, and each accepted text comes back from `encode` as the same bytes. The verifier's program for this is at `/Users/tomas/experiments/gitregister/.work/_architect/v2-native/main.rs` (163 lines; read it, take what is right, it is not a patch). It ran 77 million texts in 3 seconds in a release build; in the test profile pick the largest sizes that keep the test under about 20 seconds and say in the report which they are, and what the full sizes take when run with `--release`. Show that it has teeth: with `>` for `>=` in the check of the key order it must fail (the verifier saw `{"a":"a","a":"a"}`), and name two more changes of the codec that you tried and it caught.
5. **Small things.** `impl std::error::Error for UnionError`. The K4 property tests (`crates/kernel/tests/prop_*.rs` for replacement) print their smallest failing case, which is generated text: they print lengths and span bounds instead, as every test near transcripts must. A test of `replace` that counts or times its work on a text of 1 MiB and of 8 MiB with a span on every other byte, in shuffled order, and reports both numbers; it asserts only that the larger takes less than 16 times the smaller (the verifier measured 32 ms and 295 ms).

## Files

May create or change: `crates/kernel/src/**`, `crates/kernel/tests/**`, `crates/core/src/plan/refs.rs` (point 2 only), `crates/core/src/ledger/**` only if a test there needs a new expectation for point 3 (say which).

Must not change: `verification/**` (the harnesses for the new builder and parser are the verifier's, after you), `docs/spec`, `scripts`, any other crate.

## Acceptance

1. `scripts/gate fast` is green. No existing test changed its expectation, except where point 3 turns an accepted `format` into a refusal; list each such line.
2. Every reference vector still passes unchanged (`docs/spec/vectors/` is not yours to edit).
3. The mutation check over `crates/kernel` and `crates/core/src/plan/refs.rs` has no survivor that is not explained; output under `/Users/tomas/experiments/gitregister/.work/m19-mut`.
4. The kernel stays free of panicking constructs, allocation of more than the limit allows is gone from the two writers (say how a reader of the code can see that), and the public API of the kernel only grows (the new builder and parser); nothing is removed or renamed, because the proof harnesses call it.
5. The report: the sizes and times of point 4, the two numbers of point 5, the signature of the new builder and parser for the verifier.

## Out of scope

- Proof harnesses (the verifier adds those for the temporary refs).
- Any change of a format, a name on disk, or an error text that a user sees.
- The harness of K6 that states the grammar of a class (`verification/proofs/src/k6_names.rs`) says today that `format` is accepted, as the code does. After point 3 it is wrong until the verifier changes it; `scripts/gate fast` does not run it. Say so in the report and leave it.
