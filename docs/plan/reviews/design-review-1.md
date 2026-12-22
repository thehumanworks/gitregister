# gitregister design review

**Recommendation: keep the Git-native design, but revise the storage, synchronization and privacy contracts before M1.** Continue the Rattle spike in parallel. I would hold off on implementing automatic capture and publication until the revised design passes a small set of real Git integration tests.

The product has a compelling advantage over GitLab's GitRegister. A developer can recover the reasoning behind a change years later, offline, without depending on a service. The current design compromises that advantage in three places. Ordinary Git operations can discard unpublished records, the ledger can silently discard evidence, and automatic synchronization can publish information the developer never intended to share.

The strongest architectural choices are the separation of the ledger from transcript content, the functional core, Git plumbing instead of porcelain parsing, and explicit verification contracts. I would retain all four.

I reviewed the [product specification](docs/spec/PRODUCT.md), [architecture](docs/spec/ARCHITECTURE.md), [decisions](docs/spec/DECISIONS.md), [roadmap](docs/plan/ROADMAP.md), research, Rattle skill and pinned Rattle source. I also checked the installed Git 2.55 documentation and ran a read-only patch-equivalence experiment. No files were modified. I did not run the Rattle compiler, conduct live forge tests or benchmark a populated repository.

## Critical findings

These can cause permanent disclosure, loss of records or incorrect audit results.

### 1. An ordinary fetch can discard unpublished ledger records

**REQ-SYNC-001, REQ-LEDGER-002, Architecture §§4.2, 5, Decision D3**

The architecture defines one ledger ref and requires ordinary `git fetch` to update it. It does not define a separate remote-tracking ref.

Consider two developers starting at ledger commit `L`.

1. Alice records a session locally, producing `L → A`.
2. Bob records and pushes another session, producing `L → B`.
3. Alice runs `git pull` before pushing.

If the configured fetch refspec maps the remote ledger directly to `refs/register/ledger`, Git can replace `A` with `B`. Git explicitly permits non-fast-forward fetch updates outside `refs/heads/` and `refs/tags/`, even without a leading `+`.

The merge algorithm never gets the opportunity to run. Alice's record may eventually be garbage-collected.

**Change:** separate locally authored state from fetched state.

```text
refs/register/ledger
refs/register/remotes/<remote-id>/ledger
refs/register/remotes/<remote-id>/sessions/...
```

Only gitregister's merge operation should move the local authoritative ledger. A fetch updates remote-tracking state, which the tool validates before merging. Protect local records from pruning and define recovery after remote deletion or history replacement.

Also test ordinary fetch before the first ledger exists. A configured exact refspec for a missing remote ref can break an otherwise valid fetch.

### 2. `pre-push` cannot provide the promised publication semantics

**REQ-SYNC-001/004, REQ-CAPTURE-008, REQ-PRIV-001, Architecture §5**

A `pre-push` hook runs before the server accepts the user's push. The proposed implementation starts a separate push from inside that hook.

Several ordinary workflows break this design.

- Gitregister successfully publishes a session, then the forge rejects the code push because the branch is protected.
- The user runs `git push --dry-run`. The hook interface does not reliably communicate that the enclosing operation is a dry run.
- The nested push invokes `pre-push` again unless explicitly guarded.
- The user pushes a particular branch to a fork. The complete ledger may contain records from unrelated, private branches.
- The remote is unavailable or signing requires interaction. The user's push waits for an operation advertised as fail-open.

There is no general way to obtain atomicity across two separate pushes, especially when transcripts use another remote.

**Change:** make publication a durable, retryable operation with explicit states for pending, published, rejected and incomplete records. Provide an explicit publishing command that can use an atomic push when all relevant refs share a supporting remote.

For ordinary pushes, prioritize preserving the user's workflow. Initially, I would have the hook prepare pending records and leave publication to explicit sync. Automatic publication can follow once its precise guarantees are established.

### 3. The default privacy model is unsafe for everyday use

**REQ-PRIV-001/003/004, REQ-SYNC-002, REQ-CAPTURE-007, Architecture §§4.3–4.6, Decision D2**

The default configuration sends transcripts to the code remote. That could be a public GitHub repository, a customer repository or an organization with thousands of readers.

Even with perfect credential detection, transcripts contain proprietary source, customer information, unpublished plans, personal communication and material from other repositories.

