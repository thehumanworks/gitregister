VERDICT: BLOCK

The transport has a blocking ref-selection problem, incomplete object checks, and a gap in the store lock. The existing tests cover many normal Git behaviours well, but miss these cases.

## Findings

### 1. Blocking — A lease does not guarantee the intended destination ref

`crates/core/src/sync/transport/command.rs:152–158`  
`crates/host/tests/transport/push.rs:369–396`

D45 point 16 assumes that the expected old value prevents Git from writing a branch whose name resembles the ledger.

Git 2.34.8 uses the same abbreviated-name matching for the destination and its lease. I verified this in its source, in `remote.c:1178–1209,2535–2548` and `refs.c:517–544`.

**Failing scenario.** The ledger disappears between the look and the push. A branch with the corresponding name remains at the expected commit. The lease matches that branch too. Git can update it and subsequently update its tracking ref in the code repository.

The existing test covers creation with an empty expected value and ambiguity when both refs exist. Neither covers this case.

**Fix.** Revisit D45 point 16. Require exact destination matching at the point of the update. Add a regression test that checks both the remote's branches and the complete local footprint after the race.

### 2. Major — A push accepts commits that exist only in the code repository

`crates/host/src/transport/mod.rs:135–139,216–249`  
`crates/cli/tests/cli/hook/git.rs:367–373`

`check_expected` checks old objects. `check_parent` skips creation and does not run for session refs. Neither establishes that every new commit exists in the store.

**Failing scenario.** The new CLI test explicitly supplies the code repository's `HEAD` as the initial ledger and expects `End::Taken`. Its store was freshly created. Git can resolve the commit through the alternate object directory.

**Fix.** Check every new object in the store alone before starting the push. Require a commit of the correct object format. Change the hook test to publish a store commit and add a separate refusal test for a code-only commit.

### 3. Major — Fetch can report a blob or tree as a complete commit

`crates/host/src/transport/fetch.rs:117–133`

`is_whole` treats a successful `rev-list --objects --quiet` as proof that the requested object is a commit.

**Failing input.** I ran the exact check against the blob for `HEAD:Cargo.toml` and the tree for `HEAD:crates`. Both returned status 0 on Git 2.34.8 and 2.56.1.

Consequently, `Fetched::Whole` can describe an object that violates its documented contract. Subsequent store validation can reject it, but the transport has already reported the wrong result.

**Fix.** Check the object's type in the store before accepting the connectivity result. Add blob, tree and annotated-tag fixtures.

### 4. Major — The store lock does not cover every fetch writer

`crates/host/src/real.rs:163–165,204–209`  
`crates/host/tests/transport/fetch.rs:233–269`

The host lends the lock to `git fetch` through standard input. Git replaces that input when it starts `index-pack`.

I verified this in Git 2.34.8's `fetch-pack.c:959–961`. Its `builtin/index-pack.c:336–337` creates a temporary pack whose name matches the cleanup rules in `store_io/leftovers.rs:334–337`.

**Failing scenario.** After the parent processes terminate, a surviving `index-pack` can still be writing when another writer acquires the lock and removes unfinished packs.

The test deliberately preserves standard input in a shell child. It therefore proves a different inheritance behaviour from Git's actual pack writer.

**Fix.** Ensure the pack writer retains the lock for its entire lifetime. Add an interruption test involving the actual pack writer and a concurrent cleanup.

### 5. Major — Git 2.34 can still fetch during an unlocked push

`crates/host/src/transport/mod.rs:116–119,216–231`  
`crates/host/tests/transport/push.rs:97–110`

The implementation explicitly acknowledges this remaining case. `check_expected` accepts any present object without checking its type or completeness.

**Failing scenario.** A partial clone has the expected commit in the store without its tree and files. The new commit continues it. The existing test constructs this situation and expects a successful push.

That test checks the code repository's footprint. It does not establish that the push performed no additional fetch or store write.

**Fix.** Require sufficiently complete store objects before an unlocked push on affected Git versions. Test that no secondary fetch occurs.

### 6. Minor — Session metadata is subject to the transcript size limit

`crates/host/src/transport/fetch.rs:206–215`

