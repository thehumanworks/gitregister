# V-3-kani-after-m1-9: the harnesses follow the kernel of M1-9

Milestone: M1    Agent: verifier    Depends on: M1-9 (accepted), V-2 (accepted)

## Goal

Packet M1-9 changed the kernel in four places that the harnesses touch. After this packet every listed harness verifies again, the new builder and parser of temporary refs and the new validator have harnesses of their own, and the whole run of `scripts/qa/kani.sh` is green. Milestone M1 closes on that run.

## Requirements

- REQ-VER-003: the kernel properties are model-checked, each harness states its bound; here K6 for the new names, and K2 and K4 again for the writers that changed.
- REQ-VER-005: no harness is deleted and no bound is lowered.

## What changed in the kernel (read the diff of the commit of M1-9 and its report)

1. `names::is_class`, and through it `names::parse_record_path`, refuse `format` (FORMATS 3.0). Two harnesses state the old grammar and fail now, each only at its `is_class` assertion: `k6_names::validators_are_right_about_short_texts` and `k6_names::a_class_and_a_provider_are_told_from_other_text`.
2. New in `register_kernel::names`:
   ```rust
   pub struct TempRef<'a> { pub nanoseconds: u64, pub process: u32, pub number: u32, pub session: Option<&'a str> }
   pub fn temp_ref(parts: TempRef<'_>) -> Option<String>      // None only when the session ID is not valid
   pub fn parse_temp_ref(name: &str) -> Option<TempRef<'_>>
   pub fn is_record_type(text: &str) -> bool                  // [a-z]{1,16}
   ```
3. The canonical writer (`encode`, `encode_with`, `write_string`) and `Assembler::json_string` have new bodies with the same answers: they stop at the limit instead of measuring afterwards. The implementer ran six K2 harnesses that call `encode_with`; all verified, 1.2 to 1.7 times slower than in V-2 on a busier machine.

## Work

1. **The grammar of a class.** Correct the two harnesses so that they state FORMATS 3.0: `[a-z]{1,16}` and not `format`. The statement gets stronger, not weaker: the harness must fail when `is_class` accepts `format` and when it refuses `forma`, `formats` or any other word (show both by breaking the kernel in your copy). Check by running, not by reading, that `a_record_path_is_read_as_built` and the other harnesses that pass a class still verify, and add what is needed so that some harness shows `parse_record_path` refusing a path under `format/`.
2. **`is_record_type`**: accepts exactly `[a-z]{1,16}`, with the bounds of the other validators (every text of 0 to 6 bytes, ASCII to one character beyond the longest valid text). It accepts `format`.
3. **Temporary refs** (K6: a builder returns a name only for valid parts; a built name matches its grammar, has no `..`, no empty component and no component starting with `-`; parsing a built name gives back its parts; the parser accepts only what the builder can build). Use the two-step method of the other parsers where numbers in decimal make the direct statement too large, and say what bound each number has (aim for the whole range of each field by fixed lengths taken one after another; if the solver cannot, state exactly which values are covered). The grammar is the one in the doc comments of `names.rs` and in `crates/core/src/plan/refs.rs`; the kernel's tests `prop/temp_refs.rs` show the intended behaviour.
4. **The writers.** Run every K2 and K4 harness that reaches `encode`, `encode_with`, `write_string` or `Assembler::json_string`. If one no longer finishes in its time limit, do not raise the limit and do not lower a bound: find what the new body hides from the solver (a stand-in of the kinds that DECISIONS D38 allows, with its comparison), and if that fails report it with the output.
5. **The whole run.** `scripts/qa/kani.sh` at the end, in your copy, with the time it took. Give me the lines to add to `verification/harnesses.txt`.

The rules of V-2 hold: stand-ins only as D38 allows, no `kani::assume` without a comment that says why it does not narrow the property, no change to any product file, `scripts/qa/perimeter.sh` green. Each new or changed harness is shown to fail when the kernel is broken in the way its property forbids; the report has the table.

## Files

May create or change: `verification/proofs/src/**`, `docs/plan/reports/V-3-kani-after-m1-9.md`.

Must not change: any product crate, `verification/harnesses.txt`, `verification/perimeter.toml`, the specification.

## Acceptance

1. `scripts/qa/kani.sh` in your copy, with your lines added to a local copy of the list: every harness verified, none failed, none over its time limit.
2. `scripts/gate fast` green.
3. The report: the table of changed and new harnesses with bound, time and the break that each catches; what ARCHITECTURE 8.4 should say about K6 now (what the new harnesses do not reach); the time of the whole run.

## Out of scope

- A harness for `session_id`.
- Anything in `crates/`.
