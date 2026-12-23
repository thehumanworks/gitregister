PACKET: M1-8-review-fixes
STATUS: done
REQS: REQ-NFR-008, REQ-REDACT-001, REQ-REDACT-002, REQ-REDACT-003, REQ-REDACT-004, REQ-LEDGER-002, REQ-LEDGER-003, REQ-NFR-007, REQ-STORE-006, REQ-QUERY-001

All 13 items are in. One thing needs the architect before `scripts/gate full`: three line numbers in `verification/mutants-accepted.txt` (see "Needs a decision").

## What changed

1. **JSON depth.** `json::parse` uses the smaller of `max_depth` and 64. The reason is in the doc comment of `Limits::max_depth`. `redaction.rs` is unchanged, and both of its parses are covered.
2. **Private keys.** `private_key.rs` walks the begin lines and the end lines with one cursor each. The result is the same as before.
3. **`scan` and the matcher.** The doc comments now say what DETECTORS section 4 says. I read the code against each clause; none is broken, so no code changed.
4. **JSON preservation property.** The test builds the whole expected document and compares it, keys included. It has its own member-name rule, references, exceptions, merge and marker text, and takes only the findings inside a string from `scan`. A second property, `a_secret_goes_and_the_text_around_it_stays`, plants known secrets and takes nothing from the detectors.
5. **Failure messages.** They give the number of the case, kinds, places and lengths. Besides the three lines named, I fixed the same in the rest of `redaction.rs`, in `redaction_properties.rs` (three generators printed their input), in `detect.rs`, and in the kernel's `redact.rs` and `prop/redact.rs`.
6. **Known limit.** `known_limit_a_replaced_name_no_longer_gives_its_value_away` in `redaction.rs`. It also shows that the value goes when the line is one byte within the limit.
7. **`format` is not a class.** Such a path is refused with `Shape`. FORMATS section 3.0 makes the path itself invalid, whatever the blob is; `NotAtItsPath` would mean that the record was read and belongs elsewhere. The property over arbitrary trees now also tries this class, and checks that no accepted tree has a file where a directory is.
8. **Tree vectors.** `result` must be `null` or an array. A non-empty result is read through `SessionTree::read`, and its snapshots, manifests and transcripts are compared. No hash digits are left in either vector test: the valid tree is what more than half of the invalid cases have in common, and the expected path is the one file that differs (`tests/support/trees.rs`). `ledger_vectors.rs` had the same pattern and is fixed; `record_vectors.rs` and `session_tree.rs` do not have it.
9. **Title tests.** Both have `// REQ-QUERY-001`.
10. **K1.** Two properties of 10,000 cases each in `crates/kernel/tests/properties.rs`.
11. **Redaction debug test.** `len` and `count` are asserted each by itself, and the text and its bytes are not in the output.
12. **`Sha256`.** `Debug` prints `Sha256 { bytes: 7, .. }`.
13. **`UnionError` has a `Display`.** It escapes the key. **`RecordError::Encoding` is removed**: no value that the types accept can reach it. The five places that used it return a private `Rule("it has no canonical form; please report this as a bug")`, because pure code cannot panic. A test encodes the largest record of every kind.

## Evidence

- `scripts/gate fast`: `RESULT: PASS`. The first run was red in `cargo fmt`, only on files of `crates/host` (another agent's work); a later run passed.
- `cargo test -p register-core -p register-kernel`: 241 passed, 0 failed, with the vectors unchanged.
- **Mutation testing** of the 11 changed source files, in a scratch copy: 300 mutants, 265 caught, 30 do not compile, 2 time out (endless loops in `Matcher`), 3 survive. The three are the equivalent ones in `compress` that are already accepted, now on other lines.
- **Long runs** (release build, scratch copy), all without a failure: 4,000,000 and 3,000,000 cases of the two JSON properties, 300,000 of the private-key property, 1,000,000 of the literals property.
- **Time of the core suite**, sum over its test programs, start of the packet and now: 39.1 s and 39.5 s without optimisation; 6.1 s and 6.4 s with the `opt-level = 1` that `Cargo.toml` has now. Kernel: 1.2 s and 3.5 s; 0.2 s and 0.7 s.

### New tests that fail on the starting code

| Item | What happens |
|---|---|
| 1 | 65 levels are accepted; both small-stack tests end with a stack overflow (SIGABRT) |
| 7 | the vector case, the test in `ledger.rs` and the property over arbitrary trees fail (shown by taking the fix out) |
| 12 | the test fails when `Debug` shows the block or the state, as the derived one did |
| 13 | the `Display` test does not compile without the `Display` |

### Changed tests: how I showed that they can fail

| Item | What I broke in a scratch copy | Old test | New test |
|---|---|---|---|
| 4 | a plain string with a finding is replaced whole by one marker | passes | fails |
| 4 | any key that ends in `authorization` counts as the header | passes | fails |
| 5 | redaction finds nothing; environment entries are ignored; the matcher forgets shorter texts | not run | tests fail; I searched the output for the inputs and found only kinds, places and lengths |
| 8 | a changed copy of the vectors: `false` for `null`; one changed character in a transcript; a missing transcript | passes (all three) | fails (all three) |
| 8 | the ledger reader names the next path in its error | not run | fails |
| 11 | `Debug` of `Redacted` without `count`; with the length as `count` | passes (both) | fails (both) |

Item 9 changes comments only; the trace script accepts them.

### New tests that pass on the starting code

Items 2, 3, 6 and 10, and the record test of item 13, test behaviour that did not change, so acceptance 1 cannot hold for them as written. Broken by hand, each of these was caught by the new test:

- **Item 2:** not advancing the cursor, or using up an end line.
- **Item 3:** joining occurrences that do not touch, the wrong kind for equal texts, forgetting shorter texts, the kind of the last instead of the first.
- **Item 6:** treating a marker as a secret name.
- **Item 10:** an upper-case digit in `encode`; an odd length, `A` to `F` or `g` in `decode`; a length that is ignored; the empty text.

I did not break anything by hand for the record test of item 13. It shows that the largest values encode, not that every value does; the rest of that argument is reading the constructors.

## Not done / known gaps

- Kani and `scripts/gate full` were not run. `Sha256` changed in its `Debug` only.
- The kernel's K4 properties (`crates/kernel/tests/prop/redact.rs`) still print the smallest failing case, which is random text. That is what their shrinking is for, so I left it.
- Nix sees only tracked files. New ones to stage: `crates/core/tests/detect_properties.rs`, `crates/core/tests/support/trees.rs` and this report.

## Needs a decision

1. **`verification/mutants-accepted.txt` needs new line numbers**, or the mutation step of `scripts/gate full` is red. The new `Debug` moved `compress` down by 12 lines in `crates/kernel/src/sha256.rs`: `158:30` is now `170:30`, `165:32` is `177:32`, `165:42` is `177:42`. The reasons stay true.
2. **`UnionError` has no `impl std::error::Error`**, which the other kernel errors have. The packet allows only the `Display` impl in `union.rs`, so I left it out. It is one line if you want it.

## Out-of-scope observations

- `names::parse_record_path` in the kernel still accepts `format` as a class; the rule is in `crates/core/src/ledger/tree.rs`. A second caller of that function would need the check too.
- `the_cases_have_what_the_properties_are_about` in `crates/core/tests/session_tree_properties.rs` has no requirement comment.
- The packet lists REQ-VER-003 for the K1 properties. That requirement is about Kani, so the tests carry REQ-STORE-006 and REQ-VER-002, like the other kernel properties.
