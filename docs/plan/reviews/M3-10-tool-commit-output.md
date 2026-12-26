# M3-10-tool-commit-output: audit

Date: 2026-12-26. Change: scratch commit `412c014` over `79a087e` in `.work/m310` (`.work/_architect/m310.patch`). Auditor: the agent that audited M3-15 and M3-18. Verdict: **ACCEPT**, no BLOCK, no MAJOR, 3 MINOR, 3 notes.

## What was checked, and the numbers (the auditor's)

- **The fault.** Built binary, real hooks, Git 2.56.1 and 2.34.8; Claude Code (named marker, marker without a name) and Codex (named marker, no marker); three orders (person first, agent first, person after the call closed). With the change, 24 of 24 runs: the person's commit has no link while the call is open, after `Stop` and after the end, and the agent's commit has `tool-commit` after `Stop`. On the base, 24 of 24 runs give the person's commit `agent tool-commit`. Two agents' calls and a person in one second (12 runs): each agent's commit gets its own session, the person's nothing.
- **The price.** 96 combinations on each tree. A normally installed agent never waits longer than until `Stop`. With a named marker the commit is `agent` at once on both trees; only `tool-commit` comes later. A commit a second or more after the call began never got `tool-commit` early on the base either (from the code).
- **The line reader.** Right with real output of both Gits for a root commit, amend, cherry-pick of two, revert, `--fixup`, detached `HEAD`, a branch `x](y)`, `core.abbrev=40`, `color.ui=always`. Missed, on the safe side (the words count as before): a line after colour codes, after a lone `\r`, inside a longer line, `core.abbrev=4`, translated lines (made up; the Nix Gits print English). Taken for a line that is none: `[worker 1234567] started`, `[INFO 1234567] …`, `[host 20251226] …`, `[1000000, 2000000]`, a real line of another repository.
- **The bit and the limits, `decide`, the changed expectations.** As the report says; 13 cases of `decide` differ between the trees only where the maker's own transcript is behind; the report's list of changed expectations is complete and none is weaker.
- **Breaks.** 21, of which 20 caught.

## Findings and what was decided

1. MINOR: after `init --no-agents`, a commit under a marker without a name, by a session that an earlier commit's marker named, waits up to a day for its `agent` link. Decided: M7-5 item 48 (a wider look in `crates/cli/src/drain/news.rs`); not a part of this packet, whose file list ends in `crates/core`.
2. MINOR: the 7-to-64 digits rule of `new_commit` in `words.rs` has no test. Decided: back to the implementer, one test (an output with `[step 3] …` beside Git's own line names its commits).
3. MINOR: lines of that shape that are not Git's about this repository have the effect of the stated limit, and 5.2 did not say so. Decided: one sentence in 5.2, row `tool-commit` (written).

Notes: `git commit -q` by an agent in the person's own second still gives the person's commit `agent tool-commit` (5.2 says so; the packet's scenario tests hold it). `show` prints two `link` rows for one session after a second decision: M7-5 item 49. The last sentence of "Decided again" was not exact about a turn within one second: corrected.

## Not verified by the audit

`scripts/gate`, the whole end-to-end package and the mutation run (the implementer's claims; the acceptance run covers the first two); real Claude Code, Codex or Antigravity sessions; a Git with translations; SHA-256 repositories with real hooks; `git rebase --continue` after a conflict (the limit that 5.2 states was seen by the implementer, not by the auditor).
