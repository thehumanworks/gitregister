PACKET: V-3-kani-after-m1-9
STATUS: done
REQS: REQ-VER-003 (K6 for `is_class`, `is_record_type` and the names of temporary refs; K2 and K4 again), REQ-VER-005

All 82 harnesses verify against the kernel of M1-9: the 72 of V-2 and ten new ones. The kernel and `verification/` have not changed on `dev` since (checked at `3ada892`), so this holds there too. Kani found no counterexample, so there is no product bug to report. No harness is gone, no bound went down, and the crate has no `kani::assume`. I broke the kernel in 32 ways and the harnesses' own grammar in one, and each break was caught.

Three things to know before you accept this:

- **Real nanoseconds have 19 digits, and there the digits rest on std.** The solver does not get through `to_string` for numbers that long, so in the harnesses of the builder a stand-in gives the digits. Other harnesses show that std writes numbers of up to 8 digits as the grammar says. For longer ones only the tests of the kernel check it: the property test builds names with numbers of every length and reads them back. See decision 1.
- **The whole run took 114 min 4 s** on the busy machine: the load was 9.47 at the start, 27.70 at the end and up to 59 when I looked in between. V-2 needed 63 min 29 s for its 72 harnesses. My ten took 21 min 40 s of the run.
- **One harness of V-1 came close to its limit.** `k5_sha256::a_long_message_can_be_cut_around_a_block` took 585.5 s of the 600 s that it has. Neither the harness nor `sha256.rs` changed. Run again by itself it took 350.0 s (load 41 to 56), and V-1 measured 204.9 s, so the time follows the load. If it runs into the limit in your run, repeat it alone when the machine is quieter. No other harness took more than 253 s.

## What changed

Everything is in the copy `/Users/tomas/experiments/gitregister/.work/v3` (`dev` at `3be514e`), below `verification/proofs/src`:

- `k6_names.rs`: the grammar of a class is that of FORMATS 3.0 now (`[a-z]{1,16}` and not `format`), in the two harnesses that failed and in the one for `parse_record_path`. New are a harness for `is_record_type` and one for paths below `format/`. Some helpers became `pub` for the new file.
- `k6_temp_refs.rs`: new. Eight harnesses for `temp_ref` and `parse_temp_ref`. Git does not track it yet.
- `lib.rs`: declares the new file, and its rule on stand-ins names the three new ones.
- `docs/plan/reports/V-3-kani-after-m1-9.md`: this report.

