VERDICT: BLOCK

One correctness defect and one missing milestone acceptance check. I found no disagreement between the version 1 record implementation and FORMATS §§1–3.

## Findings

### 1. Blocking — Raising the JSON depth limit permits a stack overflow

`crates/core/src/json/parse.rs:18,43,69` · `crates/core/src/json/mod.rs:17–28,93`

The parser uses an explicit stack, but destruction of `Json` values is recursive. The public parser accepts an arbitrary `max_depth` without an independent ceiling.

**Failing scenario:** Set `max_depth` to `usize::MAX`. Supply 100,000 opening brackets, `0`, 100,000 closing brackets and a trailing `x`. The input is well below 8 MiB. The parser builds the nested value, detects trailing data and recursively destroys the value before returning the error.

I verified the recursive destruction path in the compiled debug binary. Each nested array consumes approximately 240 bytes of stack during destruction. This example requires about 24 MB, exceeding the local 8 MB stack limit.

The normal transcript limit of 64 prevents this scenario. The public API does not.

**Fix:** Cap the effective depth at 64, as the canonical codec already does. Add regression tests with `usize::MAX` for valid deep documents and deep documents with trailing garbage. The existing test at `crates/core/tests/json.rs:376` exercises only the default limit and unfinished containers.

### 2. Major — K1 lacks the promised randomized property tests

`crates/kernel/tests/hex.rs:36–74` · `crates/kernel/tests/properties.rs:1`

ROADMAP M1 requires property tests for K1 through K7. ARCHITECTURE §8.3 explicitly requires larger randomized inputs under Cargo.

The hex tests exhaust individual bytes and ASCII pairs. The test named `every_length_round_trips` checks six lengths. Neither property-test target exercises K1 directly.

**Failing scenario:** A decoder that mistakenly accepts an uppercase digit only after 256 valid hex pairs could pass the dedicated hex tests.

**Fix:** Add seeded tests for arbitrary byte-array round trips and arbitrary strings compared with an independent lowercase-hex grammar. Include long strings with invalid characters at different positions.

### 3. Minor — Output limits are checked after potentially large allocations

`crates/kernel/src/canonical/writer.rs:96,113,121` · `crates/kernel/src/redact.rs:229–248`

Both writers can construct an entire escaped string before discovering that it exceeds the output limit.

**Failing scenario:** Encoding a string containing one million U+0001 characters with `max_bytes` set to 16 constructs approximately 6 MB of escaped output before returning `TooLarge`. The assembler has the same behavior.

The returned error is correct. The temporary allocation defeats the resource-saving purpose of a small limit.

**Fix:** Check the remaining budget while escaping, or calculate the escaped size with checked arithmetic before allocating. Preserve the assembler's existing guarantee that a failed append changes nothing.

### 4. Minor — The redaction debug test cannot detect a missing count

`crates/kernel/tests/redact.rs:181`

The assertion checks `shown.contains("14") && shown.contains('1')`. The first condition guarantees the second.

**Failing scenario:** A debug implementation that prints only `Redacted { len: 14, .. }` passes this assertion even though it omits the count.

**Fix:** Assert the complete fields `len: 14` and `count: 1` independently.

### 5. Minor — Two title tests have no requirement ID

`crates/core/tests/record_values.rs:508,544`

Both title derivation tests lack a requirement annotation. They are the only two unannotated tests among the 121 scoped tests.

**Scenario:** A requirement coverage report cannot associate either test with the behavior it verifies.

**Fix:** Add the applicable requirement IDs. The architect should confirm which requirement owns deterministic title derivation.

## Requirements checked

Status refers to the reviewed implementation layer. End-to-end behavior outside the requested scope remains unverified.

| ID | Status | Evidence |
|---|---|---|
| REQ-STORE-003 | Met | Identifier validators accept both 40- and 64-digit commit IDs. Repository operations are outside scope. |
| REQ-STORE-006 | Met | Strict canonical encoding, content-derived IDs and paths agree with the vectors. |
| REQ-STORE-007 | Not in this change | Concurrent Git writes and crash recovery belong to the shell. |
| REQ-LEDGER-001 | Met | Immutable record types and correction records. Append-only history checks are outside scope. |
| REQ-LEDGER-002 | Met | Sorted union, conflict detection and independently modeled merge properties. |
| REQ-LINK-001 | Met | Every Link requires one validated commit and session. |
| REQ-LINK-002 | Met | Session keys, provider grammar and derived session IDs agree with the vectors. |
| REQ-LINK-004 | Met | Evidence normalization produces identical records. Observation suppression belongs to the ledger layer. |
| REQ-LINK-006 | Met | Closed evidence rules tested across 20,480 combinations of kind, evidence and origin. |
| REQ-LINK-009 | Met | Manual `after` lists and Void records enforce their schema. Withdrawal decisions are outside scope. |
| REQ-REDACT-001 | Met | `Redacted` has private fields and controlled construction. No external constructor or mutable byte accessor found. Git object writing is outside scope. |
| REQ-REDACT-002 | Met | Replacement produces the specified markers. Detector coverage is outside scope. |
| REQ-REDACT-003 | Not in this change | Custom detector configuration is outside scope. |
| REQ-REDACT-004 | Not met | Replacement and JSON preservation tests pass, but the configurable JSON reader has the stack-overflow defect in finding 1. |
| REQ-PRIV-005 | Met | Known ledger schemas reject free-text fields and omit manifest titles. |
| REQ-NFR-001 | Met | Standard library and workspace dependencies only. |
| REQ-NFR-002 | Met | Both crates retain `forbid(unsafe_code)`. |
| REQ-NFR-006 | Not in this change | Errors examined contain static descriptions and offsets. Command logging is outside scope. |
| REQ-NFR-007 | Met | Unknown types and newer versions receive the specified envelope checks. Retention and publication are outside scope. |
| REQ-NFR-008 | Not met | The canonical codec has a hard depth ceiling. The tolerant JSON reader lacks one. |
| REQ-VER-001 | Not met | Recursive destruction is reachable through the public JSON parser with caller-supplied limits. |
| REQ-VER-002 | Met | Reviewed logic is pure and has no external I/O or hidden state. |

## Questions for the architect

1. **Should manifest title construction enforce redacted input?** `crates/core/src/record/manifest.rs:23,93` accepts arbitrary strings. A caller can encode an unredacted prompt as a title without constructing `Redacted`. I found no Git write in scope. I recommend requiring redacted input when deriving titles for new captures, while retaining separate validation for existing manifests.

2. **Should SHA-256 debug formatting conceal buffered input?** `crates/kernel/src/sha256.rs:32–36` derives `Debug` over a partially filled message block. Formatting that state exposes input bytes. I recommend removing the derived implementation or printing only the buffered length. I found no logging call in scope.

## Verification evidence

- **121 tests passed**, zero failed or ignored, using the existing scoped test binaries.
- Independently verified all 214 SHA-256 vectors, canonical vector consistency, session IDs, record hashes, record paths and snapshot projections.
- Confirmed the changed record vectors followed specification revisions that preceded the record implementation. No weakened expectations or loosened crate lints found.
- Confirmed the reviewed files match the supplied diff.

The read-only sandbox prevented a fresh Nix build because it denied access to the Nix cache lock. I did not run the full gate, deliberately trigger a stack overflow, or review `verification/proofs`. No files were modified.