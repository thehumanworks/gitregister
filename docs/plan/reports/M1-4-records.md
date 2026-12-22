PACKET: M1-4-records
STATUS: done
REQS: REQ-STORE-006, REQ-LEDGER-001 (which records exist), REQ-LINK-001, REQ-LINK-002, REQ-LINK-004 (one ID whatever the order of evidence), REQ-LINK-006, REQ-LINK-009 (the data model), REQ-PRIV-005, REQ-NFR-007 (`parse` keeps unknown formats apart), REQ-NFR-008 (`parse`, `Manifest::parse`)

## What changed (crates/core)
- `src/lib.rs`: `pub mod ids;` and `pub mod record;`.
- `src/ids.rs` (new): `CommitId`, `SessionKey`, `SessionId`, `RecordId`, `SnapshotId`, `Time`.
- `src/record/mod.rs` (new): `Body`, `Record`, `EnvelopeKey`, `Parsed`, `parse`, and the envelope that `Manifest::parse` shares.
- `src/record/link.rs` (new): `LinkKind`, `Rewrite`, `Forge`, `Evidence`, `Link` and the rules per kind.
- `src/record/removal.rs` (new): `Void`, `Tombstone`.
- `src/record/provider.rs` (new): `Provider` and `clean`.
- `src/record/session.rs` (new): `Stats`, `TranscriptInfo`, `Scope`, `SessionParts`, `SessionBody`, `SessionEntry`.
- `src/record/manifest.rs` (new): `Manifest`, `derive_title`.
- `src/record/fields.rs`, `src/record/error.rs` (new): strict reading of an object's keys, `RecordError`.
- `tests/ids.rs`, `tests/record_vectors.rs`, `tests/record_links.rs`, `tests/record_values.rs`, `tests/record_properties.rs` (new).

What the packet left open, for later packets:
- `SessionBody::new` takes a `SessionParts`, a struct with public named fields. Eight positional arguments are more than clippy allows.
- `Void::new` and `Tombstone::new` return the value, not a `Result`: valid parts always make a valid one.
- `Provider::new(kind, agent, client, model, version)` takes `&str` and `Option<&str>`. `Stats::new(prompts, responses, tools, redactions, tokens)` takes four plain `u64` in a row, so a caller can swap them without an error.
- `SessionBody::new` sorts and de-duplicates `replaces`, as `Link::new` does with `evidence` and `after`. The limit of 16 is applied after that.
- `RecordError::UnknownType` and `NewerVersion` come only from `Manifest::parse`.

## Evidence
- gate: `RESULT: PASS`
- vectors: all entries of `records.json` pass (14 valid, 2 snapshots, 73 invalid, 8 invalid snapshots, 4 newer). None looked wrong. Each invalid entry is compared with the exact error it must give, so an entry refused for another reason fails the test. A new invalid vector needs a line in that table.
- tests added (35):
  - ids: `an_id_exists_only_for_text_of_its_grammar`, `a_session_key_knows_its_provider_native_id_and_session_id`, `a_time_ends_at_the_limit_of_the_format`
  - record_vectors: `every_valid_record_has_the_stated_bytes_id_and_path`, `every_manifest_has_the_stated_snapshot_id_and_its_session_record`, `every_invalid_record_is_refused_for_its_own_reason`, `every_invalid_manifest_is_refused_for_its_own_reason`, `every_newer_record_is_kept_as_unknown_with_the_key_of_a_known_type`, `ledger_records_hold_no_free_text`
  - record_links: `each_kind_takes_the_evidence_and_origin_of_its_row`, `every_set_of_tags_is_judged_as_the_table_says` (5 kinds x 2,048 subsets x with and without origin; exactly 23 accepted), `an_origin_is_another_commit_of_the_same_repository_format`, `only_a_manual_link_names_voids_and_at_most_16`, `the_order_and_repeats_of_evidence_do_not_change_the_record`, `a_tag_and_its_evidence_are_the_same_in_both_directions`, `a_tag_of_any_other_form_is_no_evidence`, `a_link_refuses_evidence_that_has_no_valid_tag`, `a_link_gives_back_what_it_was_made_of`
  - record_values: `the_envelope_is_checked_in_the_order_of_the_format`, `a_manifest_of_another_type_or_version_is_refused`, `the_parts_of_a_session_record_are_checked_too`, `records_give_back_what_they_were_made_of`, `a_session_body_keeps_the_rules_that_join_its_parts`, `numbers_and_names_have_the_limits_of_the_format`, `provider_fields_are_identifiers`, `clean_makes_an_identifier_or_nothing`, `a_title_is_one_line_of_1_to_200_bytes`, `a_title_is_derived_from_the_first_prompt`, `errors_say_what_is_wrong_and_hold_no_content`
  - record_properties: `a_record_survives_encode_and_parse` (6,000 cases), `a_manifest_survives_encode_and_parse` (6,000), `a_changed_record_is_refused_or_is_another_record` (24,000), `no_bytes_make_parse_panic` (24,000), `a_derived_title_is_a_title_and_derives_itself` (6,000), `what_clean_gives_is_a_provider_field` (6,000)
