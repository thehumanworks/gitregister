# M5-10-forge-comment-ci: `forge comment` and the pipeline definitions
Milestone: M5    Agent: implementer    Depends on: M5-9-forge-sync, M5-5-check

## Goal
`git register forge comment` creates or replaces one comment on a pull or merge request that lists the linked sessions of its commits, without any text of a transcript. Two pipeline files are ready to copy.

## Requirements
- REQ-FORGE-001, REQ-FORGE-002: one comment, created or updated, per commit the linked sessions and how to open them; link metadata only, never transcript text.
- REQ-FORGE-004: ready-to-copy definitions for GitHub Actions and GitLab CI that run `verify`, `check` and `forge comment`.

## Design
ARCHITECTURE §5.11 `forge comment` and "Pipelines", §7.6 (Markdown rules), FORMATS §8 `forge comment`, DECISIONS D53 point 12.

Fixed:
1. The comment's text is made by a pure function in `crates/render` from plain values; its first line is an HTML comment that names gitregister and a format number, and only a comment that begins with exactly that line and was written by the same account as the current one is ever replaced (work out from the forges' documentation how a comment's author is compared with the current login, and say what you read). A body that is equal to the existing one is not sent (`unchanged`).
2. The request's commits are the forge's list; sessions are this clone's ledger's. A commit the ledger has nothing for is listed with "no session recorded". A list that the forge cut is said in the comment.
3. Never in the body: a title, a prompt, a path, a remote's URL, an author's address. A unit test builds a comment from sessions whose every text field holds a marker string and searches the body for it.
4. The size: a body over 60,000 bytes is cut at a commit boundary with a last line that says how many commits are not listed.
5. The pipeline files are in `docs/ci/`. They install nothing from the network beyond what their comments say, pin nothing to a moving name, pass tokens through the forge's own secret mechanisms, and state in comments what each step sends where. A test in `crates/cli` reads both files, takes every line that starts a `gitregister` or `git register` command and runs its arguments through the parser.

## Files
May create or change: `crates/render/src/comment.rs`, `crates/render/src/lib.rs`, `crates/cli/src/forge/**`, `crates/core/src/forge/**` (the new questions), `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, tests of these crates, `tests/e2e/tests/forge_comment.rs`, `tests/e2e/src/**`, `docs/ci/github-actions.yml`, `docs/ci/gitlab-ci.yml`, `docs/plan/reports/M5-10-forge-comment-ci.md`.

## Acceptance
1. e2e for each forge with the stand-ins of M5-9: first run creates, second run with the same links is `unchanged` and sends no write, a run after a new link replaces; a comment of the same first line by another account is left alone and a new one is created.
2. e2e: the number from the argument, from each pipeline variable, and status 2 without any; `--dry-run` sends nothing (the stand-in's log has no write) and prints the body.
3. e2e: the body compared whole with a fixture for a request of three commits (linked, named-only, none); a private session shows its digits only.
4. The marker test of point 3 and the size rule of point 4.
5. The pipeline test of point 5. `scripts/gate fast` and the e2e package pass.

## Out of scope
Review threads, status checks, labels. Running the pipelines on a real forge (the owner's decision, M7).
