# Working kit

What an agent needs to go on with the open work and that used to exist only in the ignored directory `.work/` on the owner's Mac. Copied on 2026-12-28 at the owner's request. Nothing here is product code, no gate reads it, and nothing here was accepted. `docs/plan/HANDOFF.md` says when each piece is used.

| Here | From | What it is |
|---|---|---|
| `demo/` | `.work/_architect/demo/` | The walk-through (`DEMO.md`) and the scripts that build its invented world. The token in `setup_demo.py` is made up |
| `forge-trial/` | `.work/_architect/forge-trial/` | The scripts of the trial on the private scratch project, and the `glab` wrapper (its paths are the Mac's) |
| `trials/sign.sh` | `.work/_architect/trials/` | The trial of signed commits that packet M4-3 names |
| `patches/m46b-r4.patch` | `.work/_architect/` | The end-to-end tests of M4-6b, written ahead; lands after `purge` |
| `patches/m56-r2-check.patch` | `.work/_architect/` | The tests of `check`; lands with M5-5 |
| `m45a/mutate.py` | `.work/_scratch/m45a/r4/` | The breaks by hand of `transcript --fetch`; 4 to 17 are still to run |
| `audit-m321/` | `.work/_scratch/audit-m321/` (`tools/`, `out/`) | The half-finished audit's breaks and what they gave |
| `audit-m44a-r6/` | `.work/_scratch/audit-m44a-r6/` | The purge auditor's reproductions; `d35.sh` is the ref in the way |
| `m44a/` | `.work/_scratch/purge-p10/` | Scripts of the lead of `purge`: `sweep.py` (point 10i), hand trials (`hand.sh`, `story.sh`, `edges.sh`, `edges2.sh`), and `packout.sh` (an object damaged only inside an indexed pack; the cure by hand that does not work). Each takes `<git> <binary>` |
| `model-store-r7c/` | `.work/_scratch/model-store/round7c/` | The store modeler's unfinished round: a draft, not to be copied into `verification/models`. Its `Store.base.tla` was `verification/models/store/Store.tla` byte for byte on 2026-12-28 and is left out |
| `memory/` | Claude Code's memory of the project on the Mac | A snapshot. `HANDOFF.md` is newer where they differ |

**Paths.** The scripts are unchanged copies. Several name `/Users/tomas/experiments/gitregister/.work/...`, a Nix store path or a scratch directory: read a script and set its paths before running it. Patches apply with `git apply --3way`.

**The unfinished product code** is not here. It is in the branches `wip/pause-1228-*`, on GitLab and on GitHub, each with its agent's report. To make a copy again: `git clone` of `dev` (GitHub: `main`) into `.work/<copy>`, then `git fetch <remote> <branch>` and `git checkout FETCH_HEAD`.

**Left out on purpose:** build output, logs, the trials' throw-away SSH keys, session transcripts, credentials, the build machine's address.
