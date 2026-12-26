# M5-9-forge-sync: which forge, how it is reached, and `forge sync`
Milestone: M5    Agent: implementer    Depends on: M5-4-resolve

## Goal
gitregister can ask GitHub or GitLab a question through `gh`, `glab` or `curl`, and `git register forge sync <range>` records `derived` links for the merge and squash commits of merged requests.

## Requirements
- REQ-FORGE-005: the forge is detected from the remote URL and can be set with `register.forge`; self-managed GitLab and GitHub Enterprise work.
- REQ-LINEAGE-004: `forge sync` links the squash or merge commit of a merged request to the sessions of its commits, marked `derived`; what is no longer available is reported, not guessed.
- REQ-PRIV-001: the only network use is what the user runs; every outbound operation is listed.
- REQ-NFR-006: a secret is never printed, logged or put on a command line.

## Design
ARCHITECTURE §5.11 (all of it), §7.2, §7.4, FORMATS §3.1 (`forge:` evidence), FORMATS §8 `forge sync`, DECISIONS D53 points 8 to 11.

Fixed:
1. Detection and the API's address are a pure function in core from the remote's URL (every form Git takes: https, ssh, `git@host:path`, with a port, with `.git`, with a trailing slash) and `register.forge`; a table test with at least 20 rows, including hosts that must not be guessed.
2. One place in `crates/host` starts the forge's program. It is given a method, a path of the API and a body, and gives back the status and the answer's bytes, cut at 16 MiB. It chooses `gh api` / `glab api` when that program is on the path, else `curl`; with `curl` the token and every header go through standard input (`--config -`), the command line holds no secret, and the URL is built from the detected host only. Redirects to another host are not followed. A timeout of 30 seconds a request. The environment given to the program is the user's (it needs their login), minus the variables that gitregister sets for its own Git.
3. Which questions are asked (the exact API paths for both forges, pagination, and the fields read) is yours to work out from the forges' documentation: look them up, do not write them from memory, and put the list with the links you read into the report. Only fields that the design needs are read; every ID and number is checked for its shape.
4. `forge sync` is one transaction as `resolve --write`; the records come from the same core function with the new evidence.
5. No test and no trial talks to a real forge or uses a real token. Tests put stand-in programs called `gh`, `glab` and `curl` first on the path; they answer from files and write what they were given (arguments, standard input) to a log that the test reads. Every stand-in has an end of its own.

## Model
`verification/models/store` (in work, 2026-12-26) for the one new write: `forge sync` writes its `derived` links in the same single transaction as `resolve --write`, with no step of its own, so the invariants of that model about a ledger write (no ledger commit is lost; what was reported as written is there after a crash of another program) are the ones this packet keeps, and it adds no property test beyond those `resolve --write` has. Asking the forge is reading only: it happens before the transaction and nothing is written when a question fails (acceptance 3). If you find that `forge sync` needs a second write, a lock held while a question is asked, or a retry that writes twice, stop and report: that is a protocol and needs its model first.

## Files
May create or change: `crates/core/src/forge.rs`, `crates/core/src/forge/**`, `crates/core/src/resolve.rs` (the new evidence only), `crates/core/src/lib.rs`, `crates/host/src/forge.rs`, `crates/host/src/host.rs`, `crates/host/src/real.rs`, `crates/host/src/fake.rs`, `crates/host/src/lib.rs`, `crates/cli/src/forge.rs`, `crates/cli/src/forge/**`, `crates/cli/src/config.rs`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/forge.rs`, `tests/e2e/src/**` (the stand-ins), `scripts/qa/forbidden.sh` is NOT yours: if the source rules refuse the new program names, report it.

## Acceptance
1. e2e for each forge, through each way of reaching it (its own program; `curl` with each token variable): a squash-merged request, a merge commit, a request merged by rebase (the note, and only the last commit), a request whose commit list is cut, a request's commit without links, a withdrawn pair; `--dry-run` writes nothing and asks the same questions.
2. e2e: the stand-in's log shows that no argument of any call holds the token, and that the token is in `curl`'s standard input once; the program's own output, its log file under `register/log` and its `--json` hold no token (the test searches for the token's value).
3. e2e: an unknown host is status 2 naming `register.forge`; `register.forge=none` is status 2 with its own sentence; no program and no token is status 2 saying what to provide; an answer that is not JSON, one of 17 MiB and a redirect are each status 2 with nothing written.
4. e2e: hostile answers: a commit ID that is not hex, a number that is negative, a title with escape sequences (never printed anyway: the test shows it is not read into the output).
5. `verify` passes after a write. `scripts/gate fast` and the e2e package pass.

## Out of scope
`forge comment` (M5-10a) and the pipeline files (M5-10b). Live tests against real forges (the owner's decision, M7).
