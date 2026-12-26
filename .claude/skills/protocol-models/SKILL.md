---
name: protocol-models
description: How gitregister's protocols are modelled in TLA+ before they are implemented - where a model lives, how it is written, checked with TLC and shown to bite, how its invariants become property tests, and what a counterexample means. Use when writing or reviewing a model in verification/models, when a packet has a "Model" section, and when writing the property tests that a model names.
---

# Protocol models

A protocol here is anything where several steps, several programs or several copies must agree: the queue and the drain, hooks that run beside each other, locks and what a crash leaves, the ledger's merge between clones and a remote, what is sent and what is held back, deletion everywhere, fetching on demand, a comment on a forge that is written twice. Faults in these are faults of design, and tests find them late: the drain that never ended and the `here` list of purge each cost whole rounds of work.

So the design is checked first (DECISIONS D66, REQ-VER-007). Before a packet with a protocol goes to an implementer, its model exists, says what the packet will build, and TLC has checked it. The model is a second statement of ARCHITECTURE, in a form a tool can search. It is not the code, and nothing proves that the code follows it: property tests tie the two together.

## Where

```
verification/models/<protocol>/<Name>.tla        the model
verification/models/<protocol>/<Name>.cfg        small configuration: finishes in under a minute, runs in the fast gate
verification/models/<protocol>/<Name>.full.cfg   optional, larger: runs in the full gate
verification/models/README.md                    index: model, what of ARCHITECTURE it covers, each invariant and the property test that carries it
verification/models.txt                          what the gate runs (the architect's file; report the line you need)
```

Run one: `scripts/qa/tla.sh one verification/models/<protocol>/<Name>.tla <Name>.cfg`. Parse only: `nix develop -c tlasany <file>` in the model's directory. Everything: `scripts/qa/tla.sh fast` or `full`.

## How a model is written

1. **Plain TLA+, no PlusCal.** The file that is read is the file that is checked.
2. **The header says what it is.** Which sections of ARCHITECTURE and which decisions it models; what it leaves out and why that is safe to leave out (content of transcripts, hashes, byte formats belong to the kernel proofs and the tests); each constant and why its small value still shows the faults that matter.
3. **One action for one step of the product**, named as the specification names the step, with a comment that cites the sentence it models. If you cannot find the sentence, that is a finding: the specification does not say what happens.
4. **What can go wrong is an action too.** A crash between any two writes that the product does not make atomically. A second program that runs in between (another hook, another drain, the user's own `git`). A remote that changes between a fetch and a push. A file that an agent keeps writing. Do not model a failure the specification rules out; say in the header that it is ruled out and where.
5. **Safety as invariants, each with a name that says the promise**: `NoPrivateTextLeavesTheClone`, `EveryEventIsDecidedOnce`. Start with `TypeOK`.
6. **Liveness as temporal properties, with the weakest fairness the product really has**, and say what in the product gives that fairness (a hook that starts a drain, a command the user runs). "A drain ends" and "every event is decided by some drain" are properties of this kind. A property that needs a fairness the product does not have is a finding.
7. **The deadlock check stays on.** A model ends in an action of its own that changes nothing (`Finished`), so that a state with no next step is always a fault.
8. **Small constants, stated.** Two clones and a remote, two sessions, three events are usually where the faults are. A state constraint needs a comment that says what it cuts off.

## Show that it bites

A model that cannot fail shows nothing. For every invariant and property: change the model the way the product could be wrong (take a guard away, swap two writes, drop a fairness), run TLC, see the counterexample, change it back. Keep a table in the header: the change, the property that failed, the length of the trace. Never leave a changed model behind.

## What a counterexample means

A trace that breaks a property in a faithful model is a fault in the design. Do not weaken the property, add an assumption or shrink a constant to get a pass. Write the trace in the report as steps of the product ("clone A purges; before its note is written, A's `sync` ..."), say which rule of ARCHITECTURE allows it, and propose the smallest change of rule that closes it, with what that costs. Only the architect changes the specification; then the model follows.

If the trace is an artefact of the model (an action the product cannot take), fix the model and say in the header why the product cannot.

## From model to code

- The packet's `## Model` section names the model and the invariants and properties the code must keep.
- The implementer writes property tests for them: generated sequences of the same steps the model has, the same faults in between, and the invariant as the assertion. The test's comment names it: `// model: Drain.EveryEventIsDecided`. `scripts/qa/req-trace.sh` does not read these; the index in `verification/models/README.md` does the bookkeeping, and the auditor checks it.
- A model's actions are the vocabulary for the test's generator. If the code has a step the model lacks, or the model a step the code lacks, one of them is wrong: report it.
- When the specification changes, the model changes first, in the same commit as the specification or before it.

## What a model does not show

It is bounded: two clones say nothing certain about five. It checks the design, not the code. It knows nothing of bytes, of Git's own behaviour beyond what the header assumes, or of time other than order. Say so in the header and in the report.

## Report

The format of the `gitregister-dev` skill, first line `PACKET: <id>` (or `MODEL: <name>` for a review without a packet). Under "Evidence": for each configuration the number of distinct states, the depth and the run time; the table of changes that bite. Under "Needs a decision": every counterexample that is a fault of the design, and every place where the specification does not say what happens. Under "Not done / known gaps": what the model leaves out.