There are additional disclosure paths.

- A title derived from a prompt enters the permanent shared ledger even when transcripts stay local.
- A session spanning two repositories may be uploaded in full to each.
- Historical transcript scanning may collect sessions created before installation.
- Changing the push remote can change the intended audience.
- `git push --mirror` includes custom refs. A transcript configured as local-only remains reachable through those refs.

The last point is fundamental. Git ref namespaces do not provide confidentiality. Decision D2 overstates their access-control properties.

The project's [prior-art research, §§1 and 4](docs/research/prior-art.md) already identifies useful safeguards in Entire and glab minder. Several are missing from the requirements.

**Change:**

- Default to local-only transcript capture.
- Require explicit publication consent per destination.
- Provide an outgoing preview showing sessions, size, destination and redaction counts.
- Capture historical sessions only with explicit consent.
- Establish a repository boundary for each captured activity.
- Keep sensitive local-only content outside the code repository's object database when confidentiality is required.
- Exclude titles, prompts and arbitrary free text from shared metadata by default.

I would treat these as M2 release blockers.

### 4. The ledger is not actually immutable

**REQ-STORE-006, REQ-LEDGER-001/002/003, REQ-LINK-004/006, Architecture §4.3, Decision D3**

The Link record ID covers the commit, kind, origin and session. Its `author`, `at` and `evidence` fields are excluded.

Two writers can therefore produce different blobs at the same path.

| Writer | Evidence |
|---|---|
| Alice | Agent environment marker and three edited files |
| Bob | Trailer only |

The lexicographically smaller blob wins. That choice may depend entirely on the timestamp. Evidence disappears from the current ledger, and `verify` accepts the change.

The merge is mathematically deterministic. Its semantics conflict with the product's promise of immutable evidence.

Tombstones have a separate problem. Two clones can independently purge the same session with different timestamps, reasons and authors. Both produce different blobs at the same path. The specification explicitly assumes only Link records can do that.

**Change:** separate the identity of a fact from observations about that fact.

```text
links/<shard>/<commit>/<link-id>
observations/<shard>/<link-id>/<observation-id>
tombstones/<shard>/<session-id>/<tombstone-id>
```

Make immutable records fully content-addressed. Deduplicate logical links when reading. Retain independent observations. Treat any valid, authorized tombstone as dominant over ordinary session entries.

The resulting merge is genuinely set union. K3 becomes simpler and more meaningful.

### 5. `purge` promises a guarantee the architecture cannot deliver

**REQ-PRIV-002, REQ-LEDGER-001, Architecture §§4.3–4.4, Decision D2**

Alice purges a session. Bob has been offline for a week and still has the original session ref. Bob reconnects and pushes before learning about Alice's tombstone.

The transcript can reappear.

Deleting a ref also does not guarantee immediate removal of its objects from local storage, forge storage, existing clones or backups. Session history retains earlier transcript versions until all relevant references are removed and garbage collection occurs.

**Change:** define separate guarantees.

| Operation | Achievable guarantee |
|---|---|
| Purge from the index | Conforming readers hide the session after observing the tombstone. |
| Delete transcript refs | Remove known refs where the caller has permission. |
| Prevent republication | Conforming clients check current tombstones before uploading. |
| Permanent erasure | Requires control of storage, replicas, retention and backups. |

Publish the tombstone first, make deletion retryable, report outstanding destinations, and document recovery procedures for accidental disclosure.

A server-side enforcement mechanism would be necessary for a universal prohibition on republication.

### 6. The redaction contract is internally inconsistent

**REQ-REDACT-001..004, Architecture §§4.1, 6, 8.3 K4**

The architecture claims that replacement markers contain no bytes accepted by any detector. But users can configure arbitrary literal strings.

For example, a configured literal of `REDACTED` occurs inside every replacement marker. Running redaction twice can change the output again.

Other problems remain unspecified.

- Overlapping matches need deterministic precedence.
- JSON string escaping means the raw representation and decoded value can differ.
- Replacing arbitrary byte spans can invalidate structured data.
- A normalized record may reconstruct sensitive text from parsed fields.
- Trying variable-length detectors at every position does not establish linear runtime.

The `Redacted` type is valuable, but it proves that a particular function processed the bytes. It cannot prove that the result contains no sensitive information.

**Change:** specify the exact detector semantics, input limits, overlap handling, marker handling and behavior for malformed structured input. Separate detection from the proven span-replacement algorithm.

