---
name: codex-review
description: Get an independent review or a second attempt from gpt-6.3-astra through the codex CLI. Use to review a packet or milestone diff before it is accepted, to get a second opinion on a design or a stuck proof, or to hand a task to codex after Opus has failed it twice.
---

# Codex: review and escalation

`scripts/codex` wraps the `codex` CLI with the model, sandbox and prompts fixed, so runs are comparable. It sends project source to OpenAI, which the project owner asked for.

| Need | Command | Output |
|---|---|---|
| Review changes since a commit, tag or snapshot | `scripts/codex review M1-kernel --since M1-start` | `docs/plan/reviews/M1-kernel.md` |
| Review with a focus | `scripts/codex review M2-sync --since M2-start --focus "concurrent pushes and the retry loop"` | same |
| Second opinion | `scripts/codex ask merge-tiebreak "Is byte-order tie-breaking on link records sound when …?"` | `docs/plan/reviews/merge-tiebreak.md` |
| Escalate a task | `scripts/codex solve M1-4b --packet docs/plan/tasks/M1-4.md --effort high` | `docs/plan/reports/M1-4b.codex.md` |

`--since` takes any Git revision (the architect tags `<M>-start`), or a `scripts/snap` snapshot name for uncommitted baselines.

## Reading a review

The file starts with `VERDICT: PASS | PASS WITH NITS | BLOCK`. For each finding:

1. Reproduce it. A finding with a failing input is a bug until shown otherwise; write the failing test first.
2. Decide: fix now (blocking, major), packet for later (minor), or reject with a reason written next to the finding.
3. A `BLOCK` verdict keeps the milestone open. Re-run the review after the fixes with a new name (`M1-kernel-r2`).

Codex can be wrong. Do not apply a suggested fix that conflicts with the specification; raise it instead.

## When to escalate with `solve`

- The same packet failed twice with different approaches from Opus.
- A proof harness cannot be made to pass or to finish, and the verifier has tried two formulations.
- A bug reproduces and two fixes did not hold.

`solve` gives codex write access to the project. Afterwards the script checks that no protected path changed and fails loudly if one did. Then run `scripts/gate fast` yourself and review the diff (`scripts/snap diff pre-codex-<name>`) as you would any other.
