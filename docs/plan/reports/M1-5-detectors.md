PACKET: M1-5-detectors
STATUS: done
REQS: REQ-REDACT-001, REQ-REDACT-002, REQ-REDACT-003, REQ-REDACT-004, REQ-STORE-005 (pure part), REQ-NFR-008 (redaction part), REQ-NFR-006 (messages of these modules)

DETECTORS.md is implemented as it stands after revision 3 of the packet, and `scripts/gate fast` passes. The two inputs of the second report, where a second pass redacted more, are settled. The long run is now green on the code as it is in the repository: 6,000,000 texts and 1,500,000 transcripts without a counterexample.

This report covers all three rounds of the packet.

## What changed
- `crates/core/src/detect/`
  - `mod.rs`: `KINDS` (19 kinds), `scan`, the list of detectors, and the role a JSON member gives its value.
  - `unit.rs`: cuts a unit into the gaps between its markers. The marker rules and the left boundary are here only.
  - `value.rs`: what row 12 and §3 share (quotes, words, references, cut exceptions).
  - One file per family: `private_key`, `tokens` (now with Google, npm, PyPI, Hugging Face), `aws`, `authorization`, `url`, `assignment`.
  - `custom.rs`: validation, and one search for all literals (Aho-Corasick).
  - `tests.rs`: the test that the order of the detectors makes no difference.
- `crates/core/src/redaction.rs`: `redact_transcript`, `redact_text`, the three JSON member rules.
- `crates/core/src/json/write.rs`: the five short escapes. `crates/core/tests/json.rs`: their expectations.
- `crates/core/src/lib.rs`: two module lines and the doc comment.
- `crates/core/tests/detect.rs`, `redaction.rs`, `redaction_properties.rs`, `fixtures/detect/` (one file per built-in kind, and `common.txt`, which explains the format).

## Evidence
- gate: `RESULT: PASS`
- tests added: 18 in `detect.rs`, 18 in `redaction.rs`, 9 in `redaction_properties.rs`, 1 in `detect/tests.rs`.
- Long run (acceptances 20 and 22; release build of a copy whose product source is identical to the repository's, only the case counts were raised): **all 9 properties hold.**

| Property | Seeds |
|---|---|
| redacting a text twice | 6,000,000 |
| redacting a transcript twice | 1,500,000 |
| each of the other seven | 500,000 |

- Correction to the second report: its long run gave 500,000 seeds to six of those seven. `a_marker_does_not_hide_the_value_before_it` ran only its usual 10,000. This time it had 500,000, in a separate run.
- The first long run of this round stopped in another property, `text_outside_the_findings_is_unchanged`. The error was in the test: its helper removed markers kind by kind, and what stood on both sides of one marker could form a second one, which it then removed too. The helper now goes through the text once. The product code did not change, and I repeated the whole run.
- Both families as tables (acceptance 21), in `redaction.rs`. Both tests failed before the change.
  - `a_literal_can_swallow_a_line_break`: 3 quote characters with 0 to 7 backslashes, 19 values that are left alone and one that is not, 4 line breaks (CRLF, CR, LF, CR CR LF), and every literal of 4 to 7 bytes that holds a byte of the line break. So a literal takes the LF, the CR, both, or the CR with bytes before it. A CR alone cannot be a literal, because the minimum is 4 bytes.
  - `a_literal_can_swallow_the_start_of_a_line`: 15 beginnings of a value, all 11 stoppers of the unquoted form, 4 line starts, with and without a marker behind the value, and every literal of 4 to 12 bytes that holds the LF.
- How often the gate's own run reaches both families (acceptance 23), in the 60,000 texts:

| Family | Texts in which it comes up | Texts on which the code of round 2 fails |
|---|---|---|
| a CR left in a quoted value | 207 | 77 |
| the start of the line taken away | 606 | 222 |

  The test asserts more than 50 of each in the first column, so the generator cannot lose them unnoticed. The gate's 12,000 transcripts do not reach either: the code of round 2 passes them, and it fails on 274 of the 1,500,000 of the long run, first at seed 17,906.
- Generator (acceptance 16): it makes every form the packet lists. Most user literals are now random parts of the text itself, so they begin and end inside names, quotes, separators and values. The two inputs of the review are also tested systematically: 3 quote characters, 0 to 7 backslashes, 8 pairs of name and value, and every literal of 4 to 10 bytes that overlaps or touches a quote.
- Rule 2 (acceptance 17): a property test compares the exact output, and tables show each cut exception, also for JSON members.
- Independence (acceptance 18): detectors take only the unit. The test runs them in 16 orders and also checks that no kind comes from two of them.
- Worst inputs (acceptances 9 and 19): 51 inputs of about 1 MiB (one of 2 MiB), and 1 MiB of `a` against 256 literals that fail at their last byte. In a debug build the slowest input took 0.41 s (all 24 opening quotes, repeated).
- Time: the core suite takes about 28 s in a debug build, under the 30 s of acceptance 9 but close to it: `detect.rs` 11.3 s, `redaction_properties.rs` 10.4 s, `record_properties.rs` 2.6 s, `redaction.rs` 2.0 s, `record_values.rs` 1.4 s, all others together 0.5 s.
- Speed, measured in round 2 and not repeated: a release build redacts 32 MiB in 1.1 s (one synthetic input, one run, 260,011 findings). The 0.41 s above is from round 2 too; the worst inputs still pass as one test.
- Mutation testing in round 2, on `detect/*`, `redaction.rs` and `json/write.rs`: 403 mutants, 350 caught, 39 unviable, 12 timeouts, 2 missed. Both were in `assignment.rs`. One was a gap (a flag with no blank before its value; fixture added). The other was equivalent (a condition that was always true; removed). In this round I ran it again on `assignment.rs`, the only product file that changed: 85 mutants, 75 caught, 6 unviable, 4 timeouts, **0 missed**. I propose no line for `mutants-accepted.txt`. From their places I judge the timeouts to be endless or repeated searches; I did not examine each one.
- mutation check by hand, 9 changes, each caught (the last one in this round, the others in round 2):

| Change | Caught by, among others |
|---|---|
| backslashes before a marker belong to the value | `a_literal_can_swallow_a_quote` |
| a marker is a left boundary | `markers_do_not_uncover_matches` |
| a marker does not count in "not followed by" | `a_marker_is_no_end_of_a_token` |
| a cut word is reported | `a_marker_does_not_hide_the_value_before_it` |
| a cut reference is reported | `a_marker_does_not_hide_the_value_before_it` |
| a cut scheme is reported | `a_literal_can_swallow_a_quote` |
| a name can start after a marker | `redacting_a_text_twice_changes_nothing` |
| a line can start after a marker | the fixtures only |
| the unquoted value does not decide about a value to the end of the word | `redacting_a_text_twice_changes_nothing` |

## Not done / known gaps
- Not run: `nix build`, `nix flake check` (the new files are untracked), `scripts/gate full`, Linux.
- Not measured: peak memory.
- `Redacted::count()` can be lower than `found.len()`, as you confirmed.

## Needs a decision
none

One effect of the line rule, so that nobody is surprised: when a password in quotes holds a CR, it is redacted up to the CR and the rest stays (`password="abc`, CR, `def"` keeps `def`). DETECTORS §6 does not list this.

## Out-of-scope observations
- FORMATS §5 limits a transcript to 1,000,000 lines. As you decided, the caller checks this with `Outcome.lines`.
- `verification/proofs` changed while I worked (the other agent). I did not touch it.
