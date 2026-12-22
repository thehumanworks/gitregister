**Recommendation: keep the expected ledger and session decisions, but tighten the vectors and correct two packet properties before accepting M1-6 and M1-7.** All 71 decision cases agree with the specification. Both commit examples use synthetic tree IDs. All 35 invalid trees are genuinely invalid.

## 1. Findings, most serious first

**High — M1-6 acceptance 5(d) is false for valid ledgers.** [FORMATS §3.1–3.2](docs/spec/FORMATS.md#32-void) permits a manual link whose `after` names a missing record. It also determines whether a Void is answered from the record set alone.

I reproduced a counterexample using `unlink: a pair with no record`. First add a manual link naming the prospective Void's ID, `391d1990…`. The specified `unlink` then creates an already-answered Void. The pair remains active and repeating the command writes another Void. Resolve this in the specification before requiring the property.

**Medium — M1-7 acceptance 6(a) overstates idempotence.** `nothing is left: the ref is deleted` already demonstrates the problem. Both inputs contain the same replaced snapshot, and merging them returns nothing. Under §4, `merge(A,A) = filter(A,ledger)`. Require identity only for already-filtered inputs.

**Medium — Both unnamed `session_commits` cases use the wrong Git tree ID for their entries.** [trees.json:4009](docs/spec/vectors/trees.json#L4009) and [4028](docs/spec/vectors/trees.json#L4028).

| Object format | Supplied ID | Computed ID |
|---|---|---|
| SHA-1 | `4b825dc6…` (empty tree) | `b05c4994cf00bad89ddf521d5e33b1b169482f52` |
| SHA-256 | `476324fc…` | `7d748aaa7a67a6bc0b4767ab26d97767ef247a59edd030f00a715ad14953b42d` |

The commit bytes are correct **given the supplied IDs**. M1-7 explicitly excludes computing Git IDs, so these work as serializer tests. I recommend real IDs for internally consistent fixtures.

## 2. Invalid cases with overlapping failures

| Case | Additional failure | Smallest correction |
|---|---|---|
| `a manifest that is not canonical` | Manifest hashes to `1ef4a9ed…`, directory is `963221ce…` | Rename both files' directory to the actual hash. |
| `a manifest that is a session entry` | Manifest hashes to `dfebc065…`, directory is `963221ce…` | Same correction. |
| `a transcript with one byte more` | SHA-256 also differs | Give the manifest the actual transcript hash but the wrong size, then recompute its directory. |
| `a blob that is not a valid record` | Missing `commit` also prevents checking its path key | Keep `commit` and omit only `evidence`. |

The packets' required error assertions mitigate these overlaps. A rejection-only test could pass for the wrong reason.

## 3. Missing or insufficiently discriminating cases

| Rule | Smallest useful case |
|---|---|
| §3.0, preserve unknown records through merge | Merge a future Link and an unknown type with an ordinary ledger. Assert exact bytes and count. Add a future SessionEntry with a wrong session key path. |
| §3.1, logical identity and ordering | One pair with all five kinds and two distinct origins of the same kind. Include a 64-character commit ID. |
| §3.2, pair isolation | Same commit, two sessions. A manual link in one names the other's Void. The latter remains withdrawn. |
| §3.3, longest snapshot wins | Make the longer snapshot have the **larger** ID. Every existing unequal-size choice also favours the smaller ID. |
| §3.3, conflicting snapshots rank last | One short uncontested snapshot and one longer conflicting snapshot. Then two conflicting snapshots with different sizes. |
| §3.3, all conflicting replacement lists count | Give the two entries disjoint `replaces` lists. Existing lists are nested, so choosing just the longer list passes. |
| §4, merge requires matching projection | Merge a current snapshot with only a false entry. Expect deletion. Repeat with both true and false entries. |
| §4, maximum `ended` | Make the last snapshot in ID order the newest. Both existing commit cases allow taking the first manifest. |

Unknown-format publication restrictions, incomplete-result warnings, missing-content display, purge permanence and expected-old-ref updates also need later command or host tests. These vectors cannot establish them.

## 4. Other packet differences

- [M1-6:106](docs/plan/tasks/M1-6-ledger.md#L106) says “empty `after`”. §3.1 forbids an empty array. The vectors correctly omit the key. Say “omit `after`”.
- `link: seventeen open voids take two records` requires globally sorted batching. §3.2 requires coverage and at most 16 per record. M1-6 adds the deterministic ordering. I would retain it and document it in FORMATS.
- ARCHITECTURE §4.4 omits the conflict-ranking exception. M1-6 correctly follows the more precise FORMATS §3.3.

**Verification.** I independently computed record and manifest hashes, paths, transcript sizes and hashes, ledger states, unions, planned bytes, session judgments, merge results, Git tree IDs and commit bytes in Python. I assessed specification wording, coverage and packet requirements by reading. I did not run product code or modify files.

I would accept the synthetic commit IDs if the fixtures explicitly identified them as arbitrary serializer inputs. The two property counterexamples still need resolution.