Prove that approved spans are removed correctly. Test detection separately against a maintained synthetic corpus. Require valid output for supported transcript formats and apply the publication policy to every derived field.

## High-severity findings

### 7. Concurrent session captures can disagree with the ledger

**REQ-CAPTURE-005/006, REQ-SYNC-003, Architecture §§4.3–4.4**

The ledger selects the current session entry by `(ended, at, record ID)`. The session ref uses `(ended, commit ID)`.

Those are different ordering rules. The session tree's `meta` file does not even contain `ended`.

Two machines capture different versions of the same session with equal end times. The ledger can select Alice's metadata while the session ref exposes Bob's transcript. A shorter transcript can also win because one machine's clock is ahead.

**Change:** give every capture an immutable snapshot identity. Bind the redacted transcript, normalized record, metadata, parent snapshot and format version together.

A ledger entry must identify the exact snapshot it describes. Prefer verified extensions of an existing capture. Retain divergent captures as alternatives and surface the divergence explicitly. Never discard a distinct capture based solely on wall-clock time.

### 8. Local writes need transaction and recovery semantics

**REQ-CAPTURE-005, REQ-STORE-005, Architecture §§4.6, 5, 7**

Capture updates several pieces of state.

1. Transcript objects and session ref.
2. Ledger entry and ledger ref.
3. Incremental capture marker.

A process interruption between those operations leaves inconsistent state. Two simultaneous hooks can also calculate valid plans from the same previous ledger head. An expected-old-value check prevents one overwrite, but the losing operation still needs recovery.

**Change:** use Git ref transactions through `git update-ref --stdin` for related local ref updates. On contention, reread the latest state, reapply the pending operation and retry within a bounded budget.

Update local capture markers only after durable publication to local refs. Make interrupted work discoverable and repairable through `doctor` and `sync`.

Test interruption after every persistence boundary, including signing failure and concurrent session-end hooks.

### 9. Worktrees and simultaneous sessions will produce incorrect attribution

**REQ-STORE-003, REQ-LINK-005/007, REQ-CAPTURE-007, Architecture §§4.6, 5.1**

Active sessions live under the common Git directory, which is shared by linked worktrees.

An agent edits `src/main.rs` in worktree A. A developer independently commits `src/main.rs` in worktree B. Matching relative paths across the common active-session directory can create an incorrect link.

Two other contradictions compound the problem.

- The session-end flow links previously unlinked commits, even when the session did not edit them.
- REQ-LINK-005 adds trailers while a session is active, while REQ-LINK-007 forbids attribution based on mere activity.

An environment marker identifying the provider also cannot distinguish two concurrent sessions from that provider.

**Change:** scope activity by repository, worktree, native session identity and capture interval. Track actual edit evidence. Evaluate the same attribution decision at commit preparation, completion and backfill.

Use the staged change set for the proposed commit and the completed commit's tree for final attribution. Handle partial commits, initial commits, detached HEAD, stale activity markers and multiple sessions.

An unrelated human commit must remain unlinked throughout every flow.

### 10. Rewrite handling needs a normative specification

**REQ-LINEAGE-001..005, REQ-QUERY-004, Architecture §5**

`post-rewrite` is useful but insufficient.

| Workflow | Failure or ambiguity | Required behavior |
|---|---|---|
| Amend | Previous edits may have been removed. | Preserve historical lineage and distinguish it from evidence about the final content. |
| Interactive squash/fixup | Several old commits map to one new commit. | Aggregate all input sessions and origins. |
| Interactive split | One original commit becomes several. | Preserve known relationships and report uncertain attribution. |
| `git merge --squash` | The final commit may contain no surviving trailer or rewrite mapping. | Offer explicit resolution from the source range. |
| Aborted rebase | Temporary rewritten commits may already have produced records. | Keep tentative records out of publication until the operation completes. |
| Forge squash | Source commits may be unavailable locally. | Support deferred forge resolution and missing-source states. |
| Cherry-pick | The same patch may originate from multiple commits. | Return candidates with evidence and confidence. |

I verified one particularly important limitation using Git 2.55. Two Python patches adding `notify()` at different indentation levels produced the same stable patch ID, despite different control flow. Git's stable patch-ID algorithm ignores whitespace.

