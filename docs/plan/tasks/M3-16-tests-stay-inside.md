# M3-16-tests-stay-inside: no test reaches a repository above its own directory
Milestone: M3    Agent: implementer    Depends on: none

## Goal
A test's "place without a repository" is one wherever the tests' temporary directory lies. Today it is one only when no directory above is a repository: with `TMPDIR` inside a repository (an agent's scratch directory under `.work/` is inside this project's repository), Git walks up, and the command under test works on that repository. On 2026-12-23 a test run made a register and four hooks in the project's own `.git` this way, with the hooks pointing at a test binary; on 2026-12-25 another run drained that register (audit of M3-15). Nothing of the user's was lost, and it was found by chance.

## Requirements
- REQ-NFR-002 (source rules) in spirit: a test changes nothing outside its own directory.
- REQ-CAPTURE-008: nothing of ours runs in somebody's commit unasked; here the somebody is this project.

## Design
Fixed: every test harness that starts Git or the binary (`crates/cli/tests`, `crates/host/tests`, `tests/e2e`, and any helper that builds a `Command` for them) gives each child `GIT_CEILING_DIRECTORIES` set to the test's own root directory (the directory that the harness made for that test, or its parent where the test needs the root itself to be a repository), so that Git's search for a repository ends there. The product is not changed: it follows Git, and Git's rule is right. A test that sets the variable itself for its own purpose keeps doing so; say which do.

The implementer's choice: where the one place is in each harness. No test may get the variable by a global `set_var`.

Also fixed: the harnesses' own temporary directories must not depend on a variable an agent may have set wrongly more than they do today; do not move them. This packet closes the walk upwards, not the choice of place.

## Files
May create or change: `crates/cli/tests/**`, `crates/host/tests/**`, `tests/e2e/**`, test-only helpers under `crates/*/src` that are compiled for tests only.
Must not change: product code, `scripts/`, the specification.

## Acceptance
1. A new test in each of the three harnesses makes a repository, puts the harness's root for one inner test world inside it, runs there what today's tests run in a "place without a repository" (`init`, `show HEAD`, `status`, `drain`, a hook call), and then finds the outer repository's `.git` byte for byte as before: no `register`, no hook file, no configuration key. Each of these tests fails on today's code.
2. The whole fast test suite and `cargo test -p e2e` pass with `TMPDIR` set to a directory inside a scratch repository made for this check (outside this project: make it with `mktemp -d` in the system's temporary directory, `git init` there, and a `tmp/` inside it as `TMPDIR`), with both Gits, and afterwards that scratch repository's `.git` has no `register` and no gitregister hook. Say the numbers of tests in the report.
3. `scripts/qa/own-repo.sh` prints nothing after the runs (it looks at every repository above the tree).
4. `scripts/gate fast` passes. No test's expectation changes; if one must, the report says which and why.
5. The report lists every place where a child process is started in the three harnesses and says for each how it gets the variable.

## Out of scope
The dev shell, `scripts/gate`, the hooks for agents. A rule about where agents put `TMPDIR` (the architect wrote it into the `gitregister-dev` skill on 2026-12-25).
