# Working kit

The [offline demonstration](demo/DEMO.md) runs with `scripts/demo` from the repository root. The [drain trial](../reports/M3-22-drains-without-locks.md) runs two real processes with different clocks. The [packing trial](../reports/M3-23-packing.md#ten-captures-of-a-growing-session) measures the store after each answer.

The historical materials came from a previous worktree on 28 December 2026. See the [integration checklist](../COMPLETION.md) for the disposition of that work.

| Here | From | What it is |
|---|---|---|
| `demo/` | `.work/_architect/demo/` | The walk-through (`DEMO.md`) and the scripts that build its invented world. The token in `setup_demo.py` is made up |
| `forge-trial/` | `.work/_architect/forge-trial/` | The scripts of the trial on the private scratch project, and the `glab` wrapper (its paths are the Mac's) |
| `trials/sign.sh` | `.work/_architect/trials/` | The trial of signed commits that packet M4-3 names |
| `trials/drain-sleep.py` and `.rs` | M3-22 | The lockless takeover and same-clock control. Run `python3 -I docs/plan/kit/trials/drain-sleep.py` from the root in the pinned shell. |
| `patches/m46b-r4.patch` | `.work/_architect/` | The end-to-end tests of M4-6b, written ahead. Integrated into the [deletion suite](../../../tests/e2e/tests/deletion.rs) |
| `patches/m56-r2-check.patch` | `.work/_architect/` | The tests of `check`. Integrated into the [policy suite](../../../tests/e2e/tests/check.rs) |
| `m45a/mutate.py` | `.work/_scratch/m45a/r4/` | Historical manual trials of `transcript --fetch`. See [M4-5a](../reports/M4-5a-on-demand.md) for later work |
| `audit-m321/` | `.work/_scratch/audit-m321/` (`tools/`, `out/`) | The half-finished audit's breaks and what they gave |
| `audit-m44a-r6/` | `.work/_scratch/audit-m44a-r6/` | The purge auditor's reproductions; `d35.sh` is the ref in the way |
| `m44a/` | `.work/_scratch/purge-p10/` | Scripts of the lead of `purge`: `sweep.py` (point 10i), hand trials (`hand.sh`, `story.sh`, `edges.sh`, `edges2.sh`), and `packout.sh` (an object damaged only inside an indexed pack; the cure by hand that does not work). Each takes `<git> <binary>` |
| `model-store-r7c/` | `.work/_scratch/model-store/round7c/` | The store modeler's unfinished round: a draft, not to be copied into `verification/models`. Its `Store.base.tla` was `verification/models/store/Store.tla` byte for byte on 2026-12-28 and is left out |
| `memory/` | Claude Code's memory of the project on the Mac | A snapshot. `HANDOFF.md` is newer where they differ |

**Paths.** Historical experiments can refer to an earlier machine, a Nix store path or a private test project. They are outside the offline demonstration. The two archived patches describe older revisions and should not be applied again.

**Branches.** The changes recovered from the parked branches are listed in the [completion record](../COMPLETION.md#integration-provenance).

**Left out on purpose:** build output, logs, the trials' throw-away SSH keys, session transcripts, credentials, the build machine's address.