The patch-ID cache must therefore map an ID to **a set of candidates**. A match should never independently satisfy an audit policy.

The [git-ai research in §2](docs/research/prior-art.md) provides a good starting point for a rewrite acceptance matrix.

### 11. A valid ledger does not establish trustworthy provenance

**REQ-LEDGER-003/004, REQ-FORGE-003, Architecture §§4.3, 8.4**

A contributor can supply a structurally consistent ledger with invented links. A signature can establish who signed a record, while the provenance claim remains unverified.

A newly cloned repository also has no trusted prior ledger head. A replacement history can be internally consistent and contain fewer records than the legitimate history.

The `linked` policy has a separate coverage problem. An agent-produced commit with no recognized marker creates no policy obligation. A green result cannot establish complete capture.

**Change:** define distinct verification results.

- **Structural integrity** covers canonical records, hashes and parent monotonicity.
- **History continuity** covers descent from a previously trusted checkpoint.
- **Signer trust** covers authorized identities, accepted signing mechanisms and key policy.
- **Content integrity** covers the exact referenced session snapshot.
- **Capture coverage** identifies what evidence exists and what remains unknown.

Checks must distinguish failed, unavailable and incomplete verification. Document what each policy actually establishes.

### 12. Remote content needs an explicit trust boundary

**REQ-NFR-006, REQ-SERVE-001..003, REQ-FORGE-001/002, Architecture §§6–7, Decisions D5–D6**

The architecture correctly specifies argument vectors and validation. It still needs a complete defensive contract for handling fetched records and external input.

I would require the following before enabling remote reads.

| Boundary | Required control |
|---|---|
| Git objects | Validate object type, mode, path structure, record version, identifier length, content digest and permitted tree shape. |
| Resource consumption | Bound individual and aggregate bytes, tree entries, history traversal, JSON depth, allocation and processing time. |
| Git invocation | Use command-specific argument validation, explicit revision resolution and controlled refspecs. Disable unintended replacement-object behavior during verification. |
| Transcript discovery | Restrict reads to approved agent locations and supported file types. Define handling of symlinks and changing files. |
| Rendering | Apply output-specific escaping for terminals, Markdown, HTML and JSON. Treat remote records as untrusted even when marked redacted. |
| Forge access | Bind credentials and destinations to approved configuration. Keep transcript content and sensitive diagnostics out of comments and logs. |
| Local viewer | Require explicit access authorization for sensitive content and writes. Limit requests and disable unnecessary browser capabilities. |

There is also an architectural distinction missing from REQ-REDACT-001. Fetching remote Git objects writes those objects into the local object database before gitregister can inspect their content. The redaction guarantee needs to distinguish locally created objects from remotely received objects.

### 13. Shallow and partial clones make several guarantees impossible as written

**REQ-STORE-003, REQ-LINEAGE-003, REQ-LEDGER-003, REQ-NFR-004, Architecture §§5, 7**

A shallow CI checkout may lack parents required for verification, blame and patch computation. A partial clone can automatically fetch missing objects during operations that appear local.

The latter conflicts with the no-network hook requirement. Git's `--no-lazy-fetch` option was introduced in Git 2.45, while the project promises Git 2.30 support.

**Change:** specify capabilities and degraded behavior.

| Repository state | Expected behavior |
|---|---|
| Missing code history | Direct lookup works. Lineage reports incomplete history. |
| Missing ledger history | Full verification cannot pass. |
| Missing transcript | Metadata remains available, with an explicit availability result. |
| Partial clone during a hook | Perform only operations guaranteed to stay local. Defer the remainder. |
| Bare repository | Support metadata and explicit revision queries without a working tree. |

Either raise the Git minimum for full partial-clone support or provide a tested conservative fallback on older Git.

### 14. Forge support is assumed before it is demonstrated

**REQ-SYNC-005, REQ-STORE-001/002, Decisions D1–D2, Roadmap M2**

A bare remote establishes that the data format works with Git. It does not establish that every target forge permits creating, fetching, updating and deleting the proposed refs.

Protected refs, server policies, hidden refs, quotas, restricted CI identities and read-only contributors all require defined behavior.

A permanent permission rejection should not enter the same retry loop as a concurrent update.

**Change:** move transport compatibility testing to M0 or early M2. Maintain a capability matrix for supported hosts covering creation, discovery, fetch, concurrent update, deletion, atomic pushes and access permissions.

