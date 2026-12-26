---
name: gitregister-dev
description: How to work a gitregister task packet from start to report - reading the packet, tests first, the quality gate, the source rules, and the exact report format. Use whenever you are given a packet from docs/plan/tasks/ or asked to implement, fix or test anything in this repository.
---

# Working a task packet

A packet (`docs/plan/tasks/<id>.md`) is the whole assignment: goal, requirement IDs, files you may touch, acceptance checks. The specification (`docs/spec/PRODUCT.md`) says what the product does; the architecture (`docs/spec/ARCHITECTURE.md`) says how. If the packet and the specification disagree, the specification wins and you report the disagreement.

## Steps

1. **Read** the packet, then the requirement text for each ID it names, then the architecture sections it cites. Read the code you will change before changing it.
1a. **Read the model.** If the packet has a `## Model` section that names a TLA+ model, read the model (`verification/models`, the `protocol-models` skill) before the code: its actions are the steps you build and its invariants are promises your code keeps. Write a property test for each invariant the packet names, with `// model: <Model>.<Invariant>` above it: generated sequences of the model's steps and faults, the invariant as the assertion. If the code needs a step the model does not have, or cannot keep an invariant, stop and report; do not change the model.
2. **Tests first.** For each acceptance check write a test that fails for the right reason. Put the requirement ID in the test name or a comment on the line above it: `// REQ-LINK-004`. A test must fail if the behaviour is wrong; a test that only checks "does not crash" does not cover a requirement.
3. **Implement** the smallest change that makes the tests pass. Stay inside the packet's file list. If you need to touch something else, that is a finding for the report, not a decision for you.
4. **Run `scripts/gate fast`** after each meaningful step, and read every FAIL. It runs inside the Nix dev shell by itself; run other tools the same way (`nix develop -c cargo test -p register-kernel`), never a tool from the host.
5. **Break it on purpose.** Before reporting, change one line of your implementation so that it is wrong, confirm a test fails, and change it back. Say which line and which test in the report. If nothing failed, your tests are too weak: fix them.
6. **Report** in the format below. It is your last message.

## Rules

| Rule | Why |
|---|---|
| No third-party crates. `std` only. | The supply chain stays empty for a tool that reads private transcripts (DECISIONS D5). |
| No `unsafe`. | REQ-NFR-002. |
| `kernel`, `core`, `adapters`, `render` are pure: no process, network, filesystem, environment, clock, thread, or printing. Values come in as parameters. | These crates are the verified perimeter (REQ-VER-001, REQ-VER-002). |
| No `unwrap`, `expect`, `panic!`, unchecked indexing or unchecked arithmetic in non-test code of those crates. Return `Result` with a typed error. The `verifiable-rust` skill shows what to write instead. | A panic there is a crash in a Git hook. |
| Transcript bytes reach a Git object only as `&Redacted`. | REQ-REDACT-001. |
| Arguments to `git` are an argument vector; record values are validated and never become options. | Command injection. |
| Never edit protected paths: `docs/spec`, `docs/plan` (except `docs/plan/reports`), `.claude`, `scripts`, `verification/perimeter.toml`, `verification/mutants-accepted.txt`, `verification/models.txt`, `flake.nix`, `AGENTS.md`, `CLAUDE.md`. A hook refuses; do not route around it. | They are the scope and quality contract. |
| Never weaken a test, a proof harness, a model or a lint to get a pass. No `#[ignore]`, no new `allow`, no lowered bound, no added assumption. | A pass must mean something. |
| No `git commit`, `push`, `reset`, `stash` in this repository. Use `mktemp -d` repositories for experiments. | The architect owns history. |
| Scratch files (scripts, logs, lists) go into a directory of your own, named after your packet, never into a shared directory under a plain name such as `mut.log` or `t.py`. Create it; do not write over a file you did not make. | Several agents work at once and share one scratch directory: on 2026-12-24 one agent's log replaced the start of another's mutation results. |
| Never run `/usr/bin/git`, or a link or copy of it, inside the dev shell, and never put a directory that holds one on `PATH` there. The second Git for tests is `$GITREGISTER_OLD_GIT`. | On macOS `/usr/bin/git` is Apple's stand-in, which asks `xcrun`; the dev shell's `xcrun` runs the `git` it finds on `PATH`; with the stand-in first on `PATH` the two start each other without end. On 2026-12-24 one such trial left 9,800 processes, the machine could start no more, and tests of every other agent failed with `fork failed`. |
| Never set `TMPDIR` (or any directory that tests work in) to a place inside this repository, `.work/` included: leave the tests' temporary directories where the system puts them. Your scratch files still go under `.work/_scratch/<name>/`. If `scripts/qa/own-repo.sh` prints something, do not delete it: report it. | Git looks for a repository in the directories above. A test's "place without a repository" under `.work/` is this project's repository: on 2026-12-23 a test run made a register and four hooks in the project's own `.git` (packet M3-16 closes the walk upwards). |
| Never read the files under the session's `tasks/` directory (`*.output`), and never name them with a glob. Write what your own commands print to files under your scratch directory. | They are transcripts of agents, sensitive like any other (2026-12-25: a `cat tasks/*.output` printed part of another agent's). |
| Verification stays separate: no verifier attribute, feature or dependency in a product crate. | DECISIONS D8. |
| No behaviour the packet's requirements do not ask for. No "while I was here" refactors. | Scope alignment. Note ideas in the report. |
| Errors tell the user what to do next. Hooks fail open (REQ-CAPTURE-008). | The tool runs inside other people's commits. |

## Code style

- Small modules, one job each, under about 400 lines. Public items have a one-line doc comment that says what, not how.
- Types make wrong states unrepresentable: newtypes for `CommitId`, `SessionKey`, `SessionId`; constructors validate; fields private.
- Table-driven tests for decision logic. Property tests (hand-written generator in the crate's test support) for round-trips and laws.
- Comments explain why. No commented-out code.

## When you are stuck

Try a second approach. If the obstacle is a decision (the specification is ambiguous, the packet cannot be met as written, a rule here blocks a reasonable design), stop and report it under "Needs a decision" with your recommendation. A clear blocked report is a good outcome; a pass obtained by bending a rule is not.

## Report format

Your final message, exactly this shape:

```
PACKET: <packet id>
STATUS: done | partial | blocked
REQS: <requirement IDs your tests now cover>

## What changed
<files, one line each, and why>

## Evidence
- gate: <the RESULT line of scripts/gate fast, copied>
- tests added: <names>
- mutation check: <the line you broke, the test that caught it>
- verification (V packets): <each harness, its bound, run time, outcome>

## Not done / known gaps
<anything the packet asked for that is missing, or "none">

## Needs a decision
<questions for the architect with your recommendation, or "none">

## Out-of-scope observations
<bugs or ideas noticed outside the packet, or "none">
```

If the gate is red and you cannot fix it, add a last line `GATE-BLOCKED: <reason>`. Never write `STATUS: done` over a red gate.