- mutation testing, `scripts/qa/mutants.sh` on `ids.rs` and `record/*.rs`: 215 mutants, 156 caught, 59 unviable, 0 missed, 0 timeouts. This joins two runs. The first covered everything and missed one: `Stats::prompts -> u64 with 1`, because the test used 1 as the value. I changed the test values, moved `Provider` to its own file, and ran `session.rs`, `provider.rs` and `mod.rs` again (89 mutants, 64 caught, 25 unviable). The other files did not change after the first run. **No survivors, so no line to propose for `mutants-accepted.txt`.**
- mutation check by hand, in a temporary copy, 14 changes that the tool does not make, each caught. Some of them:

| Change | Caught by |
|---|---|
| `replaces` not sorted | `a_session_body_keeps_the_rules_that_join_its_parts` and three more |
| `after` not sorted | `only_a_manual_link_names_voids_and_at_most_16` and two more |
| `scan` allowed next to `env:` | `every_set_of_tags_is_judged_as_the_table_says`, the rule table, the vectors |
| an origin required with `trailer` | the same, and five more |
| repeats allowed in a list read from bytes | `every_invalid_record_is_refused_for_its_own_reason` only |
| a void stored under `links/` | `every_valid_record_has_the_stated_bytes_id_and_path` only |
| no key for a `void` of version 2 | `the_envelope_is_checked_in_the_order_of_the_format` only |
| no trim after the cut of a title | `a_title_is_derived_from_the_first_prompt` and two more |

## Not done / known gaps
- `RecordError::Encoding` has no test that reaches it (acceptance 8). The public API makes it impossible: every string is checked against a grammar without U+0000 (a title excludes it too), every integer is at most 2^53 - 1, a value has at most 3 levels, and the lists hold at most 16 IDs. Only its message is tested. The code returns the error and builds nothing.
- The tests were written before the code, but I did not run them against stubs, so I never saw them fail for the right reason first. The mutations show that they can fail.
- `nix build`, `nix flake check` and `scripts/gate full` were not run. The new files (`src/ids.rs`, `src/record/`, the five test files, this report) are untracked, so Nix does not see them yet.

## Needs a decision
none blocks the packet. Two readings to confirm:
1. **White space and control characters in `derive_title`.** FORMATS §4 does not define either. I took the Unicode meaning: U+0080 to U+009F are control characters too, and U+00A0, U+2003, U+2028 and U+3000 are white space. The title rule itself forbids only what is below U+0020 and U+007F, so a manifest with such a character in its title is still valid. Recommendation: write the Unicode meaning into FORMATS §4, because two writers that differ here give one capture two snapshot IDs.
2. **A manifest of version 2 or more.** FORMATS §3.0 covers ledger records only. `Manifest::parse` answers `NewerVersion`, apart from damage, so that a caller can say "newer format" (REQ-NFR-007). What a reader then does with a session tree that holds one is not specified; packet M1-7 currently refuses the whole tree for any `Manifest(RecordError)`.

## Out-of-scope observations
- `parse` on the bytes of a manifest gives `Unknown { t: "snapshot", v: 1, key: None }`, because `snapshot` is not one of the four ledger types. This follows the packet and FORMATS §3.0. A manifest that someone puts in a ledger under a class such as `snapshots/` would thus be kept and merged as "newer format", with its title, which is free text. FORMATS could reserve the type name `snapshot` and make it invalid in a ledger.
- The same holds for any unknown type: it can carry free text, so REQ-PRIV-005 can hold only for the formats a reader knows. The rule never to pass them on to a new remote limits this.
- The packet lists `evidence` and `replaces` as the lists that must already be sorted in bytes. `after` must be too (FORMATS §3.1 and a vector say so), and the code checks it.
- `transcript.format` accepts any `[a-z0-9-]{1,32}`, as the table in FORMATS §3.3 says, although §5 lists three formats. So a transcript in an unknown format is a valid record.

## Follow-up (architect's review, 2026-12-22)
This section replaces what the sections above say about `Stats::new`, the characters in `derive_title` and the number of tests (now 36).

- **`derive_title`** (`src/record/manifest.rs`): the product code now has its own match over the two lists of FORMATS §4 and no longer calls `char::is_control` or `char::is_whitespace`. The lists are part of the format, so a toolchain update must not change a snapshot ID. The trim after the cut removes U+0020 only, the one separator that can be there. The output is the same as before: with the pinned toolchain, the std functions and the lists agree on every `char`.
- **New test** `exactly_the_listed_characters_separate_the_words_of_a_title` (`tests/record_values.rs`): goes over every `char`, with the lists written out. Because the product does not call the std functions, a later change in them cannot affect titles and does not fail this test. If someone puts those calls back and they disagree with the lists, it fails.
- **`Stats::new`** (`src/record/session.rs`) takes a `StatsParts` with public named fields. Tests adjusted.
- `tests/record_properties.rs`: the title property no longer uses the std character classes either.
- gate: `RESULT: PASS`
- mutation testing of the source files touched (`session.rs`, `manifest.rs`, `mod.rs`): 88 mutants, 61 caught, 27 unviable, 0 missed, 0 timeouts.
- by hand, 6 changes to `derive_title` and its list, all caught. The new test alone caught three of them: U+200B added, U+200A left out, U+202F left out.
