# Design review 2

**Do not freeze format version 1 yet.** I would allow M1-1 and M1-3 to proceed with small contract corrections. I would hold M1-2’s redaction interface and M1-4’s record model until the issues below are settled.

The most expensive mistakes to fix later concern snapshot replacement, publication eligibility, deletion and the meaning of evidence. Once clients exchange immutable records, changing those semantics requires compatibility rules for records already published.

I reviewed all the requested documents, the four available M1 packets, all seven vector files and the relevant quality gates. I independently checked the vector encodings and hashes without using the generator. I also checked the installed Git 2.56.1 documentation and ran read-only configuration experiments. I did not modify files, run the build or test live remotes.

## 1. Critical findings

### C1. Merging session trees can resurrect replaced snapshots

**Review 1 #7 · [FORMATS §3.3](docs/spec/FORMATS.md#L138) · [ARCHITECTURE §4.4](docs/spec/ARCHITECTURE.md#L109) · D14**

The two documents define different replacement algorithms.

Consider three consecutive captures.

| Snapshot | `replaces` | Resulting session tree |
|---|---|---|
| A | `[]` | A |
| B | `[A]` | B |
| C | `[B]` | C |

An offline clone still holds A. It merges its session tree with C.

- FORMATS considers A obsolete because the ledger still contains B.
- ARCHITECTURE considers A current because neither snapshot present in the merged tree replaces A.

The result depends on merge order. A deleted intermediate snapshot has taken essential replacement information with it.

**Recommendation:** make the validated ledger the sole authority for snapshot currency. Define session-tree merge as union of available content, filtered by the complete replacement and tombstone information in that ledger. A missing current snapshot is unavailable. It must never cause an older snapshot to become current.

This also requires a decision about incomplete ledgers and separate transcript remotes.

### C2. Publication can disclose private sessions and unrelated work

**Review 1 #3 · [ARCHITECTURE §5.5](docs/spec/ARCHITECTURE.md#L227) · REQ-PRIV-004/005 · REQ-SYNC-004**

The selection algorithm applies privacy restrictions to SessionEntry records, but selects Links and Voids solely by commit reachability.

Consequently, `private <session>` can still publish the session key, provider, observation time and evidence. A mixed-scope session has the same problem.

There are three further disclosure paths.

- A session linked to a public commit can subsequently grow to include unrelated, unpublished work. The original link makes later snapshots eligible.
- Step 6 pushes a union of session snapshots. Eligibility of one snapshot does not establish eligibility of every snapshot in that tree.
- The provider metadata grammar accepts arbitrary strings such as `Customer acquisition plans` or `src/private/client.rs`. Removing `title` does not establish the no-free-text guarantee.

**Recommendation:** define publication eligibility for each record and each snapshot. Apply private and mixed-scope restrictions before selecting anything concerning a session. Build the outgoing session tree from the permitted snapshots. Specify the provenance and permitted values of metadata fields.

The user also needs a clear warning about continuing sessions whose transcripts have already been approved for sharing.

### C3. Separate ledger and transcript remotes have no complete protocol

**Review 1 #2, #3, #5 · [ARCHITECTURE §5.5–5.6](docs/spec/ARCHITECTURE.md#L222)**

Step 4 selects nothing on a transcript-only remote. Step 6 refers to “the ledger remote's content”, but the configuration does not identify that remote.

Consider a public code remote, an internal code remote and a restricted transcript remote.

Which ledger authorizes the transcript upload? Which ledger supplies the current snapshot set? Which one must receive a tombstone before deletion? What happens when one is unavailable?

There is a direct requirements conflict too. REQ-SYNC-004 requires the destination to contain the relevant code commits. The dedicated transcript repository described by REQ-SYNC-002 need not contain any code.

**Recommendation:** explicitly associate a transcript destination with its authorizing ledger and code repository. Define the publication dependency, failure states, deletion propagation and retry order. Require the exact SessionEntry to have been published successfully before sending its transcript.

### C4. Purge and scrub can be undone by subsequent synchronization

**Review 1 #5 · [FORMATS §3.4](docs/spec/FORMATS.md#L140) · [ARCHITECTURE §5.6](docs/spec/ARCHITECTURE.md#L241)**

Several cases remain undefined.

