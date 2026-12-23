VERDICT: BLOCK

The private-key detector violates the linear-time requirement. I also found a mismatch between the public detector API and the grammar, and a gap in the JSON preservation tests.

I verified that all 33 in-scope files match the supplied diff. All 46 relevant tests passed using the existing debug binaries. I did not rebuild them or run the full gate. No files were modified.

## Findings

### 1. Blocking — Private-key detection takes O(n log n) time

**`crates/core/src/detect/private_key.rs:17–23`**

The detector collects every closing delimiter, then performs a binary search over that collection for every opening delimiter.

**Failing input:** Repeat a minimal valid private-key opening delimiter followed immediately by a valid closing delimiter, with an empty body, `n` times.

There are `n` opening delimiters and `n` closing delimiters. Each opening requires a binary search of the entire closing-delimiter collection. This gives O(n log n) work before sorting findings.

DETECTORS §1 explicitly requires linear detection. Its logarithmic exception applies to sorting findings for replacement.

**Fix:** Keep a cursor into the ordered closing delimiters. Advance it past delimiters that precede the current opening. Both sequences advance monotonically, so each delimiter is visited a bounded number of times.

Add a regression test that counts comparisons as the number of blocks increases. The existing fixed-size performance test at `tests/detect.rs:581–659` cannot distinguish these complexity classes.

### 2. Major — Custom detection returns spans that are not occurrences

**`crates/core/src/detect/custom.rs:218–240`**  
**`crates/core/src/detect/mod.rs:112–116`**

The public `scan` function promises all findings, unmerged. DETECTORS §4 requires every occurrence of each configured literal and environment value.

The matcher deliberately drops shorter matches ending at the same position. It also extends an earlier finding when three occurrences overlap.

**Failing input:** Configure a literal consisting of four identical lowercase letters. Search six repetitions of that letter.

| Expected spans | Actual spans from the code |
|---|---|
| `[0,4)`, `[1,5)`, `[2,6)` | `[0,4)`, `[1,6)` |

The second reported span contains five bytes. The configured literal contains four.

The final replacement covers the correct bytes in this example. The individual findings are incorrect.

Two tests explicitly require this shortcut at `tests/detect.rs:426–427` and `tests/detect.rs:486–487`.

**Fix:** Return exact occurrences from `scan`. Keep the memory optimization in a separate internal path that produces merged replacement spans. Test the two contracts separately.

### 3. Major — The caller can remove the JSON depth protection

**`crates/core/src/redaction.rs:12–17,183–193`**

Both parsing attempts accept the caller's `max_depth` without enforcing the transcript ceiling of 64.

The JSON walker itself is iterative. However, the returned `Json` tree has recursive destruction, as documented in `crates/core/src/json/mod.rs:16–17`.

**Failing scenario:** Supply `max_depth = usize::MAX` and a line containing 100,000 nested arrays around a scalar. The parser accepts the nesting and the redaction function subsequently drops a recursively nested tree.

I verified the unrestricted recursion path by inspection. I did not execute a stack-overflow reproduction. The normal transcript limits prevent this case.

**Fix:** Enforce the transcript depth ceiling on both parsing attempts, while allowing callers to request smaller limits. Add a test using an excessively permissive caller limit and deeply nested input.

### 4. Minor — The JSON preservation property accepts loss of unrelated text

**`crates/core/tests/redaction_properties.rs:819–848`**

The helper accepts any change to a string if `scan` finds at least one secret in the original string.

**Failing test scenario:** Construct a JSON string containing a harmless prefix, a synthetic token and a harmless suffix. An implementation that replaces the entire string with a single marker would satisfy this helper, even though it deleted both harmless parts.

The helper also accepts any key ending in `authorization`, whereas the grammar requires the exact name or a hyphen before that suffix.

**Fix:** Compare the complete decoded string against an independently constructed expected replacement, including the unchanged prefix and suffix. Apply the exact JSON member-name grammar.

### 5. Minor — Some test failures print the detected value

**`crates/core/tests/redaction.rs:107,195,252–253`**

These assertions include the input value or complete input line in their failure messages. This contradicts M1-5 acceptance criterion 11 and the file's opening comment.

**Failing scenario:** A regression in whole-member redaction makes the assertion at line 107 fail. The failure message includes the synthetic password value.

**Fix:** Report the case index, kind and expected span length. Keep the input out of the assertion message.

## Requirements checked

| ID | Status | Evidence |
|---|---|---|
| REQ-REDACT-001 | Met | Within the reviewed scope, both entry points return `Redacted` through kernel replacement and assembly. Git object writers are outside this review. |
| REQ-REDACT-002 | Met | All 17 built-in kinds have fixtures. The detector suites passed. I found no confirmed missed match against the written built-in grammar. |
| REQ-REDACT-003 | Not met | Literal validation and environment-value skipping are implemented. Exact occurrence reporting violates DETECTORS §4, as described in finding 2. |
| REQ-REDACT-004 | Not met | Private-key detection exceeds linear search complexity. Caller-supplied depth limits also leave recursive destruction unbounded. |
| REQ-REDACT-005 | Not in this change | The report metadata exists. The command is scheduled for M2. |

The seeded stability properties passed, including 60,000 generated text cases and 12,000 transcript cases. I found no confirmed second-pass counterexample or structure change in an accepted JSON line.

## Questions for the architect

1. **Should JSON authorization values receive the assignment-word exceptions?** DETECTORS §3 line 88 says the exceptions apply to JSON member values, except the first. Line 103 excludes rows 1–13. The test at `tests/redaction.rs:236` requires the string spelling of `null` under an authorization key to be redacted. I recommend explicitly stating that authorization values follow row 12 alone.

2. **Should reclassification preserve secret-name evidence from the original line?** Consider an over-limit JSON environment entry whose `name` is a long configured literal ending in `PASSWORD`, and whose `value` is an ordinary short string. Replacing the name can bring the line under the JSON limit. The subsequent JSON pass sees a marker instead of the original name, so it cannot recognize the environment entry. The specified text-first processing permits this outcome. I recommend adding an explicit fixture and documenting the limitation if it is intentional.