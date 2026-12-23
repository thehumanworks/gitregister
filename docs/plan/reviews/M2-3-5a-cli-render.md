VERDICT: BLOCK

The main blockers are incorrect ledger counts, incomplete terminal escaping, and store writes that can escape the intended directory. The Markdown and HTML renderers passed the independent parser checks I ran.

## Findings

### Blocking

1. **`status` reports incorrect exact counts for newer records.**  
   `crates/cli/src/tally.rs:170–188`, `crates/cli/src/status/show.rs:100–110,185–194`

   The existing test at `crates/cli/tests/cli/counting.rs:218–233` demonstrates the defect. The same ledger produces these results depending on the opening limit.

   | Records opened | Links | Newer records | Lower bounds |
   |---|---:|---:|---|
   | All | 1 | 2 | None |
   | By path | 2 | 1 | None |

   I ran this test. It passes because it explicitly expects both answers.

   A version 2 Link need not identify a session. Its path cannot establish a linked pair. The equivalent problem affects session entries. `newerFormat` is also reported as exact despite unopened records.

   **Fix:** Count only established pairs and sessions. Mark every affected number as incomplete, including `newerFormat`. Extend the comparison property test to generate unknown versions and classes.

2. **The absence of tombstones does not establish a current snapshot.**  
   `crates/cli/src/tally.rs:184–188`

   Consider two SessionEntry records for one session. Snapshot A replaces B and B replaces A. Neither entry replaces itself, so both pass the record-level rule. The full reader at `crates/core/src/ledger/session.rs:114–139` excludes both snapshots. The path-based tally counts one session and claims that number is exact.

   This also makes the missing-transcript count potentially too high.

   **Fix:** Treat multiple unopened entries of a session as unresolved unless the reader can establish that at least one snapshot is current. Add a replacement-cycle case to the property test.

3. **Terminal escaping omits 142 characters required by §7.5.**  
   `crates/render/src/terminal.rs:62–72,102–108`, `crates/render/src/visible.rs:43–60`

   I passed every non-NUL character covered by the specification through an invalid CLI option. Both standard error and JSON output retained 142 prohibited characters literally, including U+200B, U+2028, U+2029, U+FEFF and the tag characters.

   `crates/render/tests/terminal.rs:12–34` explicitly expects the smaller character set. Its exhaustive Unicode test therefore passes.

   **Fix:** Use `visible::is_hidden` in both terminal writers. Encode supplementary characters as JSON surrogate pairs. Update the independent expected character set and test the complete CLI output.

   M2-5b already schedules this correction. The current change does not meet the updated contract.

4. **`init` and `doctor` do not guarantee that writes stay inside the register.**  
   `crates/cli/src/init.rs:16`, `crates/cli/src/doctor/facts.rs:127–134`, `crates/host/src/store.rs:37–61`, `crates/host/src/files.rs:149–153,194–201`

   Source inspection shows that `init` follows an existing symbolic link at the register directory. Store creation and unfinished-store cleanup consequently operate in the linked directory.

   `doctor` checks the lock with non-following metadata, then opens it through a write-capable, creating operation that follows symbolic links. A dangling lock symlink can cause a file to be created elsewhere.

   **Fix:** Reject redirected register directories and lock files before operating on them. Give `doctor` a non-creating lock probe. Add footprint tests that include symbolic links and check their destinations.

### Major

5. **A damaged store is reported as empty, with success.**  
   `crates/cli/src/status.rs:59–62`, `crates/cli/src/status/show.rs:12–24`

   A store directory without a regular `HEAD` produces `Recorded::default()`. The result claims zero sessions, zero links and zero withdrawals, with exit 0. The test at `crates/cli/tests/cli/status.rs:182–192` requires that exit status but never checks the recorded counts.

   **Fix:** Return unavailable counts, `recorded: null`, an error explaining the damage and exit 2. Keep the ordinary uninitialized-store case separate.

6. **Transcript availability accepts the wrong object type and can combine different store revisions.**  
   `crates/cli/src/status/recorded.rs:28–54,77–92`

   Every `cat-file --batch-check` response that does not end in ` missing` counts as available. I confirmed that Git reports a tree as a successful response too. A tree at the expected transcript path would therefore count as a transcript.

   Separately, a writer can replace snapshot A with B after `status` reads the ledger but before it checks the session ref. The command then checks A against B's tree and can report an exact missing count that was wrong both before and after the write.

   **Fix:** Validate response type and size. Read session objects through stable commit IDs and retry or report incomplete results when the relevant refs move.

7. **The large-ledger path bypasses the ledger file ceiling.**  
   `crates/cli/src/status/recorded.rs:31–47`, `crates/cli/src/tally.rs:73–83`

   A ledger containing 1,000,001 files can fit inside the host's 256 MiB process-output limit. The path reader accepts it without enforcing §7.2's 1,000,000-file limit. The subsequent partial read checks only the selected directories.

   **Fix:** Enforce the ledger ceiling while consuming the listing, including `format`. Validate modes and object types before using paths as evidence. M2-2b already schedules moving this read into `Store`.

8. **Usage errors reproduce arbitrary argument contents.**  
   `crates/cli/src/parse.rs:98–110,129–138`

   I ran `gitregister status --json FAKE_PRIVATE_VALUE`. The unexpected argument appeared in full in both the JSON error and standard error. An accidentally supplied token or transcript fragment follows the same path.

   **Fix:** Identify unexpected arguments by position and expected syntax. Omit their values. Preserve useful spelling suggestions without reproducing unrestricted input.

