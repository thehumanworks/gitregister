PACKET: M1-2-names-union-replace
STATUS: done
REQS: REQ-STORE-006 (paths and refs), REQ-LEDGER-002 (the union), REQ-REDACT-001 (type, replacement, assembler), REQ-NFR-008 (names, depth ceiling), REQ-VER-002 (K3, K4, K6 as property tests)

## What changed (crates/kernel)
- `src/names.rs` (new): validators, builders and parsers with the packet's signatures.
- `src/union.rs` (new): `union`, one merge pass after the two order checks.
- `src/redact.rs` (new): `Redacted`, `replace`, `is_kind`, `Assembler` and the two errors. The module comment states what the types guarantee and what they do not.
- `src/limits.rs`: `MAX_DEPTH_CEILING`, and the length limits of provider, native ID, remote name, class and marker kind.
- `src/canonical/{reader,writer}.rs`: `max_depth` is capped at the ceiling. `src/canonical.rs`: the comment on `Limits` says so. `src/lib.rs`: module lines.
- `tests/names.rs`, `tests/union.rs`, `tests/redact.rs` (new): vectors and tables.
- `tests/prop/{main,names,union,redact}.rs` (new): the property tests, 10,000 seeded cases each.
- `tests/canonical.rs`, `tests/limits.rs`: one test added to each, and the imports of `limits.rs`.

## Evidence
- gate: `RESULT: PASS`
- vectors: all 53 lines of `ids.txt` and all 5 of `union.txt` pass. None looked wrong.
- tests added:
  - names: `every_vector_line_has_a_known_kind`, `session_vectors_give_their_id_and_ref`, `commit_vectors_are_judged_as_stated`, `remote_vectors_are_judged_as_stated`, `validators_accept_exactly_their_grammar`, `the_fixed_names_are_those_of_the_format`, `paths_are_those_of_the_format`, `builders_refuse_every_invalid_part`, `parsers_refuse_what_no_builder_writes`, `record_paths_of_any_class_are_read`
  - union: `union_vectors_give_their_result`, `unsorted_input_is_refused_before_anything_else`, `the_smallest_conflicting_key_is_named`
  - redact: `spans_become_markers`, `the_first_bad_span_is_reported`, `a_kind_is_up_to_24_lowercase_letters_digits_and_dashes`, `debug_output_hides_the_text`, `a_line_is_assembled_from_structure_and_redacted_text`, `text_is_appended_as_it_is_and_counts_add_up`, `json_strings_have_the_stored_form`, `only_structural_bytes_are_structure`, `an_error_leaves_the_assembler_as_it_was`, `the_size_limit_is_exact`, `errors_say_what_is_wrong`
  - prop: three `k3_*`, three `k4_*`, three `k6_*`. The parsers and validators are compared in both directions with the grammars written out a second time in the test.
  - canonical, limits: `no_caller_gets_more_than_64_levels`, `the_name_limits_are_those_of_the_format`
- mutation check by hand, in a temporary copy, each caught:

| Change | Caught by |
|---|---|
| `b.end.cmp(&a.end)` to `a.end.cmp(&b.end)` in `merge` | `spans_become_markers`, `k4_replacement_…` |
| `last.end.max(span.end)` to `span.end` | the same two |
| escape `0x0c` to `0x0b` | `json_strings_have_the_stored_form`, `k4_assembly_…` |
| fan-out comparison to a length check | `parsers_refuse_…`, `record_paths_…`, `k6_parsers_…` |
| `.lock` rule removed | `remote_vectors_…`, `k6_validators_…` |
| `next.0 <= first.0` to `<` in `is_increasing` | `unsorted_input_…`, `k3_entries_in_any_order_…` |
| depth ceiling removed in the reader | `no_caller_gets_more_than_64_levels` |
| `"sessions" if is_hash_id(key)` without its condition | `parsers_refuse_…`; the property test missed it, so I widened its generator, and it now catches it too |

- `scripts/qa/mutants.sh` on `names.rs`, `union.rs`, `redact.rs` and `canonical/*.rs`: 230 mutants, 213 caught, 15 unviable, 2 missed. Both missed ones were equivalent comparisons in `redact.rs` (`<` to `<=` after an arm for equality, `>` to `>=` after a check for equality). I restructured the two places. The second run, on the final `redact.rs`: 48 mutants, 44 caught, 4 unviable, 0 missed. **No survivors, so no line to propose for `mutants-accepted.txt`.**
- speed, release build, one run: `replace` 102 MB in 0.09 s, `json_string` the same text in 0.19 s.

## Not done / known gaps
- No model checking of K3, K4 and K6 (out of scope).
- The saturation of the marker count at 2^32 - 1 has no test: reaching it takes more than 50 GB of markers.
- The tests were written before the code, but I did not run them against stubs. That they can fail is shown by the mutations.
- The new files are untracked, so `nix build` and `nix flake check` do not see them yet. I ran neither, and did not need `git add -N`.

## Needs a decision
none

## Out-of-scope observations
- `Assembler::structural` checks the alphabet before the size when both are wrong. The packet does not say which comes first.
- `Assembler::json_string` escapes the whole piece before it checks the size, so a refused piece can take up to six times its length in memory for a moment. Input is limited to 32 MiB (REQ-STORE-005), so I kept the simple form.
- `UnionError` has no `Display`: the packet asks for it on `SpanError` and `AssembleError` only, while the `verifiable-rust` skill wants one on every kernel error. The caller knows what a key is, so it can word the message better.
- ARCHITECTURE §9 names property tests `tests/prop_*.rs`. I used one test target, `tests/prop/`, because separate files would each leave part of `tests/support` unused, which clippy refuses without an `allow`.
- Remote names that differ only in letter case (`origin`, `Origin`) are both valid. On a file system that ignores case, Git's loose refs for them can collide. This matters only for a user who has two such remotes.
