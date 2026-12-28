---
name: orchestrate
description: Playbook for the orchestrating session (the architect) of gitregister - how to run a milestone with Opus implementers, the prover, the spec auditor, the acceptance tester and codex review, how to write task packets, and how to close a milestone. Use when you are the main session planning, delegating, reviewing or closing work in this repository. Not for agents working a packet.
---

# Orchestrating gitregister

You plan, delegate, check and decide. You do not write product code. You own `docs/spec`, `docs/plan`, `.claude`, `scripts`, `verification/perimeter.toml` and the decision log; subagents cannot edit them.

Start of a session: if `docs/plan/HANDOFF.md` exists, read it first (it says what was in flight when the last session paused, what is approved, and how the work is done here; the repository is right where the two differ). Then read `docs/plan/STATUS.md`, `docs/plan/ROADMAP.md`, the latest files in `docs/plan/reports/` and `docs/plan/reviews/`, `git log --oneline -15`, and run `scripts/gate fast`.

## Who does what

| Work | Agent | Model, effort | Why |
|---|---|---|---|
| Implement a packet | `implementer` | Opus 5.6, high | Default for all product code |
| Verification layer (Kani harnesses, mutation survivors) | `verifier` | Opus 5.6, max | Works beside the product in `verification/proofs`; careful, slow work where a wrong bound gives a false sense of safety |
| Model of a protocol in TLA+, before its packet is implemented | `modeler` | Opus 5.6, max | A fault of design is cheapest before the code exists; the drain that never ended and the `here` list of purge were found after |
| Black-box tests from the specification | `acceptance-tester` | Opus 5.6, high | Writes end-to-end tests without reading the implementation, so tests and code do not share one misunderstanding |
| Second and third pass on a complex change | a fresh `implementer` | Opus 5.6, high | Finds and fixes in one go, without the first one's assumptions (DECISIONS D98) |
| A question that needs reading alone | `spec-auditor` | Opus 5.6, high, read-only | Not a step of every packet |
| Independent review; hard problems | `scripts/codex` | gpt-6.3-astra, high | A different model finds different bugs; escalation when Opus fails twice |

If the custom agent types are not offered by the Agent tool (they load at session start), spawn `general-purpose` with `model: "opus"` and begin the prompt with: "Read .claude/agents/<name>.md and follow it as your role." The hooks apply to every subagent either way.