Provide local-only operation and a dedicated compatible Git remote as supported fallbacks. Consider a branch-backed transport only if actual forge testing demonstrates the need.

I would remove the unrestricted “any Git host” promise until that evidence exists.

## Scaling and storage

### 15. The ledger can handle 100,000 links, but the obvious implementation will miss the budgets

**High severity — REQ-NFR-004/005, Architecture §§4.3, 7, 9**

Two-character sharding is reasonable for direct lookups. With uniformly distributed commit IDs, 100,000 distinct linked commits produce about 391 entries per shard.

The cost of maintaining and verifying the entire history is more concerning.

| Operation | Estimated work at 100,000 links |
|---|---:|
| Direct lookup through the tree | A few tree and blob reads |
| Full tree scan after every individual append | 5,000,050,000 cumulative link visits |
| Rewriting the affected first-level shard per append | Approximately 19.6 million cumulative tree entries |
| Raw SHA-1 shard tree data produced | Approximately 1.32 GB before compression |
| Available time per ledger commit for a 30-second full verification | 0.3 ms, assuming one commit per link |

These are analytical estimates, not benchmark results. Git packing and delta compression should reduce physical storage considerably.

**Change:**

- Rebuild only the modified tree paths.
- Batch related ledger updates into one commit.
- Use persistent `cat-file --batch` processes.
- Compare changed subtrees using object identity.
- Verify each record and relevant parent transition once.
- Cache verified immutable history under an explicit trust policy.
- Keep ordinary queries independent of full-ledger enumeration.

The performance fixture must specify ledger depth, merge count, session count, repeated observations, packed versus loose objects, warm versus cold cache, and signing requirements.

The `show` budget also needs a metadata-only definition. Fetching a private transcript to display its first prompt cannot have a guaranteed 100 ms response time.

### 16. One ref per session makes the code repository progressively more expensive

**High severity — REQ-STORE-002, REQ-SYNC-003, Architecture §4.2, Decision D2**

Sharding ref names improves directory organization. It does not reduce the number of refs.

At 100,000 sessions, a traditional full ref advertisement would contain roughly 13.6 MB of SHA-1 session ref entries before transport compression. Protocol behavior varies, but ordinary pushes, repository maintenance, backups and ref enumeration can all be affected.

There are two additional costs.

- A session with 100 captures has a history of 100 transcript snapshots. Fetching the session ref can transfer its reachable history.
- Storing both original and normalized transcripts duplicates substantial content. A single snapshot near the configured limit can consume much more than 32 MiB across representations.

Regular Git commands such as `git log --all` can also include the independent ledger and session commit histories.

**Change:** retain one ref per session provisionally, with explicit performance limits. Benchmark 1,000, 10,000 and 100,000 sessions, including the effect on ordinary Git operations.

I would prefer a dedicated transcript repository for larger teams. It preserves individual retrieval and deletion while isolating the code repository from transcript growth.

Do not commit to a more complex storage scheme until those measurements justify it.

### 17. Canonical encoding needs a complete versioned schema

**High severity — REQ-STORE-006, REQ-NFR-007, Architecture §§3–4.4, K2**

Canonical JSON defines the byte representation of a value. It does not guarantee that two writers construct the same value.

The specification leaves several details undecided.

- Ordering and deduplication of evidence arrays.
- Required and optional fields for each link kind.
- Explicit representation of link-only, pending and unavailable sessions.
- Timestamp units and behavior for unfinished sessions.
- Validation of provider identity against session keys.
- Treatment of unknown fields and newer versions.
- Migration and merge behavior between ledger format versions.
- Raw Git paths that are not valid UTF-8.

There is also a mismatch between REQ-LEDGER-003, which requires a link-only marker, and §4.3, which represents link-only sessions through absence of an entry.

**Change:** publish a versioned wire-format specification with normative examples, invalid examples and golden byte vectors before implementing K2 and K3. Define semantic validation independently from canonical decoding.

## Product gaps and scope

### 18. The most useful missing feature is an outgoing and recovery view

**High severity — REQ-CAPTURE-008, REQ-INST-003, REQ-SYNC**

Fail-open hooks are only practical if failures remain visible and recoverable.

A developer should be able to answer these questions in seconds.

- Which sessions have been captured?
- Which commits are waiting for attribution?
- What will the next publication send, and where?
- What failed, and will it retry?
- Which records are local-only, unavailable or purged?
- How much storage is being used?