The copy path compares the largest blob of a session against `transcript_bytes`. This includes the format marker and manifests.

**Failing scenario.** A valid small transcript fits a configured limit of 16 bytes. The mandatory format marker alone is 22 bytes. If Git leaves the objects for the copy path, that path refuses the session.

The existing store reader separates metadata limits from transcript limits in `store_io/session.rs:203–209,248`.

**Fix.** Apply the appropriate limit to each file type. Test the same valid session through direct fetch and the copy path.

### 7. Minor — The push-result test accepts contradictory evidence

`crates/core/src/sync/transport/report.rs:61–64,98–116`  
`crates/host/tests/transport/answers.rs:304–308,331–345`

The parser discards the source field. Success depends solely on the destination and a recognised positive flag.

**Failing input.** The test supplies `+` and a source of `x` for every change, including a deletion. It expects every change to succeed.

**Fix.** Use realistic porcelain lines in the fixture. Test incompatible deletion and update results separately. Preserve enough information to reject a result inconsistent with the requested operation.

## Requirements checked

The assessments below concern the transport portion of each requirement.

| ID | Result | Evidence |
|---|---|---|
| REQ-STORE-001 | Not met | Code-only commits are accepted as register push sources. |
| REQ-STORE-003 | Met | SHA-1, SHA-256 and linked-worktree fixtures exist. Partial SHA-256 combinations are skipped. |
| REQ-STORE-004 | Not met | Finding 1 contradicts the guaranteed unchanged ref footprint. |
| REQ-STORE-007 | Not met | Findings 4 and 5 leave store writers outside the lock. |
| REQ-SYNC-005 | Not met | The normal moved/refused comparison is implemented, but destination matching and contradictory results remain unresolved. |
| REQ-SYNC-006 | Not met | Findings 1 and 2 concern separation of register and code repository state. |
| REQ-SYNC-009 | Not met | Git-native transport and configuration handling exist. Exact destination behaviour remains unresolved. |
| REQ-PRIV-001 | Not met | The Git 2.34 partial-clone case permits an additional fetch during push. |
| REQ-NFR-006 | Met | The reviewed result types omit remote words and URLs from their custom `Debug` implementations. URL-cleaning and diagnostic tests passed. End-to-end logging remains unverified. |
| REQ-NFR-008 | Not met | Object-kind validation and session copy limits have gaps. |
| REQ-NFR-009 | Not met | Findings 3, 5 and 6 concern completeness and partial clones. |
| REQ-VER-001 | Met | No new unchecked indexing, arithmetic, recursion or panic construct found in the changed pure production code. |
| REQ-VER-002 | Not met | The pure size-limit decision remains in the host's `check_limits` function. |
| REQ-VER-003, REQ-VER-005 | Not in this change | No proof harness or verification perimeter changes. |
| REQ-SYNC-001–004, REQ-SYNC-007–008 | Not in this change | Consent, selection, retries and user-facing commands belong to subsequent packets. |

## Verification

- Confirmed the supplied diff's product and test changes match the current tree using Git's stable patch ID.
- **47 tests passed** using existing build artifacts from a checkout whose relevant source and test directories matched this tree. These comprised 36 core tests, 10 host tests and one CLI hook test.
- Inspected the pinned Git 2.34.8 source and ran read-only object checks with both supported Git versions.
- Found no ignored tests, loosened lints, reduced proof bounds or new dependencies in the diff.

**GATE-BLOCKED:** Nix could not open its cache lock under the read-only sandbox. I did not rerun the full gate, repository-writing integration tests, crash scenarios or mutation suite. Findings based on source inspection are distinct from runtime reproduction above.

No files were modified.

## Questions for the architect

1. Will D45 point 16 be revised to require exact destination matching even when the intended ref disappears during a push?
2. Should the transport itself enforce that every published commit is complete in the store? I recommend making this an enforced precondition.
3. How should the lock remain with Git's actual pack writer after its parent exits?
4. Will M4-2b enforce D50's single-push-URL restriction separately? The current `Remote::check_push` accepts multiple push URLs, and the transport tests explicitly expect that behaviour.
5. Can the acceptance run include interrupted fetches, SHA-256 partial clones, and direct observation of maintenance and hook execution on both Git versions?