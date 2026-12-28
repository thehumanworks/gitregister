# Work in cloud threads (from 2026-12-28)

The owner, 2026-12-28: "Read this project's brain handoff then coordinate all the work that's left to do, committing and pushing to remote main GitHub only". The architect is the project thread "Finish remaining handoff work". Each larger piece has a thread of its own, in a container of its own, led by one **lead**. This file is what a lead reads after `AGENTS.md`. `docs/plan/HANDOFF.md` is still right about the state of the work (sections 4 to 6) and the way of working (section 7); where it speaks of the Mac, the Beelink, `.work/_architect` or GitLab, this file counts.

## What is different here

- The container is Linux, 4 cores, 15 GB of memory, about 60 GB of disk, and yours alone. A run here **is** the Linux run that the handoff asks for: `scripts/remote -- X` runs `X` here. macOS cannot be tried; say so.
- The first `nix develop -c true` takes one to a few minutes (Kani and Git 2.34.8 are built). Start it in the background at once.
- The container runs as root, and root passes over file modes, so nine tests that take rights away from a file fail without a fault in the code (found by piece C). `scripts/gate` and the other scripts drop those two rights by themselves since 2026-12-28 (`scripts/lib/devshell.sh`); merge `main` to have it. Put the same in front of a `cargo test` that you start yourself, but never in front of `nix` (it cannot build without those rights, and its builders are not root anyway): `setpriv --bounding-set=-dac_override,-dac_read_search --inh-caps=-dac_override,-dac_read_search`.
- The whole CLI test target takes about eight minutes here: filter while working. Independent parts of a slow check may run side by side as long as no test that goes by the clock runs beside them.
- One heavy cargo or TLC run at a time. `cargo clean` before the disk is full.
- `docs/plan/kit/` has the scripts that the handoff names under `.work/`; paths in them are the Mac's.
- `scripts/codex` has no login here. No forge is contacted, and nothing goes to GitLab, Linear or Modal.

## What a lead does