I would add requirements for commands along these lines.

```text
git register status
git register outgoing
git register sync --dry-run
git register doctor
git register repair
```

These are proposed additions requiring specification approval. They should exist before automatic remote publication.

Also specify retention, storage reporting, safe cleanup of local caches, correction of mistaken links through immutable superseding records, and a way to disable capture for sensitive work.

### 19. Hook installation needs a stronger compatibility contract

**High severity — REQ-INST-001..004, REQ-CAPTURE-008**

Existing hooks may be installed by Husky, Lefthook, pre-commit, a corporate policy, a template or a global `core.hooksPath`.

A wrapper that consumes standard input before invoking an existing `pre-push` or `post-rewrite` hook changes its behavior. Installing into a shared hooks directory can affect unrelated repositories.

Require that installation:

- Preserves existing hook arguments, standard input and exit behavior.
- Leaves existing policy failures effective.
- Avoids modifying shared hook directories without explicit consent.
- Handles missing or upgraded binaries gracefully.
- Is reversible even if the user edits their configuration after installation.
- Preserves unrelated agent configuration and settings.

Agent hook support also needs a tested version matrix. The research on glab minder documents different capture capabilities between Claude Code and Codex. Automatic parity is currently an assumption.

### 20. Several v1 features have a poor cost-to-value ratio

**Medium severity — REQ-QUERY-004/007/008, REQ-SERVE, REQ-CAPTURE-004, REQ-VER-006**

| Feature | Recommendation | Reason |
|---|---|---|
| Exact prompt and tool call behind a line | Narrow | Commit-level evidence cannot reliably establish individual line attribution after subsequent edits. |
| Agent Trace export | Defer | The researched format expects file and range information the ledger does not collect consistently. Its Git revision format also needs a SHA-256 compatibility decision. |
| Agent contribution statistics | Narrow | Report linked commits and paths. Changed lines in a linked commit do not establish AI authorship. |
| GitRegister-compatible HTTP API | Defer | The [research §5](docs/research/gitlab-gitregister.md) reconstructs an unpublished API from prototypes. Compatibility cannot yet be established. |
| Write-capable local server | Remove from v1 | Adds authorization and request-processing responsibilities with limited benefit to the main workflow. |
| Additional agent adapters | Defer | Two dependable adapters and a documented import format have greater immediate value. |
| Rattle-compiled standalone kernel | Keep as research | It does not improve the shipped cross-platform user's core workflow. |

For v1, I would emphasize capture, reliable attribution, `show`, `log`, `blame`, transcript review, publication control and recovery.

A self-contained HTML export can provide much of the viewer's value without requiring a custom HTTP server.

## Requirements that need rewriting

Several requirements cannot currently produce a reliable acceptance verdict.

| Requirement | Problem | Proposed acceptance criterion |
|---|---|---|
| STORE-004 / LINK-005 | Trailers are simultaneously described as opt-in and enabled by default. | Choose one default. Require explicit opt-in and test that unrelated commits remain unchanged. |
| STORE-005 | The size limit has no defined measurement point. | Specify limits for input, stored transcript, normalized output and aggregate capture. Refuse the entire capture on failure. |
| LINK-004 | Repeating a logical link with different evidence is undefined. | Define logical identity, observation identity and idempotence separately. |
| CAPTURE-003 | Any transcript file cannot necessarily produce AgentSession v1. | Define supported generic formats, required metadata and unsupported-format behavior. |
| CAPTURE-008 | `post-commit` cannot cause an already completed Git commit to fail. | Define strict mode per command and hook. Put enforcement in explicit CI checks. |
| REDACT-002 | Detector boundaries, lengths, encoding and malformed inputs are unspecified. | Publish a detector grammar and positive and negative fixtures for every supported kind. |
| PRIV-001 | Forge API calls and comments also transmit information. | Define permitted outbound operations and fields for each destination. |
| PRIV-003 | A Git client cannot generally determine every person who can read a remote. | Display the destination, known visibility and unknown access properties accurately. |
| PRIV-004 | Excluding a path is ambiguous when a transcript contains mixed activity. | Define behavior for mixed sessions, embedded content and uncertain path attribution. |
| QUERY-001 | The first prompt may be private or unavailable. | Return metadata independently and provide an explicit content-availability result. |
| QUERY-004 | “When the transcript contains it” does not define sufficient evidence. | Return exact, candidate or unavailable attribution with supporting evidence. |
| FORGE-003 | Agent marker, signed, linked and retrievable lack precise definitions. | Specify inputs, trusted identities, accepted evidence, failure states and exit codes. |
| NFR-004/005 | Hardware, history shape, percentiles and cache conditions are unspecified. | Define reproducible fixtures, reference hardware, p95 latency and memory budgets. |
| NFR-007 | Old versions staying readable has no compatibility window. | Specify a version negotiation and migration policy with permanent fixtures. |

