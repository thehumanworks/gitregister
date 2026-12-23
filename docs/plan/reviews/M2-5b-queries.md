VERDICT: BLOCK

The change can select the wrong session, silently omit recorded links and report damaged transcripts as available. These are correctness failures in the main query commands.

## Findings

### 1. Blocking — Session ID lookup excludes sessions known only through links

**`crates/cli/src/named.rs:75–96`, `crates/cli/src/link.rs:71–84`**

The resolver searches only `sessions/` and `tombstones/`. The ledger also knows sessions through links, and `sessions --json` returns their IDs.

After `link HEAD codex:example`, using the returned full session ID for `unlink` fails if the session has never been captured. Worse, when a captured session and a link-only session share an eight-digit prefix, the resolver silently selects the captured session.

The writer also resolves the prefix before acquiring the lock and retains that decision across retries.

**Fix:** Resolve against every session known to the ledger. For writes, resolve against the ledger revision used for each plan. Add collision tests involving link-only sessions and concurrent additions.

### 2. Blocking — Newer link and withdrawal records disappear from query results

**`crates/cli/src/content.rs:162–165`, `crates/cli/src/sessions.rs:161–179`, `crates/cli/src/transcript.rs:129–137,256–259`**

`has_unknown_classes` detects only records without a recognized envelope key. A version-2 Link or Void has a recognized commit key and therefore escapes this check.

For example, a commit with a readable link and a newer Void can still appear in the session's commit count and transcript links without any warning. A range containing only a newer Link can return an empty list with `mayBeIncomplete: false`.

This violates REQ-NFR-007 and FORMATS §3.0.

**Fix:** Propagate uncertainty from newer commit records into session listings, filtered results and transcript link lists. Test newer Links and Voids independently of entirely unknown record classes.

### 3. Blocking — Large ledgers produce incomplete answers with status 0

**`crates/cli/src/sessions.rs:176–207,237–242`, `crates/cli/src/transcript.rs:140–146,250–263`**

Two separate fallbacks lose information.

- `sessions` loses every link-only session. The JSON form also loses the warning that counts were omitted because the warning exists only in the text lines.
- `transcript` converts an unknown set of linked commits into an empty list. Its JSON document reports `links: []` and full access even when links exist.

`crates/cli/tests/cli/sessions.rs:224,239–249` explicitly accepts the missing session and requires empty stderr, contradicting FORMATS §8.

**Fix:** Read links in bounded batches, preserving session membership and withdrawal semantics. Where a complete answer cannot be produced, report that explicitly. Never represent unknown links as an empty set.

### 4. Major — `show` trusts session content that `transcript` correctly refuses

**`crates/cli/src/content.rs:177–225,253–261`, `crates/cli/src/show.rs:129–146`**

The optimized reader constructs a partial session tree, supplies `MODE_FILE` for every object and substitutes the manifest's stated digest for the unread transcript's digest. It never validates the containing session commit.

A transcript replaced with different bytes of the same length remains `here`. The subsequent digest failure merely suppresses the first prompt. The title can still appear.

The existing test at `crates/cli/tests/cli/show.rs:453–469` checks that the replacement prompt is hidden but accepts successful output without checking the damaged state.

**Fix:** Use the host's validated session reader or an equivalent batched implementation. Propagate digest and parsing failures as distinct availability states. Cover incorrect modes, invalid session commits, additional files and same-length corruption.

STATUS already acknowledges part of this issue for M2-5c.

### 5. Major — `show` reads unbounded aggregate data before enforcing the ledger limits

**`crates/cli/src/content.rs:99–131,274–305`, `crates/cli/src/show.rs:117–118`**

`show` loads candidate link and void blobs before `read_ledger_part` enforces the file-count and aggregate-byte ceilings.

The 64 MiB batching limit constrains each Git invocation. The accumulated `loaded` map retains every batch.

A commit directory containing 10,000 distinct 64 KiB blobs therefore causes approximately 625 MiB of content to be loaded before the 512 MiB ledger limit can reject it.

**Fix:** Enforce the aggregate limits before requesting content. Move the discovery read into the host and reuse the validated records.

### 6. Major — A non-commit range endpoint can select the entire history

**`crates/cli/src/code.rs:124–130`**

The code checks whether range endpoints resolve to commits only when Git returns an empty list.

I verified with the pinned Git 2.56.1 that `HEAD:AGENTS.md..HEAD` returns the same 134 commits as `HEAD`. The left endpoint is a blob. Git's single-commit verification rejects the expression.

Both `show` and `sessions` can consequently answer a different question from the one intended.

**Fix:** Validate both endpoints before accepting a range, including nonempty results. Extend `crates/cli/tests/cli/sessions.rs:162–193` with a blob and tree on the left.

### 7. Major — The human-readable evidence overstates what was established

**`crates/cli/src/view.rs:235`**