1. `git fetch origin main '+refs/heads/wip/*:refs/remotes/origin/wip/*'`. Work on the branch that your session names (`claude/…`), started from `origin/main`, with the `wip/pause-1228-…` branch of your piece merged in, if it has one. Read the packet, its newest review and its report ("State at the pause").
2. You are the architect's deputy for this one piece: you delegate as the `orchestrate` skill says (`implementer`, `modeler`, `acceptance-tester`), read every diff, and run what they claim. Agents may work directly in your checkout, one writer at a time. Small and mechanical corrections may be yours.
3. Decide what is small and easy to take back, and write it down. Ask the architect's thread only when the answer changes a format, a public command, the specification or another piece; go on with what does not depend on it.
4. Do not edit `docs/spec/**`, `docs/plan/STATUS.md`, `ROADMAP.md`, `HANDOFF.md`, `required.txt`, `verification/models.txt`, `mutants-accepted.txt` or `README.md`: write the exact text you want there into your report, under "For the architect". (The modeler's lead tries its `models.txt` lines locally and hands them over.)
5. Commit and push often to your own branch; no attribution lines in the messages. **Open no pull request and do not push `main`**: the owner wants commits straight on `main`, and the architect lands them one at a time.
6. Ready means: `scripts/gate fast` passes; `cargo build --workspace && cargo test -p e2e --no-fail-fast` passes with `GITREGISTER_TEST_OLD_GIT` as the dev shell sets it; `nix build` passes; it was checked as "Checking a change" below says, with nothing of weight open; a trial by hand with the built binary in a `mktemp -d` repository was made; the newest `origin/main` is merged in and the gate passed after that; the report `docs/plan/reports/<packet>.md` is committed, and says what each pass found and changed.
7. Then send the architect's thread one message: the branch and commit, what passed (with numbers), what is known and open, and that the report has the text for the specification. If the same packet fails twice, say so early.

Keep the owner's attention for results: post in your own thread when the piece is ready or blocked, not in between.

## Checking a change (the owner, 2026-12-28; DECISIONS D98)

- **Simple change**: proof that it is right, and that it is in scope. No further agent.
- **Complex change**: no review agent. When agent 1 says it is done, commit that as a checkpoint and start a **fresh** `implementer` from it: packet and code, not agent 1's claims; it improves, finds faults and corrects them. At most three passes on one change. The open work from the pause has had its first pass (and audits): it gets one or two fresh passes from here, and where the table below says "audit", such a pass is meant.
- **Architecture**: a decision about a protocol has its TLA+ model before the code.

## The pieces

| Piece | Branch to merge | Begin with |
|---|---|---|
| **A `forge comment`** (M5-10a, part D) | `wip/pause-1228-m5-10a-forge-comment` | Gate and end-to-end tests with no edit before them; a fresh audit of points 33 to 39 (`createdId` for a plain `created` is confirmed by the architect if FORMATS §8 can be read so); ready. The trial on the GitLab scratch project stays owed and needs the owner's Mac |
| **B `stats` and `export`** (M5-8, round 3) | `wip/pause-1228-m5-8-stats-export` | The end-to-end tests; a fresh audit of round 3; ready. Decided: `-c attr.tree=` stays; a session with its own `allow` below a private one, and the limit of 100, stay as built; `info/attributes` inside the store is a known gap, only somebody who writes in `.git/register` can make it. `scripts/remote` conflicts: take `main`'s |
| **C the drain** (M3-21, and M7-5 item 128) | `wip/pause-1228-m3-21-drain-order` | Finish the audit (`docs/plan/reviews/M3-21-audit-partial.md`, kit `audit-m321/`); beside it a `modeler` on the model `drain` for item 128 (HANDOFF section 4, "Model briefs"); then the fixes by the positions at the end of the review; ready. Then M3-22 |
| **D the store model** (round 7c) | none; the draft is in the appendix of `docs/plan/reports/MODEL-store.md`, the scripts in kit `model-store-r7c/` | **First the ref in the way** (M4-4a point 14c), reported to the architect and to E's thread as soon as that part is gated. The architect leans to the fourth candidate (gitregister deletes no ref whose name it does not give) but the model decides. Then the packing, and the text of packet M3-23 |
| **E `purge`** (M4-4a, points 10 and 14) | `wip/pause-1228-m4-4a-purge` | The red expectation, clippy, the filtered tests, the sweep (10i), breaks, trials, the audit. Doubt 1 is decided: limited to refs under `refs/register/`, and a `gc` that fails is said and ends with 2. 14c when D's rule is there. It lands with 14c, not before |
| **F `transcript --fetch`** (M4-5a, round 4), then **M4-7** | `wip/pause-1228-m4-5a-transcript-fetch` | The breaks 4 to 17 (kit `m45a/mutate.py`), clippy, the filters, trial, gate, audit. The files outside the list are allowed. Decided for ARCHITECTURE §5.6: a session that the look did not ask for counts as one whose ref may still be there, so its tombstone writes the file; a test for it. Then M4-7 on top of E's branch; both land after E |
| **G `scan`** (M3-7b) | none | The packet; compare with C's branch before touching `crates/cli/src/drain/**` |
| **H signing** (M4-3) | none | The packet; kit `trials/sign.sh`. E changes `crates/cli/src/sync/publish.rs`: read it there first, so that the join is small |
| **I the hardening list** (M7-5), given to A's thread after its landing | none | Go through items 1 to 131 of `docs/plan/tasks/M7-5-hardening.md` against today's `main`: done already (say where), to do now, waits for a landing (which), or not worth it (why). Hand the table over first. Then do the ones "to do now", the faults a user can meet before the rest, in small groups with a commit each, and keep out of the files that C, E, F, G and H change (look at their branches). Anything with a protocol waits for its model |

Not given out yet, because they wait for a landing: M4-8, M2-9, M2-10, M3-23, M4-4b, M4-5b, M4-6b, M5-5, M5-10b, M7-1 to M7-6, the closings of M1 to M6.
