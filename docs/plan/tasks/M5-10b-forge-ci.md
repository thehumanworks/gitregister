# M5-10b-forge-ci: the pipeline definitions
Milestone: M5    Agent: implementer    Depends on: M5-10a-forge-comment, M5-5-check

## Goal
Two pipeline files are ready to copy: GitHub Actions and GitLab CI run `verify`, `check` and `forge comment` on a pull or merge request.

## Requirements
- REQ-FORGE-004: ready-to-copy definitions for GitHub Actions and GitLab CI that run `verify`, `check` and `forge comment`.

## Design
ARCHITECTURE §5.11 "Pipelines", DECISIONS D53 point 12.

Fixed:
1. The pipeline files are in `docs/ci/`. They install nothing from the network beyond what their comments say, pin nothing to a moving name, pass tokens through the forge's own secret mechanisms, and state in comments what each step sends where. A test in `crates/cli` reads both files, takes every line that starts a `gitregister` or `git register` command and runs its arguments through the parser.
2. Only one job of a request writes the comment at a time, and a running one is not cancelled: on GitHub a `concurrency` group named for the request without `cancel-in-progress` (a waiting run is replaced by a newer one, which is what is wanted); on GitLab a `resource_group` named for the request (`interruptible` is something else and does not keep two jobs apart). `git register fetch` runs inside that job, not in an earlier one (the model's R4, ARCHITECTURE §5.11 "Pipelines", DECISIONS D69). Look both up again and quote them in the report; do not write them from memory.
3. The files say: which permission the comment needs (GitHub `pull-requests: write` or `issues: write`; GitLab a project access token as `GITLAB_TOKEN`, D68, and that rotating it keeps its account, so the comment stays one); that a pull request from a fork gets a read-only token, with the condition that leaves the comment step out there; that a pipeline can start before the links of the same push are shared, and how to run the job again.

## Model
`verification/models/comment`: the pipeline is the second program of that model. Nothing new is modelled here; point 2 of the design is the model's rule R4: with it and the deletion of §5.11 every promise holds for the jobs of a pipeline (`docs/plan/reports/MODEL-comment.md`, rows 27 and 28).

## Files
May create or change: `docs/ci/github-actions.yml`, `docs/ci/gitlab-ci.yml`, tests of `crates/cli` for the pipeline test, `docs/plan/reports/M5-10b-forge-ci.md`.

## Acceptance
1. The pipeline test of point 1. `scripts/gate fast` passes.
2. The report lists, for each file, every network use and every secret with the page of the forge's documentation that was read.

## Out of scope
Running the pipelines on a real forge (the owner's decision, M7).
