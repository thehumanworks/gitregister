# M3-7b `scan`: ready to land

`git register scan [--since <day|time|all>] [--dry-run] [--json]` finds the Claude Code and Codex sessions that worked in a repository without the hooks, captures them, and links them to the commits of the reflogs. Branch `claude/project-thread-obnb8x`, with `origin/main` at e5e3eff merged in.

## Passes

| Pass | What | Report |
|---|---|---|
| Model | `verification/models/drain/Scan.tla`, four configurations. It showed that two rules of the packet as first written lose links | `MODEL-scan.md` |
| Part 1 | `state/since`, the bound, the places of the agents' files, reflog times, `zstd`, `register.strict` | `M3-7b-part1.md` |
| Part 2 | the command; `import` now tells waiting commits | `M3-7b-part2.md` |
| Pass 2 | six faults of the edges, three from a trial by hand | `M3-7b-pass2.md` |
| Black box | 55 end-to-end tests from the specification, by an agent that did not read the code | `E2E-scan.md` |
| Pass 3 (last) | an excluded session no longer gets links from stored facts; a marker without a name goes to the root of its family | `M3-7b-pass3.md` |

## A fault that was on `main`

`import` wrote `state/captured/` and told no drain. A commit that waited for that session stayed unlinked until its day was over. Fixed here, with the test that failed first (`drain::imported`).

## Evidence on the merged tree

See `../reviews/M3-7b-scan.md`.

## Known and open

- A commit from inside a `rebase -i` with `fixup`, taken back with `reset`, is not linked: its reflog entries are `rebase (fixup)` and `reset`, which do not count as "made here". Reading a rebase's pairs from the reflog would cure it; the packet leaves that out.
- A session of which this clone has no content cannot be checked against `register.exclude`; a marker that names it still links it.
- A scan of 300 sessions and 1,500 commits takes 20 s, and 10 s the second time; the rest of the cost is in `core/link`.
- Not run: `scripts/gate full`, Kani, mutation testing with `cargo mutants`, macOS, real transcripts.
- Left for piece C (model `drain`): a session's first event is no news when `scan` or `import` captured it before; a purge does not empty `decided`.

## For the architect

Decisions that were taken here and may be changed:

- After an amend or a rebase the links of the old commit are still copied for a session that is excluded now: a copy says nothing new, and without it an amend would lose a link that nobody withdrew.
- `cherry-pick: fast-forward` does not count as made here. Codex's `archived_sessions/` is looked at. A name that leads out of the agent's folders counts as `unreadable`.
- The line about waiting commits counts only those for which this scan held something back.

Text for the specification:

**ARCHITECTURE 5.3.** "The exclusion is asked again of what the store has when the transcript is not read, because somebody can have set it since. The links that exist stay. When it cannot be told, no link is made. A copy of a link for a rewritten commit is no new link."

**ARCHITECTURE 5.10.** Replace the text by the sentences of `MODEL-scan.md`, "Sentences of ARCHITECTURE 5.10 that should change", and add:

- "The bound is about what the register does not have: a session that the ledger has is taken whatever the bound is, when its file is opened. A Codex thread goes on in the directory of the day on which it began, so the files that `state/captured/` names are looked at too, when they were changed since the bound."
- "Codex's `archived_sessions/` is a place beside the day directories. A name that leads out of the agent's folders counts as unreadable."
- "A commit whose event still waits is decided with the markers of the event. A session that such a marker names takes part in the decision also when nothing is recorded of it, and gets no link then."
- "`cherry-pick: fast-forward` made no commit and does not count. The reflog of a worktree whose directory was deleted is read as long as Git has it. A reflog that Git cannot read is said, and the status is 2; a branch without a commit is no such case."
- "Sessions of this repository that began before the bound are counted, and one line names the UTC day of the earliest: `--since <day>`, or `--since all`. When nothing of this repository was found, or files were left unopened for their age, one line says that older sessions were not looked at. Neither line comes with `--since all`."
- "A recorded session that `register.exclude` covers now is counted under the refused files as excluded. What was captured before a failure is printed with the failure."

**ARCHITECTURE, `import`.** "An import that captures something new empties `decided` in `state/tried` first, as `scan` does. Without locks it writes none of the files of `state/`."

**ARCHITECTURE, the list of commands (D63).** "Recording" names `scan` after `import`.

**ARCHITECTURE 5.2.** "(empty for `scan`)" becomes "(for `scan` those of the commit's event while the queue has it, otherwise none)".

**ARCHITECTURE 7.1.** The reflog is also read with `--format=%H %ct %gs`, a second exact form.

**FORMATS 6.** `tried`: "A name goes when news arrives ..." gets "and `scan` and `import` take all names out when they have captured something new". `captured`: `bytes` of a compressed file is its size on the disk. `partial` is also true when a name that is not absolute was left out.

**FORMATS 8, `scan`.** `sessions` has `before`: the sessions of this repository that began before the bound and are not in the register. `captured[]` carries `started`, as `sessions` does.

`verification/models.txt` already has the four lines of `Scan.tla` on this branch.