9. **`doctor` failures do not follow the JSON failure contract.**  
   `crates/cli/src/doctor.rs:15–30`, `crates/cli/src/output.rs:55–61`

   I ran `gitregister -C / doctor --json` and repeated the check with Git unavailable. Both returned exit 1, a document containing only `checks`, and empty standard error.

   Section 7.5 requires an `error` member on failure. The packet explicitly requests exit 1 for failed checks, while §7.5 also assigns missing Git and missing repositories to exit 2.

   **Fix:** Include an actionable error summary alongside the checks. Resolve the exit-status conflict and test both operational failures and negative check results.

10. **The parser loses or invents JSON output on errors.**  
    `crates/cli/src/parse.rs:199–206`, `crates/cli/src/lib.rs:64–71,88–92`

    I reproduced all four cases.

    | Arguments | Actual output |
    |---|---|
    | `status --help --json` | `{}`, exit 0 |
    | `status --version --json` | `{}`, exit 0 |
    | `-C --json status --bad` | JSON despite `--json` being a directory value |
    | `-C -- status --json --bad` | No JSON despite an explicit JSON option |

    **Fix:** Preserve option and command information during parsing, including consumed values. Define the help/version combination explicitly and never return an empty successful answer.

11. **`doctor` misidentifies interrupted writes.**  
    `crates/cli/src/doctor/facts.rs:158–176`

    An intentionally retained `.keep` file produces an unfinished-write warning. An isolated `packed-refs.lock` or ledger ref lock produces no such warning. D31 explicitly distinguishes these cases.

    **Fix:** Share the classification rules with the store cleanup implementation. Test each leftover independently, including an intentionally retained pack.

### Minor

12. **The waiting-event lower bound can exceed the actual count.**  
    `crates/cli/src/place.rs:42–49`

    The listing limit counts directory entries before filtering. An `events` directory containing 99,999 event files, the `failed` directory and one temporary file exceeds the limit. The command reports at least 100,000 events. Non-UTF-8 entries are also silently omitted from exact counts.

    **Fix:** Bound the count of confirmed event files. Report uncertainty when the listing cannot establish it.

13. **The command-table test cannot distinguish exit 1 from exit 2.**  
    `crates/cli/tests/cli/table.rs:78–81`

    Comparing `ran.status` with `ran.status.max(1)` accepts every nonzero exit status, including incorrect ones.

    **Fix:** Give each command an independently specified expected status and assert equality.

14. **The ledger-counting algorithm belongs in the pure core.**  
    `crates/cli/src/tally.rs:71–218`

    Path interpretation, group selection and ledger counting require no I/O. They currently live outside the pure-crate perimeter despite REQ-VER-002. This also leaves the new counting logic outside the mutation-testing scope.

    **Fix:** Move the algorithm into `core`, retain the configurable opening limit, and leave Git execution and presentation in the CLI.

## Requirements checked

| ID | Result | Evidence |
|---|---|---|
| REQ-QUERY-005 | met | Markdown and HTML rendering and all seven kind-filter combinations passed the selected tests. CLI integration belongs to M2-5b. |
| REQ-CAPTURE-006 | met | Both page formats use the shared active-time calculation and passed the view comparison. |
| REQ-QUERY-009 | not met | Findings 1, 2, 5, 6 and 12. |
| REQ-QUERY-006 | not met | Findings 9 and 10. |
| REQ-INST-003 | not met | Findings 9 and 11. |
| REQ-INST-005 | not met | Findings 9 and 10. |
| REQ-STORE-001 | not met | Finding 4. |
| REQ-STORE-003 | met | Object-format-independent paths and explicit SHA-1, SHA-256, bare and worktree test cases. Source review only. |
| REQ-STORE-004 | not met | Finding 4. |
| REQ-NFR-006 | not met | Finding 8. |
| REQ-NFR-007 | not met | Finding 1. |
| REQ-NFR-008 | not met | Findings 3, 6 and 7. |
| REQ-VER-001 | met | Render retains the pure-crate lint perimeter. I found no new unchecked arithmetic, recursion or panic construct in its production code. |
| REQ-VER-002 | not met | Finding 14. |
| REQ-REDACT-001 | not in this change | Neither packet adds a transcript storage writer. |
| REQ-INST-001, REQ-INST-002 | not in this change | Hook installation belongs to M3. |
| REQ-VER-003 | not in this change | No proof harness changed. |

## Questions for the architect

- Should `doctor` return 2 when Git or the repository is unavailable? I recommend reserving 1 for checks that completed and found a defect. The packet and §7.5 need one explicit rule.
- Must the arguments displayed in a `json` Markdown fence remain parseable JSON? The current visible-character transformation can introduce `\u{…}`, which JSON does not accept. I recommend JSON-compatible escapes inside argument blocks.
- Is the version-only binary identity check intentional? Two different builds can print the same version. The current check establishes version agreement only.

## Verification

I confirmed that the reviewed crate sources match the supplied diff. **70 selected tests passed** using existing test executables, including the independent `cmark-gfm` and Python HTML parser checks. I also exercised the existing CLI binary directly.

I found no Markdown or HTML escape failure in those checks.

**GATE-BLOCKED:** The read-only sandbox prevented Nix from opening its fetcher lock. I could not rebuild, run the full gate, perform mutation testing or create temporary repositories to reproduce the filesystem and concurrency findings. Those findings are based on source inspection.

No files were modified.