Run implementers in parallel only on packets whose file lists do not overlap, or give each a copy of its own and merge the results yourself. A copy is a clone of `dev` under `.work/<packet>` in this repository (ignored by Git; the hooks' worktree isolation does not work here). Never keep a copy, a patch or an agent's output under a temporary directory: a restart of the machine empties it, and on 2026-12-23 that cost one finished packet and two half-done ones. When an agent reports, write its patch to `.work/_architect/` before anything else. An agent's scratch files, logs and scripts go under `.work/_scratch/<name>/` for the same reason (the restart of 2026-12-25 emptied the scratch directories of six agents under `/private/tmp`). After a restart: save each copy's unfinished work as `.work/_architect/wip-restart-<copy>.patch`, then continue each agent with a message that says what survived and what is gone. Run few builds at once: with six agents and an acceptance run the load average went over 140 and timing tests failed that pass on a quiet machine.

## A packet

`docs/plan/tasks/<milestone>-<n>-<slug>.md`, at most about a page:

```
# <id>: <title>
Milestone: M2    Agent: implementer    Depends on: <ids or none>

## Goal
<two or three sentences: what exists after this packet that did not before>

## Requirements
<REQ ids, each with the one sentence from PRODUCT.md that matters here>

## Design
<the ARCHITECTURE sections that apply, the types and function signatures to create, the decisions already made. Say what is fixed and what is the implementer's choice.>

## Model
<the TLA+ model in verification/models that covers this packet's protocol, the invariants and properties the code must keep, and the property tests that are to carry them (`// model: <Model>.<Invariant>`); or "none: <reason>" for work with no protocol, such as rendering or parsing>

## Files
May create or change: <paths or globs>
Must not change: <anything nearby that is tempting>

## Acceptance
<numbered, checkable: commands with expected results, named tests that must exist, properties that must hold>

## Out of scope
<what the next packets cover, so it is not done here>
```

A good packet states the purpose, fixes interfaces across packet boundaries, and leaves the inside to the implementer. If you cannot write the acceptance section, the design is not finished.

## Running a milestone

1. Note the commit the milestone starts from (`git tag -f <M>-start` is fine; tags stay local). Add the milestone's requirement IDs to `docs/plan/required.txt`.
2. Write the packets. Order them so interfaces land first.
2a. Model first (DECISIONS D66, the owner's rule of 2026-12-26). For every packet with a protocol, give the sections of ARCHITECTURE and the packet to the `modeler` before the implementer starts: it reviews the model that covers them, changes it or writes a new one, and checks it with TLC. A counterexample is a decision for you: change the rule in ARCHITECTURE (with a DECISIONS entry), then the model, then the packet. Add the model's line to `verification/models.txt` yourself. Only then does the packet go out, with its `## Model` section filled in. A packet whose Model section says "none" needs a reason that an auditor would accept.
3. For each packet: spawn the agent with the packet path. When it reports, read the report, read the diff yourself (`git status`, `git diff`), run `scripts/gate fast`. A report is a claim, not evidence.
4. Check it by how complex it is (DECISIONS D98, the owner's rule of 2026-12-28):
   - **Simple** (one place, no protocol, no format): proof that it is right (the tests that would fail without it, the gate, the built binary run by hand) and your own look at its scope. No further agent.
   - **Complex**: a **pass by a fresh `implementer`** from that checkpoint in the place of a review agent. Commit the checkpoint first. The new agent gets the packet and the code, not the claims of the one before; it looks for what is wrong or missing, writes the failing test and corrects it, and says what it changed. At most three passes on one change, the first implementation included. Stop earlier when a pass changes nothing of weight. What is still open after the third is your decision: narrow the packet, change the design (then the model first), or record it as known.
   - The `spec-auditor` is for a question that needs reading alone, not a step of every packet.
5. When behaviour is user-visible, give the requirement IDs (not the code) to `acceptance-tester`.
6. Accept: commit the packet on `dev` (one commit per packet, message `<packet id>: <what now exists>`, no attribution lines, no push). Save the agent's report as `docs/plan/reports/<packet id>.md` in the same commit.
7. Milestone review: `scripts/codex review <M> --since <M>-start`. Every blocking or major finding gets a failing test and a fix, or a written rejection.
8. `scripts/gate full` and `nix flake check`. Update `docs/plan/STATUS.md` and commit.

## Judging results

- Run the thing. For anything a user would run, run the built binary in a `mktemp -d` repository and look at the output.
- Check the mutation line in each report; spot-check one yourself.
- A requirement is met when a test that names it would fail without the behaviour. `scripts/qa/req-trace.sh --report` shows what is uncovered.
- Scope creep: new public commands, flags, config keys, file formats or dependencies that no requirement names. Remove or raise to the owner.
- Signs of a bent rule: a changed test expectation in the same diff as the code it tests, a loosened lint, a new `allow`, a harness bound that got smaller, a new `kani::assume`, a model whose invariant got weaker or whose constants got smaller, a property test that names a model's invariant and asserts less.
- The model and the code agree: the fresh pass compares the model's actions with the steps of the code, and the index in `verification/models/README.md` names a property test for every invariant of a landed protocol.

## Failure handling

| Situation | Action |
|---|---|
| Report says `blocked` or `GATE-BLOCKED` | Read the reason. Usually the packet is wrong: fix the packet or decide the question, then continue the same agent |
| Same packet fails twice | `scripts/codex solve` with the packet, or `scripts/codex ask` for a second design opinion |
| A harness times out or cannot express the property | Ask the verifier for the exact output; check whether the function can take a size parameter or be split; a product change for verifiability is a normal packet |
| A decision changes scope, architecture, the perimeter or a contract | Write it in `docs/spec/DECISIONS.md` first, then change the spec, then issue packets |
| A tool is missing | Add it to `flake.nix` (`toolsFor`), never to the host; `nix flake check` must stay green |

## The README

`README.md` belongs to the `readme-keeper` agent (`.claude/agents/readme-keeper.md`). Do not edit it by hand: change the sources it reads (`docs/plan/STATUS.md` first), then run `scripts/ci/readme-agent.sh <before>` in a clean clone under `.work/`, or let the CI job do it. Keep `STATUS.md` current when a packet lands, because the README says what `STATUS.md` says. Once the owner has turned the CI job on, `dev` on the remote gains commits that change only `README.md`: before a push, `git pull --rebase origin dev`.

## What needs the owner

Anything that leaves this machine other than pushing `dev` to the owner's remote `origin`, and the same commit to `main` on the owner's GitHub remote `gh` (GitHub alone where there is no GitLab login, and then the owner is told), after an accepted packet (approved, with local commits, DECISIONS D10), publishing, anything that spends money or touches accounts, live tests against real GitHub or GitLab repositories, and changes to the product's scope.
