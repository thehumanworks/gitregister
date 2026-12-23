**Recommendation: revise version 2 before implementing it.** The stability argument is false for escaped quotes. I found counterexamples to REQ-REDACT-004 involving both overlapping and adjacent spans. The specification also needs to reconcile its linear-time requirement with the kernel's sorting contract.

This is a read-only review of the specification. I did not inspect the version 1 implementation or modify files.

## 1. Stability

All examples below use literal characters, including backslashes. Spans are zero-based, half-open byte ranges.

### A. A literal consumes the opening quote

| | Value |
|---|---|
| Input | `token=\"abcd` |
| Configured literal | `"abc` |
| First-pass spans | `literal [7,11)`, `assignment [8,12)` |
| First output | `token=\[REDACTED:literal]` |
| Second-pass spans | `assignment [6,7)` |

The remaining backslash becomes an unquoted value. None of the cut exceptions covers it.

The same failure exists in row 12.

| | Value |
|---|---|
| Input | `authorization=\"abcd` |
| Configured literal | `"abc` |
| First-pass spans | `literal [15,19)`, `authorization [16,20)` |
| First output | `authorization=\[REDACTED:literal]` |
| Second-pass spans | `authorization [14,15)` |

Touching spans also suffice. With input `token=\\\\"abcd` (four backslashes) and literal `\\\"` (three backslashes and a quote), the first spans are `[7,11)` and `[11,15)`. The output and second-pass finding are identical to the first example.

### B. A literal consumes the closing quote

| | Value |
|---|---|
| Input | `token=\"true\"xyz` |
| Configured literal | `"xyz` |
| First-pass spans | `literal [13,17)` |
| First output | `token=\"true\[REDACTED:literal]` |
| Second-pass spans | `assignment [8,13)` |

Originally `true` is exempt. The closing backslash becomes part of the cut value, making it `true\`, which is no longer exempt.

**The underlying mistake** is in [DETECTORS.md:30](docs/spec/DETECTORS.md#L30). A value can grow when replacement destroys a delimiter. The stability argument assumes it can only shrink.

I recommend treating a recognized quote and its preceding backslashes as one indivisible delimiter when determining replacement boundaries. Specify that interaction explicitly and test every escape depth from zero through seven, at both ends of exempt and non-exempt values.

### Remaining rules

| Rules | Assessment |
|---|---|
| 1 | A surviving complete begin delimiter already caused a finding. A marker cannot manufacture one. Specify the greedy matching issue below. |
| 2–6, 9, 11 | Marker insertion cannot create their required character sequences or a new ordinary left boundary. |
| 7, 10 | Rule 3 prevents removal of a disqualifying following character from creating a match. |
| 8 | Rule 3 protects both boundaries. Its required row 7 finding cannot survive the first pass. |
| 12 | Proper prefixes of a scheme remain schemes. The escaped opener is the exception above. |
| 13 | Cutting the password removes the required following `@`. |
| 14 | The cut exceptions cover ordinary shortening of exempt values. Escaped delimiters invalidate that argument. |
| Literals and env | An exact occurrence cannot be created without crossing a marker, which rule 1 forbids. |

These conclusions assume every candidate start is examined, including those inside exempt values, and that escape boundaries use literal suffix matching. I found no additional counterexample from swallowing a separator, LF, scheme space or ordinary stopper under those interpretations. This is a manual analysis, not an exhaustive proof.

## 2. Coverage priorities

I would add positive coverage fixtures for these ordinary credential representations, in this approximate order. The ranking is engineering judgment, not measured transcript frequency.

| Priority | Representation | Recommended scope |
|---|---|---|
| 1 | Environment and configuration names ending in `DB_PASS`, `DB_PWD`, `CLIENT_SECRET_KEY` | Add explicit credential-name suffixes. Avoid bare `PWD`, which commonly means the working directory. |
| 2 | JSON environment entries such as Kubernetes `name`/`value` objects | Apply the existing secret-name grammar to the paired name and string value. |
| 3 | Package registry and model-hosting credentials | Add documented, provider-specific grammars for npm, PyPI and Hugging Face tokens. |
| 4 | Short passwords in explicit password flags and configuration fields | Reconsider the six-byte exemption for high-confidence password names. |
| 5 | Stripe test credentials | Include test keys if the product intends to protect credentials for non-production environments. |

## 3. Noise

| Common text | Problem | Smallest defensible change |
|---|---|---|
| `const token = await getToken()` | Redacts `await` | Preserve a syntactically recognized expression in a known source-language context. |
| `token: Option<String>` | Redacts `Option` | Recognize type annotations in a known type context. |
| `Authorization: Bearer $TOKEN` | Removes the variable reference needed to reproduce the command | Preserve validated shell references in known shell contexts. |
| A PEM begin delimiter quoted in documentation | May erase the rest of a large text unit | Distinguish delimiter lines from inline mentions where the input format establishes that distinction. |

I would avoid global exemptions for `await`, `Option` or arbitrary identifier-shaped values. In unrestricted text, these can also be actual credentials. There is no universally safe lexical distinction.

## 4. Ambiguities to settle

- **Row 1.** Does greedy `{0,40}` reserve the mandatory `PRIVATE KEY` suffix? Must delimiters occupy complete lines? Must the end label match the begin label? Where exactly does the 16,384-byte window begin?
- **Escapes.** Does `\\n` establish a boundary regardless of backslash parity? I recommend literal suffix matching. Parity introduces another stability dependency.
- **Scanning.** Must detectors examine starts inside their own previous matches and exempt values? Specify all starts, with cached endpoints.
- **Quotes.** Does row 12 consume closing escape backslashes? Does a backtick close a backtick opener? Its current stopping list says otherwise.
- **Blanks.** Does a ninth blank invalidate a match or become part of the value? Does trimming include tabs?
- **Assignments.** Does an empty quoted value terminate matching or fall through to another value grammar? Can the flag separator combine with the surrounding eight-blank allowances?
- **References.** How can an ordinary unquoted value start with `<` when `<` is expressly excluded from that grammar?
- **JSON.** Do all §3 exemptions apply to string members? Does structural authorization use the complete decoded string even across line breaks and quotes?
- **Characters.** Define whitespace, `\s`, case folding and CRLF handling explicitly.
- **Configuration.** Define invalid UTF-8 environment values, duplicate entries, excess entries and the tie order between `literal` and `env`.
- **Fixtures.** The blanket negative-fixture requirements in §5 cannot apply identically to every detector. Row 8 has no fixed prefix, for example.

## 5. Bounded work

Three straightforward implementations violate the intended bound.

| Input family | Cost | Remedy |
|---|---|---|
| Repeated `token=token=…` | Quadratic if each candidate scans to the end | Cache the next terminator for each value grammar. |
| Repeated `authorization:authorization:…` | Quadratic for the same reason | Cache the next header terminator. |
| Many independent findings | Comparison sorting costs `O(s log s)` | Emit ordered spans and merge ordered streams, or use bounded integer sorting. |

Also require constant-time marker membership and character-boundary checks. Searching the complete marker list for each candidate can become quadratic.

[ARCHITECTURE §8.3, K4](docs/spec/ARCHITECTURE.md#L1) explicitly permits `s log s`. REQ-REDACT-004 requires bounded work per input byte. Settle whether that requirement covers the complete operation. I recommend that it does.

**What would change my mind:** a revised delimiter rule that resolves both counterexample families, a precise scanning contract, and generated two-pass tests combining every detector with arbitrary valid literals, existing markers, escaped delimiters and touching spans. Until then, I would keep version 2 unaccepted.