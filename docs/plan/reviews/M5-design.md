**Recommendation — revise M5 before implementation.** Keep the separation between message evidence, recorded links and patch candidates. The main problems are in the definition of a successful `check`, the scope of `resolve --write`, and the promise that `blame` changes nothing.

I reviewed the specification, all six packets, the relevant M4 contracts and the existing command infrastructure. These are design findings. I did not construct adversarial commits or test policy bypasses.

## Critical

### 1. The signing policy excludes the first publication

[ARCHITECTURE §5.7, line 404](docs/spec/ARCHITECTURE.md#L404)

> Every commit with one parent in that copy's history is accepted by `git verify-commit`.

[M4-3, line 21](docs/plan/tasks/M4-3-signing.md#L21) explicitly permits publication without a parent for the first publish. D47 incorrectly equates published commits with single-parent commits.

The first publication is therefore outside the specified verification set. This contradicts REQ-FORGE-003 and REQ-LEDGER-003.

**Recommendation:** Define the permitted topology of a published ledger. Include its root in signature verification. Treat an unexpected topology as an integrity problem. Correct M4-3 and `verify` at the same time.

### 2. Incomplete information can still produce a successful verdict

[ARCHITECTURE §5.7, line 402](docs/spec/ARCHITECTURE.md#L402)

> A record of a newer format touches a commit that would otherwise be a violation.

That condition is too narrow. An unreadable withdrawal can change which known links count. An unreadable link can change which sessions the transcript policy must inspect.

[FORMATS §3.0, line 85](docs/spec/FORMATS.md#L85) already establishes the stronger rule.

> A result that such a record could change […] says that it may be incomplete; `check` does not pass on it silently.

M5-1 also gives the transcript decision function no explicit indication that its set of linked sessions might be incomplete.

**Recommendation:** Make completeness an input to every policy. Allow status 0 only when the evidence establishes the entire policy. Apply D52's precedence to **certain** violations.

### 3. The closed-pipe convention conflicts with the policy exit statuses

[ARCHITECTURE §7.5, line 590](docs/spec/ARCHITECTURE.md#L590)

> A closed pipe on standard output ends a command quietly with status 0.

The existing implementation does precisely this in [output.rs:101](crates/cli/src/output.rs#L101), independently of the command's verdict.

That convention is appropriate for browsing history. REQ-FORGE-003 assigns a specific meaning to status 0 for `check`.

**Recommendation:** Preserve an established policy verdict when output closes. Return 2 if evaluation could not finish. Add an acceptance test with a closed output stream.

## High

### 4. `resolve --from --write` authorizes more than the range statement

[DECISIONS D52.5](docs/spec/DECISIONS.md#L556)

> The user says which commits it came from, and the record says `range`.

[ARCHITECTURE §5.7, line 396](docs/spec/ARCHITECTURE.md#L396)

> `--write` records […] evidence `trailer` and no origin for a named session; evidence `range` with the range's commit as origin for each session of each commit of `--from`.

These are different statements. A user supplying a source range can also record independent claims from the destination's message. The user may have intended to establish only the range's lineage.

**Recommendation:** Make `--from` exclusive for writes. Still display the destination's named sessions. Likewise, define explicitly whether accepting candidates also records independent message evidence.

Keep the single confirmation flag for candidates if that is the intended workflow. Specify that it accepts every eligible candidate in the evaluated set.

### 5. `resolve` conflicts with both evidence and withdrawal rules

[ARCHITECTURE §5.7, line 396](docs/spec/ARCHITECTURE.md#L396)

> Never written and said so: a pair that a person withdrew […] and a logical link that is already recorded.

Three corrections are needed.

- [FORMATS §3.1](docs/spec/FORMATS.md#L127) defines a logical link by commit, session, kind and origin. `range` and `patch-id` can be different observations of that same logical link. REQ-LINK-004 requires preserving different evidence. Deduplicate by evidence already represented.
- [FORMATS §3.2](docs/spec/FORMATS.md#L145) says that after every Void is answered, only manual links count. Such a pair is no longer withdrawn, but a new derived observation still cannot count. Exclude destination pairs with **any** Void and explain why.
- [FORMATS §3.1](docs/spec/FORMATS.md#L99) requires an origin different from the destination. M5-4 excludes self-candidates but leaves a `--from` range containing the destination unspecified.

Apply these decisions to the preview and the transaction using the same ledger state.

### 6. `blame --porcelain` does not establish a read-only operation

[ARCHITECTURE §5.7, line 388](docs/spec/ARCHITECTURE.md#L388)

> Nothing is written: no index refresh, no object.

I verified the following in the pinned Git 2.34.8 source.

- `builtin/blame.c:905` enables text conversion.
- `blame.c:244–267` can run text conversion and working-tree clean conversion.
- `diff.c:6990–7000` writes cached text conversions.
- `notes-cache.c:51–95` writes Git objects and updates the notes cache ref.

The working-tree blame implementation constructs its temporary blob and index changes in memory. That addresses only part of the footprint.

Configured conversion programs can also perform their own filesystem or network operations. Git's lazy-fetch setting does not constrain those programs.

**Recommendation:** Specify which Git settings are supported. Disable text conversion for this operation and establish a safe rule for working-tree clean filters. Test the index, object database, refs and network activity on both supported Gits, including configured conversions and partial clones.

The current claim of identical attribution under all user settings needs qualification.

### 7. Paging history needs a stable starting point

[ARCHITECTURE §5.7, line 386](docs/spec/ARCHITECTURE.md#L386)

> The commits of the range […] in the order of `git rev-list`, one line each.

The packet requires pieces of 1,000 commits but leaves the walk unspecified.

With separate `rev-list --skip` calls against a moving `HEAD`, an ordinary new commit between pieces repeats the last commit of the previous piece. Moving `HEAD` back one skips the next commit. Moving either endpoint of a range can change membership more substantially.

I checked the boundary arithmetic with an in-memory simulation.

**Recommendation:** Resolve the complete revision selection once, including exclusions. Prefer one streaming revision walk. If the host cannot support that yet, paginate an immutable selection and document the repeated-walk cost. Apply the same rule to M5-5.

Add tests that move refs between pieces and compare against the original selection.

### 8. The transcript policy cannot always distinguish statuses 1 and 2

[ARCHITECTURE §5.7, line 403](docs/spec/ARCHITECTURE.md#L403)

> No remote has it (`--fetch` asked and nothing found).

M4-5a distinguishes absence, an unreachable remote and content refused during validation. M5-1 reduces the fetch result to whether it found nothing.

That loses information required for the verdict.

| Observation | Recommended status |
|---|---:|
| Every current snapshot is present and valid | 0 |
| The ledger establishes never captured, purged or completely scrubbed | 1 |
| Content is demonstrably damaged | 1 |
| Every eligible remote conclusively reports absence | 1 |
| A necessary remote is unavailable or access is refused | 2 |
| Content is missing and fetching was not requested | 2 |
| A newer format prevents a complete decision | 2 |

A diverged session also needs a result for **each** current snapshot. Finding one valid snapshot does not complete the check.

**Recommendation:** Preserve the retrieval outcomes through the core interface. Add reasons for inconclusive retrieval and incomplete history.

## Medium

### 9. The definition of `isKnown` requires a lookup the design excludes

[FORMATS §8, line 451](docs/spec/FORMATS.md#L451)

> `isKnown` says whether the ledger has an entry or a link of that session.

[ARCHITECTURE §5.7, line 386](docs/spec/ARCHITECTURE.md#L386)

> The ledger is asked by path for each commit (no enumeration).

A session can be known exclusively through a link on another commit. Links are filed by commit. There is no session-to-link index, as §7.5 explicitly acknowledges.

A direct lookup cannot establish that the session is unknown.

**Recommendation:** Make `isKnown` optional when the answer cannot be established, or narrow its definition to the existence of a SessionEntry. I prefer the former.

### 10. The message fallback has contradictory coverage

[ARCHITECTURE §5.7, line 384](docs/spec/ARCHITECTURE.md#L384)

> Every command that shows the sessions of commits (`show`, `log`, `blame`, `sessions` with a range) therefore reads the message of each commit it shows.

[FORMATS §8, line 451](docs/spec/FORMATS.md#L451)

> In `sessions` with a range a session that is only named is not listed.

M5-2 explicitly prohibits changing `sessions.rs`. REQ-LINEAGE-002 requires query fallback.

**Recommendation:** Decide whether `sessions` is a catalogue of recorded sessions or also a discovery command. I would retain the catalogue semantics and explicitly document the exception in PRODUCT, ARCHITECTURE and D52.

Also distinguish the 64-key display limit from policy evaluation. Specify the handling of unreadable commit messages and identities. M5-2's assumption that commits are always available in partial clones conflicts with §7.3.

### 11. The three-status contract still has undecided combinations

[ARCHITECTURE §5.7, line 406](docs/spec/ARCHITECTURE.md#L406)

> The status is 1 when any policy is violated, otherwise 2 when anything was not checked, otherwise 0.

The following cases still need explicit answers.

- A definite violation alongside a queue that could not be drained.
- A shallow range with only `transcripts` requested.
- A shallow code repository with only `signed` requested.
- A missing verification program or unreadable signature configuration.
- An existing store without a local ledger.
- An empty range under each policy.

FORMATS §8 also calls the result the worst in exit-status order, which is ambiguous because 1 takes precedence over 2. Its closed reasons omit several of these cases.

**Recommendation:** Separate command-level failures from policy outcomes. Specify which conditions prevent evaluation entirely, then apply D52's precedence to the remaining results. Require the status-2 JSON `error` member alongside any available policy results.

## Packet acceptance problems

| Packet | Specification sentence | Finding |
|---|---|---|
| [M5-1 §Acceptance 2](docs/plan/tasks/M5-1-reading-core.md#L33) | “Every key returned occurs in the message as a whole line.” | The whole line contains the trailer name too. Assert that each key came from a complete line matching §7. |
| [M5-2 §Acceptance 4](docs/plan/tasks/M5-2-log-named.md#L33) | “Escaped and cut as `show` does.” | Existing `show` escapes but does not truncate subjects. Its range limit is 1,000, while the packet claims 10,000. Define the intended truncation and correct the limit. |
| [M5-3 §Design 3](docs/plan/tasks/M5-3-blame.md#L18) | “A header line of at most 4 KiB.” | Git emits the commit subject as porcelain `summary` metadata. Valid subjects can exceed this limit, including M5-2's fixture. Specify which metadata can be skipped and test long subjects. |
| [M5-4 §Acceptance 6](docs/plan/tasks/M5-4-resolve.md#L32) | “The crash harness the suite has for `link`.” | The existing kill-at-each-Git-call harness is for `import` and private to `concurrency.rs`. Permit extracting a shared helper or explicitly assign a new harness. |
| [M5-5 §Acceptance 5](docs/plan/tasks/M5-5-check.md#L29) | “After `resolve --write` the same range holds.” | An unmarked candidate creates no `linked` obligation. An address-marked candidate needs explicit candidate acceptance. Split these cases from the named-session case. |
| [M5-6 §Acceptance 1](docs/plan/tasks/M5-6-e2e-reading.md#L28) | “Those whose command exists pass against the real binary.” | `show` already exists and lacks `named`. Its new tests must fail before M5-2. Permit failures for missing behaviour as well as missing commands. |

There is also a coordination problem. M5-2 through M5-5 require the entire e2e package to pass, while M5-6 intentionally introduces failing tests ahead of those commands. Give intermediate packets targeted acceptance runs and retain the entire package as the milestone gate.

## What would change my mind

I would approve the design after three pieces of evidence.

1. An exhaustive policy decision table covering incomplete evidence, retrieval outcomes, signature history, combined policies and output failure.
2. A resolution decision table covering overlapping evidence, answered Voids, source ranges and repeated writes.
3. Real-Git trials demonstrating the read-only blame contract on both versions and stable history traversal while refs move.

The overall design is worth keeping. These changes concern the contracts that implementers and acceptance testers must agree on before they work independently.

**Verification limits:** I inspected the existing source, specifications and pinned Git 2.34.8 source. I did not run repository-changing experiments, the gate or live Git 2.56.1 blame trials. No files were modified.