The roadmap also needs explicit MUST and SHOULD classifications. The product describes MUST requirements as release blockers, but most individual requirements have no classification.

## Rattle and dual-build risks

**I would retain Rattle as an experiment and make the claims about the shipped binary more precise.** There are concrete issues in the current plan that can be resolved before investing heavily in proofs.

### 21. The M0 spike contains two build configuration errors

**High severity — D4, [M0-2 packet](docs/plan/tasks/M0-2-rattle-spike.md#L18-L23)**

I checked these against the locally pinned Rattle checkout at `3237c1496bb7566637d2bacf51c67d8c984d4e56`.

| Issue | Evidence | Change |
|---|---|---|
| Wrong Bazel module path | The packet specifies `/opt/rattle`. The module is under `rattle/MODULE.bazel` within that checkout. | Use `/opt/rattle/rattle`. |
| `core` target name collision | Rattle's `bazel/rules.bzl:393` adds its own `core` dependency. `bazel/proofs.bzl:235–236` rejects a crate sharing a standard-library dependency name. | Use `register_core`, with matching Cargo and Bazel crate names. |

These are source-confirmed configuration problems. The actual build outcome remains untested.

### 22. Contract erasure creates a second trusted compiler component

**High severity — REQ-VER-001..004, Architecture §8.2, D4**

The architecture says the erased Rust has the same behavior because arithmetic and indexing are proven safe. That conclusion is stronger than the evidence supports.

The [dual-build skill's facts, §D.2](.claude/skills/rattle-dual-build/references/rattle-facts.md) documents accepted programs with different behavior under the two compilers, including method resolution, collection behavior, comparisons, formatting and destructors.

The proposed eraser also needs to understand every legal contract location, ghost construct and relevant attribute used by the kernel. A successful regeneration check proves reproducibility of its output. It does not establish semantic equivalence.

**Change:** treat the eraser as part of the trusted verification machinery.

- Keep its accepted grammar deliberately small and reject unfamiliar constructs.
- Maintain real contract-bearing fixtures and mutation tests.
- Run shared functional vectors through both builds from M0 onward.
- Align build edition, configuration, overflow behavior and relevant features.
- Require the same input and output behavior for successful and rejected operations.

I would reject the proposed fallback of a handwritten Rust mirror as a way of retaining the same verification claim. If erasure fails, record the change in assurance explicitly.

### 23. The proof obligations are more ambitious than the spike

**High severity — K1–K7, M0–M1, REQ-VER-003**

Proving hex encoding establishes valuable toolchain compatibility. It tells us relatively little about the cost of proving a recursive canonical decoder, merge semantics or a production redaction engine.

There is also an ownership inconsistency. Architecture §2 places SHA-256 in `core`, while K5 lists it as a kernel contract.

Rattle's own threat model explicitly permits resource exhaustion even for functions marked `#[total]`. The V1 verdict also permits panics and nontermination. Neither establishes the hook latency guarantees.

**Change:** extend M0 with three representative proofs before closing D4.

1. A bounded canonical decoder with malformed-input rejection and an explicit nesting limit.
2. An actual immutable ledger merge with conflicting observations and tombstones.
3. A redaction span algorithm preserving bytes outside approved spans.

Measure clean build time, incremental proof time, peak memory, proof size and maintenance cost after a small specification change.

Keep detector effectiveness, resource limits and the shipped binary's behavior under separate verification and testing requirements.

### 24. The quality gates do not enforce everything the specification claims

**High severity — REQ-VER-005, Roadmap M0–M7, Architecture §9**

I found several concrete inconsistencies in the existing harness.

- [scripts/gate:54–66](scripts/gate#L54-L66) requires differential testing for every full gate. [differential.sh](scripts/qa/differential.sh) says its runner arrives in M1. M0 therefore cannot close under the stated rules unless the runner moves earlier.
- [perimeter.sh](scripts/qa/perimeter.sh) checks that a crate has a listed level and matching build definition. It does not detect a downgrade against a prior accepted baseline or prove that all expected modules are included.
- [req-trace.sh:15–16](scripts/qa/req-trace.sh#L15-L16) counts requirement identifiers anywhere in the scanned source. An implementation comment can satisfy its definition of test coverage.
- The M0 packet provides Cargo integration tests under `tests/`, which the Rattle skill identifies as outside normal Rattle test discovery.
- The roadmap does not assign REQ-REDACT-005 to a milestone. Privacy arrives in M6, after automatic publication in M3.

**Change:** introduce milestone-specific gate manifests, a baseline comparison for the verification perimeter, explicit test-to-requirement mappings and a minimal differential runner in M0.

Require evidence that both toolchains actually executed the same vectors. Keep the current policy against skipped proofs and weakened contracts.

### 25. The dependency prohibition deserves a cost review

**Medium severity — D5, REQ-NFR-001, REQ-VER-002**

A dependency-free kernel is defensible. Applying the same restriction to the entire application creates substantial additional work in JSON handling, HTTP, command parsing and platform integration.

The current decision rationale says these components are exactly the code the project intends to prove. However, the HTTP server and CLI are V0, outside that proof perimeter.

I would keep the dependency-free constraint for M0 and M1 while measuring its impact. If it materially delays the product, reconsider it specifically for the unverified host layer. Alternatively, remove the features that require substantial new infrastructure, beginning with the HTTP server.

## Recommended roadmap

| Milestone | Proposed exit criterion |
|---|---|
| **M0 — Feasibility** | Representative Rattle proofs, dual-build vectors, Git transport compatibility, measured ledger and ref scaling. |
| **M1 — Data contracts** | Versioned immutable records, snapshot integrity, redaction semantics, validated merge and deletion rules. |
| **M2 — Local product** | Import, link, show, verify, status, recovery, worktrees, privacy settings and outgoing preview. |
| **M3 — Capture** | Reliable Claude Code and Codex capture, hook coexistence, attribution and local rewrite handling. |
| **M4 — Sharing** | Explicit publication, concurrent synchronization, partial failure recovery, separate remotes and purge behavior. |
| **M5 — Team workflows** | Forge integration, CI policies, squash resolution and reviewer experience. |
| **M6 — Release** | Full compatibility matrix, performance budgets, documentation and supported installation paths. |

I would make automatic publication conditional on the evidence gathered in M4. The viewer, additional adapters and standalone Rattle executable can follow a useful release.

## What would change my mind

I would support more of the existing design unchanged if the following evidence emerged.

- **Automatic publication:** real Git tests demonstrate safe handling of rejected pushes, dry runs, multiple remotes, existing hooks, authentication failures and unrelated private branches.
- **One session ref per capture history:** measurements with 100,000 sessions show acceptable ordinary Git performance, storage growth and forge compatibility.
- **Complete Rattle perimeter:** representative proofs demonstrate a sustainable development loop, and the differential runner reliably detects meaningful behavior differences.
- **Exact line attribution:** real capture data provides durable edit evidence that survives rewrites with a measured low false-attribution rate.
- **Broad API compatibility:** GitLab publishes a stable contract or a representative compatibility suite becomes available.

The distinction I would preserve throughout is between guarantees the product can enforce and conclusions it can only infer. That distinction is essential for a tool developers may eventually trust with sensitive work and audit decisions.

## The five changes I would make first

1. **Make publication private by default.** Add per-destination consent, outgoing preview, historical capture restrictions and repository boundaries before enabling remote writes.

2. **Redesign synchronization around separate local and remote-tracking refs.** Specify transactional local updates, durable retries, concurrent writers, rejected pushes and recovery.

3. **Make the ledger genuinely immutable.** Separate logical links from observations, make tombstones mergeable and bind each session entry to an exact content snapshot.

4. **Write the Git workflow acceptance matrix before implementation.** Include worktrees, concurrent sessions, amend, squash, rebase, shallow and partial clones, protected refs, restricted forges and realistic large repositories.

5. **Expand and correct M0.** Fix the Bazel configuration, introduce the differential runner, prove representative production algorithms, and measure the storage design before committing the rest of the product to it.