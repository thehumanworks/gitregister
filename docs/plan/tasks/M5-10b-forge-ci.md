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
2. A pipeline may run twice for one request at once (two pushes): the files use the forge's own way to let only the newest run write the comment (a concurrency group on GitHub, `resource_group` or `interruptible` on GitLab; look them up, do not write them from memory), as the model `comment` asks.

## Model
`verification/models/comment`: the pipeline is the second program of that model. Nothing new is modelled here; point 2 of the design is what the model's result asks of a pipeline.

## Files
May create or change: `docs/ci/github-actions.yml`, `docs/ci/gitlab-ci.yml`, tests of `crates/cli` for the pipeline test, `docs/plan/reports/M5-10b-forge-ci.md`.

## Acceptance
1. The pipeline test of point 1. `scripts/gate fast` passes.
2. The report lists, for each file, every network use and every secret with the page of the forge's documentation that was read.

## Out of scope
Running the pipelines on a real forge (the owner's decision, M7).