- An offline client reads the ledger before a purge, then observes the deleted session ref and recreates it using an expected-absent update.
- A scrub replaces the local capture but leaves another machine’s divergent snapshot containing the same secret.
- A scrub produces identical content and metadata. Tombstoning the old snapshot can also tombstone the intended replacement.
- After purge, a later scan finds the original source file and attempts to capture it again.
- A transcript-only remote has no ledger through which to communicate a tombstone.

D14’s delete-then-create fallback also loses the concurrency protection provided by an expected-old-value update.

**Recommendation:** define purge as permanently suppressing capture, display and publication for that session identity. Define scrub over every affected current snapshot. Specify how unavailable content and unchanged results are handled. Use atomic publication where supported and explicitly limit the guarantee elsewhere.

Parentless commits remove reachability through session history. They do not guarantee immediate physical deletion from Git packs, tracking refs or backups.

### C5. Redaction still cannot satisfy its stated guarantees

**Review 1 #6 · [ARCHITECTURE §6](docs/spec/ARCHITECTURE.md#L266) · REQ-REDACT-002..004**

Four concrete contradictions remain.

1. **Byte preservation.** Compact JSON serialization changes whitespace, escaping and sometimes line endings outside detected spans. REQ-REDACT-004 promises those bytes remain unchanged.
2. **Idempotence.** Configure literals `abc` and `x[RED`. Redacting `xabc` produces `x[REDACTED:literal]`. The second pass now matches `x[RED`. Neither configured literal occurs inside a marker.
3. **Detection context.** Scanning individual decoded strings loses the relationship between a JSON key such as `API_TOKEN` and its value. Line-by-line scanning also cannot recognize ordinary multiline PEM blocks without state.
4. **Readable output.** A valid input line under 8 MiB can exceed the reader’s limit after escaping or marker expansion, while remaining below the 32 MiB transcript limit. The product can store a transcript its own adapter cannot read.

**Recommendation:** specify preservation of decoded JSON values and structure, byte preservation for plain text, stateful detection where required, marker-boundary behavior, and limits for both source and serialized lines.

The type barrier establishes that replacement was invoked. It cannot establish that detection ran or that every relevant text unit was supplied.

### C6. One `fast-import` run is not a local transaction

**Review 1 #8 · [ARCHITECTURE §5.1, §5.3](docs/spec/ARCHITECTURE.md#L159) · D15**

Git’s `fast-import` documentation explicitly describes independent ref updates and continuing after a failed update.

There is an additional implementation problem. Replacing a parentless session commit is normally a non-fast-forward update. `fast-import` ordinarily refuses such updates unless forced.

A crash can therefore leave a SessionEntry without its session ref, or the reverse. The recovery rule in §5.3 then risks stopping early because the snapshot already exists.

**Recommendation:** use `fast-import` to construct objects, then publish related refs using a single `update-ref --stdin` transaction with expected old values. Retain the event until every required postcondition holds. Specify recovery for an interrupted transaction, stale lock and missing capture marker.

## 2. High-severity format issues

### H1. Link evidence needs an exhaustive validity table

