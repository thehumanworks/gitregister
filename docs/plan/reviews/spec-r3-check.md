**No. Do not freeze format v1 for M1-4 and M1-6 yet.** The canonical encoding and session commit layout can stand independently. The correction and compatibility rules still need changes.

## Blocking

| Finding | Verdict | Remaining problem |
|---|---|---|
| **H7** | Open | [FORMATS §3.1](docs/spec/FORMATS.md#L97) limits `after` to “1 to 16”. [§3.2](docs/spec/FORMATS.md#L136) requires “every Void of the pair”. The seventeenth distinct Void makes correction permanently impossible. |
| **H6** | Partial | [FORMATS §3.0](docs/spec/FORMATS.md#L81) publishes newer known types “by the rule for its class”. A v2 Link need only retain `commit`. Without `session`, the reader cannot apply the privacy rule. Preserve unknown records locally and prohibit redistribution until understood. |
| **H4** | Partial | [ARCHITECTURE §5.3](docs/spec/ARCHITECTURE.md#L215) says a truncated capture “stands beside the earlier one”. If A grows into B, then the source returns exactly to A, the original manifest ID can recur. B still replaces A. The promised divergence cannot be represented that way. |
| **H3** | Closed, with a new contradiction | [FORMATS §3.3](docs/spec/FORMATS.md#L166) correctly rejects conflicting snapshot claims. [REQ-LEDGER-002](docs/spec/PRODUCT.md#L45) still promises two ledgers “always merge without conflict”. Restrict that promise to mutually compatible ledgers. |

**Void convergence.** For a fixed union, yes. A manual observation survives exactly when its own `after` contains every matching Void ID. Evaluate observations before grouping. Two manual observations covering different Voids cannot combine their acknowledgements.

The correction protocol nevertheless fails in three further ways.

- Two `unlink` operations for the same pair in the same second produce identical records. An intervening manual correction survives the second unlink.
- [ARCHITECTURE §4.3](docs/spec/ARCHITECTURE.md#L91) suppresses observations whose existing evidence “includes all of the new evidence”. Every manual observation has empty evidence. This suppresses the correction illustrated by [records.json lines 141–172](docs/spec/vectors/records.json#L141).
- [§5.6](docs/spec/ARCHITECTURE.md#L290) admits that other publishers can withdraw links. It omits their equivalent ability to restore a pair through a manual observation. `after` establishes neither authorship nor causal ordering. [§5.7](docs/spec/ARCHITECTURE.md#L296) also applies trailer fallback after removing voided links, without excluding withdrawn pairs.

**H1 — substantially closed.** The evidence combinations and origin requirements are exhaustive. Two remaining interpretation cases deserve explicit rules.

- `files:+1` and `forge:github:+7`. “Decimal without leading zeros” should explicitly require ASCII `[1-9][0-9]*`.
- A manual `after` naming a missing Void or one belonging to another pair. Specify structural acceptance separately from its effect.

[M1-4 acceptance 3](docs/plan/tasks/M1-4-records.md#L116) also miscounts the exhaustive test. Nine tag families plus second `files` and `rewrite` tags require **11**, not ten.

## Non-blocking for the format freeze

| Finding | Verdict | Remaining problem |
|---|---|---|
| **C1** | Closed | Ledger-only currency resolves the original replacement-chain problem. |
| **C2** | Partial | [§5.5 step 5](docs/spec/ARCHITECTURE.md#L265) permits a snapshot whose entry “is on the remote or selected”. An existing entry bypasses a subsequent `private` decision. Pending work also excludes detached HEAD. |
| **C3** | Closed in design | [REQ-SYNC-004](docs/spec/PRODUCT.md#L87) still says “the remote already has” the commits. Reference the designated code remote explicitly. |
| **C4** | Partial | [§5.5 step 7](docs/spec/ARCHITECTURE.md#L267) processes “each session to send”. A scrub leaving zero available snapshots needs an explicit remote deletion even when nothing is selected. |
| **C5** | Partial | [M1-5](docs/plan/tasks/M1-5-detectors.md#L60) says an oversized source line “is not an error”. [FORMATS §5](docs/spec/FORMATS.md#L210) requires stored lines to meet the limits. Invalid UTF-8 replacement also contradicts unchanged-byte guarantees. M1-5 test 13 requires the prohibited three-byte literal `abc`. |
| **C6** | Partial | [§5.3 step 5](docs/spec/ARCHITECTURE.md#L211) says “nothing is new: stop” using only the ledger. [§5.1](docs/spec/ARCHITECTURE.md#L169) requires completing a missing snapshot. Recovery must take precedence. |
| **H2** | Partial | [§5.2](docs/spec/ARCHITECTURE.md#L187) accepts a command containing “the word `git`”. `echo git` qualifies. `files:n` also cannot establish *which* files, as REQ-LINK-007 claims. |
| **H5** | Closed | §4 fixes the timestamp, identity, headers, message, modes and empty case. |
| **H8** | Partial | [FORMATS §6](docs/spec/FORMATS.md#L274) promises “the same for any order within a kind”. Sequential rewrites A→B and B→C need dependency-aware processing to achieve that. |

**Vectors.** I checked every requested entry individually. All **68 invalid records**, **8 invalid manifests** and **4 newer records** have the expected blob classification. The newer vectors lack paths, so they cannot establish envelope validity. M1-6 and its tree vectors are still unwritten.

**What would change my mind:** a correction rule that remains reversible without a finite acknowledgement ceiling, an implementable unknown-version publication contract, a defined repeated-snapshot identity rule, and permanent vectors demonstrating those decisions across merge orders.

Read-only review. No files changed or build executed.