---
name: gitregister-tla-first
description: "Owner's process rule of 2026-12-26 - TLA+ model reviewed, updated or added before any implementation starts; property-based tests follow; more parallel agents allowed; do not share the work"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 98af8b21-13e7-471e-80ce-1043731aaa8a
  modified: 2026-12-26T18:09:19.209Z
---

On 2026-12-26 the owner (Tomas) said, in his words: "Make sure that at the start of any implementation the TLA+ specs are reviewed and updated or even added. So we start with very clean architecture, well thought out. And then we add property-based testing as we need to in order to confirm the validity of the work that we do."

In the same message: accelerate with "more parallel agents against the problem across different components and different parts of the specs", orchestrated "with quality and with enough care for the architecture and correctness"; and "don't post the work. I want to continue working on it."

**Why:** the interview is at the start of January 2027 and he wants the product demo-able fast, but not at the price of the design. Design faults found late (the drain that never ended, the purge `here` list) cost whole rounds.

**How to apply:**
- Before a packet with a protocol (queue and drain, sync and merge, purge and scrub, locks and crash recovery, fetch on demand, forge comments) goes to an implementer, a TLA+ model under `verification/models` is reviewed against the packet, changed or added, and checked with TLC. The packet names the model. A packet with no protocol (pure rendering, parsing) says so with a reason.
- There were no TLA+ models before this date (the layer was Kani, property tests, mutation tests). My reading (mine): this rule adds to those, it does not replace them.
- Property tests then tie the code to the model's invariants.
- More agents at once is approved; the limit is what the Mac and the one-run-at-a-time Beelink can build, not a count. See [[gitregister-modal-sandbox]].
- "Don't post the work": no sharing, no making the GitLab project or an artifact visible to others, until he says so. Pushing `dev` and `main` to his private remote stays as approved ([[gitregister-remote-push]]).
- Also approved that day: one test of sharing against a private scratch project under his GitLab account made with `glab`, deleted afterwards. My reading (mine): a repeat of the same test after a fix is covered; anything on GitHub is not.