The explanation for `tool-commit` says “a shell command of the session made the commit”.

ARCHITECTURE §5.2 explicitly defines a heuristic. A command that merely mentions the relevant Git words can qualify. The current wording presents the inference as established authorship.

**Fix:** Describe the observed evidence and its uncertainty. For example, “a session command matched this commit by timing and command or output”. Update the corresponding expected wording in `crates/cli/tests/cli/show.rs:109`.

### 8. Major — Failed Git checks can be interpreted as successful answers

**`crates/cli/src/code.rs:141–156`**

The endpoint validation and shallow-repository checks discard Git's exit status. An unsuccessful shallow check with empty stdout becomes `false`. An unsuccessful endpoint check with empty stdout can pass because there are no reported missing objects.

The failure-injection test at `crates/cli/tests/cli/show.rs:497–523` injects host errors. It does not exercise Git returning a nonzero status inside a successful host call.

**Fix:** Check the exit status and validate the complete response of each Git operation. Add tests returning nonzero Git statuses and malformed successful output.

### 9. Minor — Oversized session trees lose the documented JSON failure shape

**`crates/cli/src/transcript.rs:80–95`**

A session tree exceeding the 1,023-file ceiling produces `StoreError::TooLarge`. It bypasses the structured damaged-session handling and returns only the generic `error` member.

A caller cannot distinguish this damage from an unrelated operational failure using the documented session and transcript fields.

**Fix:** Map session-tree size failures to the structured damaged response. Test exactly 1,023 files and one file over.

## Requirements checked

| ID | Result | Evidence |
|---|---|---|
| REQ-QUERY-001 | Not met | Incorrect availability, missing prompts and invalid range handling. Findings 4 and 6. |
| REQ-QUERY-002 | Not in this change | `log` belongs to M5. |
| REQ-QUERY-003 | Not in this change | `blame` belongs to M5. |
| REQ-QUERY-004 | Not in this change | `why` belongs to M5. |
| REQ-QUERY-005 | Not met | Session resolution, large-ledger fallbacks and range handling. Findings 1, 3 and 6. |
| REQ-QUERY-006 | Not met | The nine JSON examples cover ordinary cases. Findings 2, 3 and 9 expose uncovered cases. |
| REQ-LINK-001 | Met | Core groups by commit and session and supports many-to-many relationships. |
| REQ-LINK-003 | Not met | Link-only sessions cannot reliably be addressed or listed. |
| REQ-LINK-004 | Met | Existing link planning and logical-link aggregation preserve repeated observations and combine evidence. |
| REQ-LINK-006 | Met | Logical links retain kind, origin, evidence, earliest time and observation count. |
| REQ-LINK-007 | Not met | The query explanation overstates the evidence. Automatic attribution itself belongs to M3. |
| REQ-LINK-009 | Not met | Withdrawal and correction logic is sound for resolved keys, but ambiguous IDs can select the wrong pair. |
| REQ-CAPTURE-005 | Met | Current snapshots, divergence and explicit snapshot selection are represented separately. |
| REQ-NFR-005 | Not met | `show` still opens transcripts. D40 explicitly schedules the manifest change for M2-8. |
| REQ-NFR-007 | Not met | Newer commit records can disappear without an incomplete-result warning. |
| REQ-NFR-008 | Not met | The optimized content reader bypasses structural validation and aggregate limits. |

## Verification and scope

I confirmed that the supplied diff matches the working-tree diff from `f0bf6c4` byte for byte.

I found no direct terminal escape bypass in the changed rendering paths. Text, JSON and diagnostic output use the shared escaping rules. The ordinary query paths take no explicit store lock or write operation. Withdrawn pairs are excluded from ordinary counts and transcript links.

The changed pure-crate code introduces no obvious unchecked indexing, arithmetic overflow or unbounded recursion. No proof harness or verification perimeter was changed. The performance tests remain opt-in measurements and do not enforce the latency target.

**GATE-BLOCKED:** `scripts/gate fast` could not complete in the read-only sandbox. Source rules, verification perimeter, requirement references, shell lint and formatting passed. Dependency checking, Clippy and tests were blocked by denied temporary-file and Cargo lock writes. I did not independently reproduce the reported test or mutation results.

No files were modified.

## Questions for the architect

1. **Was the adapter change explicitly authorized?** The packet forbids adapter edits, but the diff introduces `write_filtered_view`. I recommend retaining the implementation and recording the scope exception.
2. **Should `show --all` expose answered withdrawals?** D28 says it shows the Void and its answering link. The current implementation exposes only open withdrawals. FORMATS §8 describes the current implementation.
3. **Should the packet be updated to match the accepted interface?** It still specifies `--withdrawn`, different missing-transcript exit statuses and refusal to create a store. I recommend aligning it with ARCHITECTURE §4.1, §7.5 and FORMATS §8.