No product file, no list, no specification was changed.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast` in the copy)
- tests added: the ten harnesses marked "new" in the first table
- mutation check: the second table
- verification: the first table, with the times of the whole run
- whole run: `scripts/qa/kani.sh` in `.work/v3-out/whole`, a copy of this copy in which only `verification/harnesses.txt` differs, by my ten lines. It ended with `Complete - 82 successfully verified harnesses, 0 failures, 82 total.` and `verified: 82 of 82 listed harnesses`. After it I corrected two comment lines in `k6_temp_refs.rs` (250 and 251); the code is the one of the run.
- vacuity: Kani reports for every `assert!` in the new harnesses that some input reaches it.

All times in this report were taken while other agents compiled and tested (load 11 to 128 on 28 cores), and they vary with it by a factor of up to three. "By itself" means with at most one other Kani process beside it. The new harnesses take up to 5.2 GB of memory.

### Changed and new harnesses

"Any ID" is a text of 64 characters with any ASCII in the first two and the last two places and the digit 7 between them, as in V-2.

| Harness | Checked for | Unwind | Time in the whole run | Time by itself |
|---|---|---|---|---|
| `k6_names::validators_are_right_about_short_texts` (changed) | all seven validators: every text of 0 to 6 bytes, ASCII or not. `is_class` refuses `format`, `is_record_type` accepts it | 8 | 68.1 s | 27.4 s |
| `k6_names::a_class_and_a_provider_are_told_from_other_text` (changed) | `is_class`, `is_provider`: every ASCII text of 0 to 33 characters | 35 | 10.6 s | 12.1 s |
| `k6_names::a_record_path_is_read_as_built` (changed) | `parse_record_path`, with the same bound as in V-2 and the new grammar of a class | 66 | 146.8 s | 83.2 s |
| `k6_names::a_record_type_is_told_from_other_text` (new) | `is_record_type`: every ASCII text of 0 to 33 characters | 35 | 3.8 s | 3.7 s |
| `k6_names::a_path_below_format_is_no_record_path` (new) | `parse_record_path`: every ASCII class of 0 to 17 characters; the other parts are fixed and valid | 66 | 44.0 s | 42.1 s |
| `k6_temp_refs::a_temp_ref_of_the_ledger_is_built_as_stated` (new) | `temp_ref` without a session: every `u64` and every two `u32`, with any 1 to 20, 1 to 10 and 1 to 10 digits for them, all at once | 22 | 121.2 s | 119.7 s |
| `k6_temp_refs::a_temp_ref_of_a_session_is_built_as_stated` (new) | the same with any ID; no name when that is no session ID, nor for 0, 40, 63 or 65 digits | 66 | 119.6 s | 87.6 s |
| `k6_temp_refs::a_number_is_written_as_it_is_read` (new) | `to_string` of std, `u64` and `u32`: every number of 1 to 6 digits | 8 | 120.3 s | 78.5 s |
| `k6_temp_refs::a_number_of_seven_digits_is_written_as_it_is_read` (new) | the same: every number of 7 digits | 9 | 252.5 s | 219.1 s |
| `k6_temp_refs::a_long_number_of_eight_digits_is_written_as_it_is_read` (new) | the same: every `u64` of 8 digits | 10 | 117.2 s | 184.2 s |
| `k6_temp_refs::a_short_number_of_eight_digits_is_written_as_it_is_read` (new) | the same: every `u32` of 8 digits | 10 | 230.6 s | 80.3 s |
| `k6_temp_refs::the_numbers_of_a_temp_ref_are_read_as_built` (new) | `parse_temp_ref`: every ASCII text of 0 to 21 characters as the nanoseconds and of 0 to 11 as the process and as the number, all at once, before `ledger`; every name of 0 to 176 characters | 22 | 242.6 s | 223.8 s |
| `k6_temp_refs::a_temp_ref_is_read_as_built` (new) | `parse_temp_ref`: every ASCII text of 0 to 65 characters as the last part, after three fixed numbers; fewer parts than a name has | 67 | 48.1 s | 64.0 s |

What the three new stand-ins are (all of the kind "any answer" of DECISIONS D38, each with an assertion that it is asked about the right thing):

- `long_digits` and `short_digits` for `u64::_fmt` and `u32::_fmt`, the part of `to_string` that finds the digits. They give any 1 to 20 and any 1 to 10 digits. The four harnesses `..._written_as_it_is_read` check the originals, for numbers of up to 8 digits.
- `cut_as_told` for `str::split_once`, which gives any parts. `a_text_is_cut_at_the_first_delimiter` of V-2 checks the original. What is left between two cuts is any text of up to 176 characters, so these harnesses also fail when the parser does anything else with it than cut it again.

### Breaks

Each break was made in a scratch copy of the tree below `.work/v3-out`, never in the product files of the copy. For each one I ran the harnesses that have to notice it. Every run ended with a failed assertion, none at the time limit.

| Break | Harnesses that fail | Failed assertion |
|---|---|---|
| `is_class` accepts `format` | `validators_are_right_about_short_texts`, `a_class_and_a_provider_are_told_from_other_text`, `a_path_below_format_is_no_record_path` | `is_class(text) == is_class_directory(..)` (`k6_names.rs:231`, `:243`); `right && cuts_made() == 3` (`:759`) |
| `is_class` refuses `forma` | the same three | the same |
| `is_class` refuses `formats` | the last two of these; the first reads only 6 bytes | `:243`, `:759` |
| `is_class` refuses `links` | these three and `a_record_path_is_read_as_built` | `:231`, `:243`, `:759` |
| `is_class` refuses one word of 16 letters | `a_class_and_a_provider_are_told_from_other_text`, `a_path_below_format_is_no_record_path` | `:243`, `:759` |
| `parse_record_path` asks `is_record_type` instead of `is_class` | `a_path_below_format_is_no_record_path` | `:759` |
| `is_record_type` refuses `format` | `validators_are_right_about_short_texts`, `a_record_type_is_told_from_other_text` | `is_record_type(text) == is_type(..)` (`:230`, `:254`) |
| `is_record_type` refuses `formats` | `a_record_type_is_told_from_other_text` | `:254` |
| `is_record_type` takes 17 letters, or only 15 | `a_record_type_is_told_from_other_text`, `a_class_and_a_provider_are_told_from_other_text` | `:254`, `:243` |
| `is_record_type` takes digits | `validators_are_right_about_short_texts`, `a_record_type_is_told_from_other_text` | `:230`, `:254` |
| `parse_temp_ref` accepts a number with a leading zero | `the_numbers_of_a_temp_ref_are_read_as_built` | `right` (`k6_temp_refs.rs:352`) |
| it refuses the number 0; it accepts `+1`; it cuts the process, or the number, to 32 bits (four breaks) | the same | the same |
| it swaps process and number | the same and `a_temp_ref_is_read_as_built` | the same |
| it accepts any 64 characters as a session ID; it accepts 40 hex digits; it takes any other last part for `ledger` (three breaks) | `a_temp_ref_is_read_as_built` | the same |
| it refuses names with more than 40 characters before the `/` | `a_temp_ref_is_read_as_built`, `the_numbers_of_a_temp_ref_are_read_as_built` | the same |
| `temp_ref` builds a name for any session | `a_temp_ref_of_a_session_is_built_as_stated` | `name.is_none()` (`:190`), `name.is_some() == ..` (`:145`) |
| it builds one for any 64 characters; for 40 hex digits; it names the ledger when the session ID is not valid (three breaks) | the same | `:145`; `:190`; both |
| it swaps process and number; it leaves out the second `-`; it leaves out the `/` (three breaks) | `a_temp_ref_of_the_ledger_is_built_as_stated`, `a_temp_ref_of_a_session_is_built_as_stated` | `name.then(of).is_right()` (`:149`) |
| it writes the process twice | the same two | `number == next` in the stand-in (`:123`) |
| it gives no name at time 0 | the same two | `:145` |
| the word `ledger`, or the prefix, has another letter (two breaks; builder and parser share them) | the harness of the builder for the ledger and `a_temp_ref_is_read_as_built`; for the prefix also the one for a session | `:149`, `:352`; for the prefix also `:301` |
| the grammar in the harness allows a zero before another digit | the four `..._written_as_it_is_read`, `the_numbers_of_a_temp_ref_are_read_as_built` | `text.len() == digits.len() && ..` (`:196`), `:352` |

### The other harnesses that M1-9 touches

- **Before my change**, with the kernel of M1-9, the two harnesses that you named failed, each only at its `is_class` assertion.
- **A class as a part.** `a_record_path_is_read_as_built` and the two of `parse_ledger_path` verify after the change (first by themselves, then in the whole run).
- **The writers.** The 12 harnesses of K2 that reach `encode_with` and the one of K4 for the assembler verify within the limit, without any change to a harness. No harness of K4 reaches `Assembler::json_string`. The slowest is `an_array_of_four_bytes_comes_back`: 252.2 s in the whole run, 171.5 s in V-2.

## Lines for `verification/harnesses.txt`

After the last line of `k6_names`:

```
K6 k6_names::a_record_type_is_told_from_other_text
K6 k6_names::a_path_below_format_is_no_record_path
K6 k6_temp_refs::a_temp_ref_of_the_ledger_is_built_as_stated
K6 k6_temp_refs::a_temp_ref_of_a_session_is_built_as_stated
K6 k6_temp_refs::a_number_is_written_as_it_is_read
K6 k6_temp_refs::a_number_of_seven_digits_is_written_as_it_is_read
K6 k6_temp_refs::a_long_number_of_eight_digits_is_written_as_it_is_read
K6 k6_temp_refs::a_short_number_of_eight_digits_is_written_as_it_is_read
K6 k6_temp_refs::the_numbers_of_a_temp_ref_are_read_as_built
K6 k6_temp_refs::a_temp_ref_is_read_as_built
```

## What ARCHITECTURE 8.4 should say about K6

The whole paragraph, with the new parts in place of its last sentence ("Since packet M1-9 ..."):

> **K6 (names).** Validators accept exactly their grammar for every text of 0 to 6 bytes and for ASCII up to one character beyond the longest valid text (`is_remote_name` completely up to 8 characters; from 9 to 65 without the check for `..`). `is_class` accepts every word of 1 to 16 lower-case letters but `format` (FORMATS §3.0), `is_record_type` accepts `format` too, and `parse_record_path` refuses a path that is right but for the class `format`. Builders run with IDs of 40 and 64 characters that are open in their first two and last two places; that they refuse another length rests on the validator they call and on tests. Parsers are checked in two steps that an argument joins: `str::split_once` cuts every ASCII text of up to 176 characters at the first delimiter, and a parser is right about whatever pieces it gets. The name of a temporary ref is built right for every value of its three numbers, with whatever digits std gives for them. It is read right for every ASCII text of up to 21 characters as the nanoseconds and of up to 11 as the process and as the number, all three at once: every number that fits, and the first ones that do not. No harness shows that std writes a number of more than 8 digits right (the nanoseconds of a real name have 19; the property tests build such names and read them back). None reads three free numbers together with a session ID: the numbers are read before `ledger`, and the last part after three fixed numbers. No builder or parser is given text outside ASCII, and `session_id` has no harness.

The paragraph "All" says that the whole run takes about an hour. With ten more harnesses it took 114 min 4 s here, on a busy machine.

## Not done / known gaps

- `to_string` for numbers of more than 8 digits. With 9 digits the `u64` took 381 s, more than the five minutes that a harness should take, and the `u32` did not finish in ten minutes. A ninth digit adds a length and no new branch, so I stopped at 8. The 19 digits of a real name are out of reach. The hard part is to show that a division by 10,000 has only one result: that took 1.5 s for numbers of 24 bits, 85 s for 32 and 389 s for 40, and it did not finish in nine minutes for 64.
- No harness builds a name and reads it back in one step. I tried it with std as it is and a single digit left open: it did not finish in five minutes, because the solver does not get through `split_once` on a text whose length it does not know. The argument at the top of `k6_temp_refs.rs` joins the two steps, as for the other parsers.
- Longer parts than 21 and 11 characters are not run. They are numbers that are too large, or no numbers.
- `session_id` has no harness (out of scope), and everything ran on macOS only.

## Needs a decision

1. **The bound of the digits.** ARCHITECTURE 8.2 says of a stand-in with any answer that "the original then has a harness of its own". For the digits this harness ends at 8, below what the builder gets every day. I recommend to accept it, with the text above: it is std that prints an integer, and the property test reads every name back. The alternative is that the kernel writes the digits itself, in a way that the solver can follow. That would change the product for the sake of its checks, which D8 does not want.

## Out-of-scope observations

- No document of the specification spells out the name of a temporary ref. ARCHITECTURE 5.1 has only `refs/register/tmp/`, and the row of K6 in 8.3 refers to FORMATS 2 to 4. The harnesses follow the comment of `names::temp_ref`. One sentence in 5.1 would be enough.
- The packet refers to the report of M1-9, which is not in `docs/plan/reports`. I worked from the diff of `73c1ac4`.
- `.work/v3-out` holds the logs (`logs/whole.log` is the whole run), the script for the breaks (`mutate.py`) and their results (`mutants.tsv`). I deleted my build directories.