[FORMATS §3.1](docs/spec/FORMATS.md#L67) currently mixes minimum requirements with optional examples. Two reasonable validators will disagree.

| Case | Unresolved rule |
|---|---|
| `agent` with `env`, `tool-commit` and `trailer` | Is `trailer` forbidden? |
| `agent` with `env` and `scan` | A scan has no committing environment under §5.2. |
| `assisted` with `files:1` and `files:2` | Different tags are unique, but the observation gives two counts. |
| `rewritten` with `rewrite:amend` and `files:2` | “Exactly one rewrite tag” permits two readings. |
| `derived` with only `trailer` and an origin | Is the origin optional or prohibited? |
| `derived` with `forge:github:001` | Leading zeros are prohibited for `files`, but unspecified here. |
| An edit affecting 100,000 paths | The decision function produces evidence the format cannot represent. |
| A rewrite with identical old and new IDs | The format prohibits it. The processing rule needs to skip it. |

Define an exhaustive allowed set, cardinality and origin requirement for each kind. Require canonical decimal spelling for every numeric tag.

Also define whether the eight-tag limit applies only to individual observations. An evidence union can exceed eight tags.

### H2. Attribution still confuses coincidence with evidence

**Review 1 #9, #10 · [ARCHITECTURE §5.2](docs/spec/ARCHITECTURE.md#L167)**

A session runs `cargo test` for two minutes. During those two minutes a human commits an unrelated file in the same worktree. The specified algorithm records an `agent` link because `tool-commit` holds.

Two concurrent shell calls can produce two false agent links. A human can also revert an agent’s edit and later commit their own change to the same path, producing false `assisted` evidence.

The generic transcript does not require enough information to establish that a shell command actually invoked Git or produced the particular commit.

**Recommendation:** distinguish observed commit execution from temporal overlap. Require session-specific process or tool evidence for `agent`. Treat weak file and timing evidence as candidates unless the product explicitly accepts heuristic attribution.

The absolute prohibition on false attribution in REQ-LINK-007 cannot be met by the current inputs.

There is a related policy issue. A patch-equivalence candidate can become a `derived` link through `resolve --write`, after which `linked` accepts it. Define exactly when a candidate becomes confirmed and which evidence qualifies for policy.

### H3. SessionEntry does not fully bind the ledger to the manifest

[FORMATS §§3.3–4](docs/spec/FORMATS.md#L118) and [ARCHITECTURE §5.8](docs/spec/ARCHITECTURE.md#L253) require matching IDs but do not specify an exact equality check between the ledger entry and the projection of the manifest.

Two individually valid SessionEntries can claim the same snapshot ID while disagreeing about `scope`, `replaces`, sizes or counts. They occupy different content-addressed paths and merge successfully.

This matters even before fetching content. An inconsistent entry can change snapshot currency or eligibility.

**Recommendation:** require exactly one distinct body per `(session, snapshot)` and require `manifest.entry() == ledger_entry` whenever the manifest is available. Report inconsistent claims as integrity failures.

The validity of a hash reference alone cannot establish that the other metadata is true.

### H4. Snapshot identity and incremental capture are underspecified

A capture includes `replaces` in its manifest hash. Recapturing unchanged content with the prior snapshot added to `replaces` creates another snapshot. Repeating this operation can create an unlimited chain.

The architecture mentions a source digest cache, but does not define how to recover the same decision after losing that cache or changing redaction settings.

Other unresolved cases include:

- More than 16 predecessors.
- Missing, cyclic or cross-session replacement references.
- Truncated or rotated source transcripts.
- A session with no timestamped entries, although `ended` is required.
- The distinction between a continuation and a divergent capture.
- Deterministic title extraction, truncation and control-character handling.

**Recommendation:** specify the unchanged-content decision before constructing replacement edges. Define direct predecessors, their validation, and the behavior of incomplete graphs. Make the replacement history independent of local caches.

### H5. Session commits are not deterministic as specified

[FORMATS §4](docs/spec/FORMATS.md#L156) specifies the commit date as “the manifest's `ended` time”. A divergent tree contains multiple manifests.

It also leaves the timezone, final message newline, empty snapshot set and permitted extra tree entries unclear.

Define exact commit bytes, including a deterministic timestamp selection such as maximum `ended`, UTC offset, message termination, permitted modes and tree shape. Define whether an empty session deletes its ref.

### H6. Unknown record versions and ledger paths need a compatibility contract

**Review 1 #17 · [FORMATS §3](docs/spec/FORMATS.md#L63)**

A newer record must be preserved without interpretation, but its path is derived from interpreted fields. A future record type may require a path that the current kernel rejects.

There is also a policy problem. An older client cannot safely determine whether an unknown record changes deletion, privacy or link validity.

**Recommendation:** define a stable envelope and extensible path convention now. Specify separately whether an older client may retain, merge, redistribute, interpret or use such records for policy decisions.

A client should report affected checks as incomplete when it cannot establish their outcome.

The ledger layout also lacks an efficient reverse lookup from a session to its commits. That affects AgentSession `links`, session queries and publication selection. I would specify a rebuildable local reverse index before considering redundant immutable ledger paths.

### H7. Void semantics and observation identity need clarification

**Review 1 #4 · [FORMATS §§3.1–3.2](docs/spec/FORMATS.md#L106)**

- An irreversible Void prevents a subsequent manual correction of the same commit/session pair. The proposed instruction to “accept the link” describes no available operation.
- A voided link may return through trailer fallback unless the Void also suppresses fallback results.
- REQ-LINK-004 makes repeated identical evidence a no-op. ARCHITECTURE §4.3 treats a different observation time as another record.
- A previously `assisted` link later observed as `agent` becomes two logical links because `kind` is part of identity.

Define observation deduplication separately from stored record identity. Define whether a Void suppresses fallbacks, rewritten descendants and publication eligibility. Decide now whether corrections must be reversible.

### H8. Event records cannot represent every hook operation

[FORMATS §6](docs/spec/FORMATS.md#L223) inherits the 65,536-byte canonical limit.

A rewrite event containing approximately 750 SHA-1 pairs or 480 SHA-256 pairs exceeds that limit. A large push has the same problem.

Push events also assume every update names a commit. Branch deletion and annotated tag updates do not fit that model.

Specify chunking, ordering, completion markers, unsupported update types and crash recovery. Include a stable event identity. Timestamp, PID and an unpadded decimal counter do not establish total processing order.

## 3. Other findings from review 1 that remain open

| Severity | Review 1 | Remaining problem |
|---|---|---|
| Critical | #1 | An ordinary `git push --mirror` from the code repository can **delete remote register refs** because those refs are absent locally. D11 protects the local store but cannot prevent remote deletion. REQ-SYNC-006 remains impossible as written. |
| High | #2 | A matching remote-tracking ref does not prove that a particular push succeeded. It may already match before a dry run or rejection. A PID is also unreliable through hook wrappers. Defer automatic publication. |
| High | #3, #18 | `sync --dry-run` stops before transcript selection, so it cannot preview the actual upload. Every command draining pending auto-sync events could also cause a dry run or query to publish. Separate local draining from outbound work. |
| High | #5, #11 | A fetched ledger can introduce Tombstones and Voids that affect local and other remotes’ records. Structural validity does not establish authority to delete or withdraw them. Define which sources have that authority. |
| High | #11 | A trusted remote ledger that disappears must be reported as missing or replaced. Initial trust, reset, signer acceptance and verification of merged history need explicit semantics. D13 also incorrectly equates the publisher of an aggregated ledger commit with the original author of each observation. |
| High | #12 | Git receives objects before application validation. REQ-REDACT-001 must distinguish locally authored transcripts from fetched objects. Aggregate fetch limits and isolation need an implementation strategy. |
| High | #13 | Partial-clone precautions cover hooks and the drain. Ordinary queries can still trigger lazy fetches, conflicting with REQ-PRIV-001. |
| High | #14, #16 | Forge compatibility and ordinary Git ref-advertisement costs are deferred until M7. Session ref replacement and deletion are fundamental to D14 and should be investigated before M4 depends on them. |
| Medium | #15 | `fast-import` alone does not establish the performance budgets. Full verification needs changed-subtree traversal and an explicit incremental verification cache contract. |
| Medium | #19 | Existing-hook standard input preservation, missing-binary behavior and the real Claude Code/Codex hook version matrix still need operational designs and tests. |
| High | #24 | `scripts/gate full` fails on a skipped Kani check, while V-1 is scheduled after M1. The roadmap requires a green full gate to close M1. Also, requirement tracing counts arbitrary text after `#[cfg(test)]`, and perimeter checking does not compare harness deletion or reduced bounds. |

The dependency-cost concern in #25 remains a delivery risk. I would retain the planned M2 reassessment.

## 4. Reference vectors

**I found no unequivocally incorrect reference vector under the literal revision 2 grammar.** I would resolve these three ambiguities before treating the vectors as permanent normative fixtures.

| Vector | Issue |
|---|---|
| [`records.json`, fourth valid record](docs/spec/vectors/records.json#L57), `forge:github:128` | Its destination commit is 64 hex characters and its origin is 40. Both satisfy §2 independently. The example establishes mixed object-format lineage without specifying whether that is supported. |
| [`records.json`, fifth valid record](docs/spec/vectors/records.json#L77), `trailer` | It has no origin. FORMATS permits this, while M1-4 says derived links carry their origin. Correct the packet. |
| [`records.json`, `link with version 2 and an unknown field`](docs/spec/vectors/records.json#L450) | Acceptance requires version dispatch to precede unknown-key validation. FORMATS should state this precedence explicitly, as M1-4 does. |

I independently checked 55 canonical cases, 53 identifier cases, 13 SHA-256 inputs, 11 valid records, two manifests, 37 invalid records, one newer-version record and the five union examples. The manifest projections, record paths and stated hashes agree with the supplied bytes.

The vectors have **coverage gaps**. Add cases for conflicting SessionEntries, replacement chains, divergent trees, scrubbed predecessors, mixed evidence kinds, numeric tag spelling, multiple file counts, title boundaries, unknown versions at actual ledger paths and deterministic session commits.

The supplied transcript hashes cannot establish transcript-content correctness because the underlying transcript fixtures are absent.

## 5. M1 packet implementability

**The packets do not fit together without several corrections.**

| Severity | Packet | Concrete conflict and recommended change |
|---|---|---|
| High | [M1-1](docs/plan/tasks/M1-1-hash-codec.md) | `encode_with` and `decode_with` accept arbitrary `max_depth`. A caller can exceed the safe recursive depth. Enforce a hard ceiling independently of caller limits or use iterative traversal, including safe destruction. |
| High | [M1-1](docs/plan/tasks/M1-1-hash-codec.md) | `Sha256::update` returns `()` while the total bit length must fit `u64`. Specify the supported cumulative length and overflow contract. |
| High | [M1-2](docs/plan/tasks/M1-2-names-union-replace.md#L121) | K4 promises linear time for arbitrarily ordered spans. Ordinary comparison sorting costs O(s log s). Require a linear algorithm or revise the stated property. Equal start and length with different kinds also need a deterministic tie-break. |
| High | [M1-2](docs/plan/tasks/M1-2-names-union-replace.md#L98) | `SpanError { Empty, Reversed, … }` defines unit variants, while every error must carry the offending span index. Use indexed variants or an error struct. |
| High | [M1-2](docs/plan/tasks/M1-2-names-union-replace.md#L77) | `V: PartialEq` is insufficient for K3. A NaN value conflicts with itself. Require `Eq` for the union laws and state their domain as compatible maps. |
| High | [M1-2](docs/plan/tasks/M1-2-names-union-replace.md#L105) | `Assembler::structural` accepts arbitrary byte sequences from its alphabet. `replace(text, &[])` also produces a `Redacted` value for arbitrary text. Neither interface proves detector execution or valid JSON structure. Narrow the guarantee and provide typed structural operations where practical. |
| High | [M1-3](docs/plan/tasks/M1-3-json-reader.md#L20) | `Json::Number(String)` permits invalid numbers, while `write` is infallible. Public recursive constructors also invalidate the assumption that values have depth at most 64. Validate construction or make writing fallible. |
| High | [M1-3](docs/plan/tasks/M1-3-json-reader.md#L70) | The property that every successful parse writes output that parses again fails under the same byte limit because escaping expands strings. Specify independent input and output limits. |
| High | [M1-4](docs/plan/tasks/M1-4-records.md#L89) | Returning an empty vector on an unexpected canonical encoding error silently creates invalid records and IDs. Propagate the error or store validated canonical bytes at construction. Never hash a fallback value. |
| High | [M1-4](docs/plan/tasks/M1-4-records.md#L70) | `Record::path() -> String` delegates to `ledger_path() -> Option<String>`. `SessionKey::id() -> SessionId` similarly encounters `session_id() -> Option<String>`. Specify how validated types eliminate those failure cases without forbidden panics or fabricated defaults. |
| Medium | [M1-4](docs/plan/tasks/M1-4-records.md#L94) | The packet requires titles of 1–200 bytes and excludes specific control characters. FORMATS specifies only a maximum and says controls are removed. Make the normative rule exact. |
| Medium | M1-4 | Integration tests cannot import the library through `crate::json` as written. Use `register_core::json` or an explicit test-local re-export. |
| Medium | M1-2 / M1-4 | K6’s fixed-prefix-plus-hex property excludes literal suffixes such as `/manifest` and `/transcript`. Specify the grammar of each builder separately. |
| Medium | Roadmap | M1-2 depends on M1-1 despite the roadmap allowing parallel execution. M1-4 depends on M1-3 for vector tests. Logical grouping and snapshot currency are assigned to M1-4 in the roadmap but explicitly excluded by its packet. |

There is one additional redaction acceptance-test defect. Counting marker-shaped substrings in output does not measure replacements when the original text already contains a marker. Test the replacement operations and preserved substrings independently.

## 6. Git transport

**I would reject `-c include.path=<code config>` as the general transport solution.** It will work for many ordinary configurations. It cannot reproduce the code repository’s effective Git configuration reliably.

### Expected behavior

| Feature | Assessment |
|---|---|
| Ordinary credential helpers | Often works. Ordered helper lists, resets and URL-specific settings require preservation. |
| `url.*.insteadOf` | Usually works when the relevant configuration is loaded. Push-specific rewrites and explicit `pushurl` require separate handling. |
| `includeIf.gitdir` | Evaluates against the store’s Git directory. Exact repository conditions can fail. |
| `includeIf.onbranch` | Evaluates against the store’s branch context. |
| Linked worktree configuration | Including the common config omits applicable `config.worktree` settings. |
| SSH configuration | Normal OpenSSH host aliases, keys and agent use generally work. Repository-specific `core.sshCommand`, relative paths and conditional settings can differ. |
| Multiple push URLs | Git can push to every configured push URL. Consent recorded only against a remote name is insufficient. |
| Repository configuration | Imports unrelated settings such as `core.bare`, fetch mappings, pruning, mirror behavior and repository extensions into the store. |

I verified on Git 2.56.1 that including the code config through `-c` makes settings from that file appear in **command scope**, including `core.bare`. I also confirmed that exact `gitdir` conditions depend on the active Git directory.

### Recommended transport design

Keep the private store. Resolve transport configuration in the original code worktree, then perform explicitly scoped transport operations in the store.

1. **Resolve the real destination in the code repository.** Use `git remote get-url --all` and `git remote get-url --push --all`. Resolve conditional includes there. Bind sharing consent to the effective destinations and require renewed consent when they change.
2. **Read effective configuration in that same context.** Use `git config --includes --null --list` with scope information. Preserve relevant credential, HTTP, proxy, SSH and transport settings, including multivalue order and empty resets.
3. **Pass a restricted transport configuration to store Git.** Use Git’s runtime configuration environment support. Avoid duplicating system/global configuration or applying URL rewrites twice. Keep credential material out of command arguments, diagnostics and persistent store configuration.
4. **Use explicit refspecs and isolated fetch behavior.** Disable automatic tags, pruning, submodules, hooks and unrelated tracking updates. Use an empty `--refmap=` where appropriate. Use explicit expected-old-value leases for session updates.
5. **Validate the actual destination and advertised refs.** Cached remote-tracking branches can be stale. Local tags do not establish that a particular remote contains their targets.

D11’s fallback of pushing from the code repository with the store as an alternate object directory preserves more native Git context. I would keep it as a compatibility option for **pushes only**, using explicit object IDs and destination refs. Fetching through the code repository risks violating its storage isolation contract.

For the remaining Git compatibility questions, I would test both Git 2.34 and a current release. The relevant upstream documentation is [conditional includes](https://git-scm.com/docs/git-config), [remote URL expansion](https://git-scm.com/docs/git-remote), [fetch mappings](https://git-scm.com/docs/git-fetch), [push and mirror semantics](https://git-scm.com/docs/git-push) and [fast-import ref updates](https://git-scm.com/docs/git-fast-import).

## 7. What would change my mind

I would approve the format freeze once these five acceptance conditions are met.

1. **Snapshot convergence.** A reference test merges replacement chains, divergent captures, missing predecessors and tombstones in every order and always obtains the same current snapshot set.
2. **Publication safety.** A two-clone, three-remote scenario demonstrates private sessions, mixed scope, unpublished work, separate transcript destinations, interrupted publication and concurrent purge. The preview matches the outgoing records and content.
3. **Closed record grammar.** Every evidence combination, origin rule, version transition and manifest-to-entry relationship has a single interpretation and permanent fixtures.
4. **Recoverable local writes.** Killing the writer at every persistence boundary leaves a repeatable operation with no lost, duplicated or orphaned record.
5. **Transport compatibility.** Real Git tests establish credential and destination equivalence across conditional includes, linked worktrees, SSH, HTTPS, push URLs, mirror behavior and non-fast-forward session updates.

I would prioritize **C1–C5 and H1–H6 before freezing the format**. The transaction and transport experiments can proceed alongside the corrected kernel work. Automatic publication should remain deferred until its success-detection and privacy guarantees have direct evidence.