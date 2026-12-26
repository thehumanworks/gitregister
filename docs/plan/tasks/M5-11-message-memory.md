# M5-11-message-memory: a commit's message is held within a bound
Milestone: M5    Agent: implementer    Depends on: M5-2-log-named (the use by `blame` arrives with M5-3 and needs nothing more)

## Goal
`log`, `show`, `blame`, `resolve` and every other command that names commits read the first paragraph and the co-author lines of each commit. Today they read up to 1,000 commits in one answer of Git and hold every message whole, so a repository that somebody cloned can make them take gigabytes. After this packet what is kept of a message has a bound, and what is read at once has one too.

## Requirements
- REQ-NFR-008 (bounded resources on input that a clone brings), REQ-QUERY-006 (the documents).

## The defect
Re-audit of M5-3, round 2 (2026-12-25), with Git 2.56.1 and 2.34.8. Each commit adds one line to `f`; its message has a first paragraph of 160,000 lines (about 4 MB). Similar messages pack very small.

| Messages | Commits | Pack | `git blame` | `gitregister blame f` | `blame --json f` |
|---|---|---|---|---|---|
| short | 40 | 13 kB | 9 MB | 10 MB | 9 MB |
| first paragraph of 160,000 lines | 40 | 57 kB | 36 MB | 731 MB | 524 MB, 154 MB printed |
| the same, through a clone | 120 | 149 kB | 102 MB | 814 MB | |
| 150,000 co-author lines | 40 | 809 kB | 80 MB | 521 MB | 566 MB |

`log` takes the same (742 MB for the second row). Where: `told` in `crates/cli/src/code.rs` (one `rev-list --no-walk --stdin` with the subject and the body of every commit; when the answer is over the host's 256 MiB it asks in halves and still collects both), and what its callers keep.

## Design
Fixed (ARCHITECTURE §7.1, "What is kept of a commit's message"; FORMATS §8, `subjectIsCut`):
- Kept of a message: the subject up to 4,096 bytes, cut at a character boundary, with the fact that it was cut; the first 64 `Co-authored-by` values, each of at most 1,024 bytes (a longer value is not one). Nothing else of a message is kept after its answer is parsed.
- Read at once: at most 8 MiB of Git's answer for messages. The size of each commit object is asked first with `cat-file --batch-check` (a form the host already allows), and the commits are asked for in groups whose sizes stay below the bound. A commit that is larger than the bound alone is asked for alone.
- A document shows a cut subject with `subjectIsCut: true`; the key is absent otherwise. The text forms show the cut subject with `…` at its end, as they show other cut text.
- Nothing that these commands answer changes for messages within the bounds: every example document and every existing test stays as it is.
The implementer's choice: whether Git cuts (a format that prints only what is kept, if one exists that both Gits have and that does not change the bytes of a short subject) or the reader cuts while it parses; how a commit that is larger than the bound alone is read (its answer may be up to the host's limit; say in the report what the command holds then, and measure it).

## Model
none: reading commit messages within a bound changes no protocol. No store write, no lock, no queue and no remote is touched; the packet's promise is a bound on memory, which a model of steps does not see and the measurements of the acceptance section do.

## Files
May create or change: `crates/cli/src/code.rs`, `crates/cli/src/code/**`, the callers' use of what `told` gives, `crates/render/**` where a subject is printed, their tests, `crates/cli/tests/json/**` for one new example, `tests/e2e/tests/**` for new tests.
Must not change: `crates/host/src/process.rs` (the host's limit stays), the forms of Git commands other than the one that reads messages, `docs/spec/**`, `scripts/**`.

## Acceptance
1. The table above, made by a test helper (both Gits): our process's largest resident memory for `log`, `show <range>`, `blame f`, `blame --json f` is at most 64 MB in every row, measured as the tests of M5-3 measure it. No time bound.
2. One commit with a message of 300 MB (over the host's limit): the command ends with status 0 or says in one sentence which commit's message it could not read; it does not end with the host's refusal for the whole range, and the other commits are answered.
3. A subject of exactly 4,096 bytes is whole and has no `subjectIsCut`; one byte more is cut and has it; a cut never splits a character (a subject of 4,095 bytes followed by a character of three bytes). 64 co-author values are kept and the 65th is not; a value of 1,025 bytes is none.
4. An agent's co-author line among the first 64 still gives what it gave before (the test that reads agent marks from commits, unchanged).
5. Property test in `core` or `cli`, whichever holds the parser: for any message, what is kept is within the bounds and equals what the unbounded reading would have kept, cut.
6. The number of Git processes for 1,000 commits with short messages grows by at most one (the size question), counted.
7. `scripts/gate fast`; the end-to-end package; mutants of the changed lines.

## Out of scope
Messages in the drain (`core` reads trailers of single commits there; say in the report if you see the same growth). The author and committer names, which Git bounds by itself. Commit messages in `export` and the viewer (their packets).
