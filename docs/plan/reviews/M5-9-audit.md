# Audit of M5-9 forge sync, round 1 (scratch commit `a668bb0` on `23313e5`), 2026-12-26

Read-only audit by a spec-auditor agent. Verdict: **FIX**. No token leak found and no way out of the `curl` configuration; one write, decided again under the lock. One major fault in the GitHub rebase rule.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-FORGE-005 | Yes, as §5.11 said then (finding 5) | Yes | Guessing an unknown host made two tests fail |
| REQ-LINEAGE-004 | Partly: findings 1 to 4 | Mostly: findings 1, 2, 3 and 6 have no test | Three hand breaks caught |
| REQ-PRIV-001 | Yes | Yes | Only `host/src/forge.rs` starts the three programs |
| REQ-NFR-006 | Yes | Yes | "Secrets" below |
| REQ-NFR-008 | Yes | Partly: the 100-page bound has no test | "Untrusted answers" below |
| REQ-STORE-007, REQ-STORE-004, REQ-INST-005 (claimed) | Yes for this command | Yes | Hand breaks caught; exact text asserted |

## Findings

**1. MAJOR. The GitHub rebase rule guesses when the parent is not known.** `crates/cli/src/forge/ask.rs:150-156`. "The forge does not have the parent" (404 or 422) and "no request is associated with the parent" both count as proof of a squash. A request of three commits merged by rebase: with a parent answer that lists the request, the last copy gets the last session only (correct); with 404, 422 or `[]` it gets all three sessions, and two of them worked on other commits. A second case: a two-commit request whose first commit was already on the target, so the rebase leaves one copy (whether GitHub does this is not verified). An empty list is also the normal answer for a real squash, so `[]` alone cannot separate the two. No test covers this.

**2. MINOR. A request's own commit can be given the sessions of its sibling commits.** `core/src/forge/question.rs:200`, `core/src/resolve.rs:216`. A request holds c1 and h, a merge of the target into the branch; the branch is fast-forwarded and the forge names h as the merge commit: h gets `derived` from c1. A commit that is in the request's own list was made by no merge. The unit test `a_request_that_has_the_commit_itself` expects the present behaviour.

**3. MINOR. Of two merged requests with the same merge commit, one is dropped without a word.** `core/src/forge/question.rs:172-178`.

**4. MINOR. "Has no link that counts" is judged only before the lock.** `cli/src/forge/sync.rs:66-70`. A link made while the forge is asked does not keep the `derived` links from being written (they are true; only the choice of commits is old).

**5. MINOR, decision. Hosts that receive a token through `curl`.** By the old wording of §5.11: `github.evil.example`, also from an `http://` remote; `github.com:8443`; the bare name `github`; an ssh alias such as `github.com-work`. With `register.forge` set, every remote's host gets that forge's token, also the other forge's public host, and a value in the global configuration does this in every repository.

**6. MINOR. Behaviour without a test.** Hand breaks that no forge test caught: `MAX_PAGES` 100 to 101; the refusal of a commit with more than 10,000 associated requests; the sentence for a shallow range; the sentence about newer records. The e2e check that `--dry-run` writes nothing compares `store.git` and the repository, not `state/` or `log` (compared by hand: nothing changed).

**7. MINOR, specification. `--json` hides what the text says**: a shallow range, records that may be incomplete, commits the forge does not have.

## What held

- **Secrets.** `curl` with each of the four variables, `gh` and `glab` with a token set; stand-ins that print the token on standard error, in bodies and headers; a kill, endless output, a failing exit, statuses 200, 301, 302, 307, 401, 403, 404, 422, 429, 500, 503. The token was in no output, argument or file; it was in `curl`'s standard input once a question. `--disable` first, `proto` `=https`, no redirect followed.
- **The configuration of `curl`.** Quotes, newlines, `..`, `%`, `#`, `?` in the project path are refused before any question; a quote or newline in the host too; `user:password@` never reaches the address or a message. The question given to `gh` or `glab` always begins with `repos/` or `projects/`.
- **Untrusted answers.** HTML, cut JSON, an empty body, endless output, a killed program: status 2, register unchanged. A hanging program ends after 30.1 seconds. No title from an answer was printed.
- **The transaction.** All questions before the lock; one call of `link::transaction`, which plans again on each try.

## Not verified
`scripts/gate fast`, the whole suite, the TLA+ models; API paths and what GitHub really answers in findings 1 and 2; the real `curl`, `gh`, `glab`; `--dry-run` with events waiting in the queue.

The auditor's hand-break script emptied eight product files of its clone once; it wrote them back from `HEAD` and the checksums match.
