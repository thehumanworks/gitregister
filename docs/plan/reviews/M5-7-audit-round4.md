AUDIT: M5-7-why, round 4 (`git diff` in `.work/accept-m57b`, 11 files, equal to `.work/_architect/m57-r4.patch`)
VERDICT: PASS with notes

N1 is fixed, and N2, N3, N5 and N6 are built as D84 and the packet say. I found no answer that contradicts D84, in either direction. The notes are small; none of them has to be done before the packet is accepted.

**What I ran**, in a scratch copy with the same `crates` and `tests`: core `written` 23, cli `why` 15, unit tests of `why` 2, cli `table` 17, `shapes` 2, `blame` 12, e2e `why` 25, `footprint` 9. All passed.

## Notes (by weight)

**R1 (low): the name of a tool keeps its whole memory.**
- `Written::of` (crates/cli/src/why/search.rs) cuts the name with `String::truncate`, which does not give the memory back. So a call that is kept holds the full size of its name, not 64 bytes.
- Measured with 12 calls and a name of 5 MB each, a transcript of 60 MB: 197 MB at the peak when each call has a path of its own (12 are kept), 147 MB when all have the same path (one is kept).
- It is no amplification: at most the bytes of the transcript once more. But it lasts over all sessions of the commit, while the transcripts themselves are held one at a time.
- Fix: `shrink_to_fit`, or make a new string of the first 64 bytes. The summary is made new and has no such rest.

**R2 (low): the sentence about 64 ends is no longer the real limit.**
- With the directories in the question, the 64 KiB is reached long before 64 levels. With names of ten characters a path of 30 levels is placed (`exact`) and one of 32 is not (`candidate`), also when it is the only one.
- The effect is on the careful side. Question 7 has a sentence for §5.7.

**R3 (low): one case is missing from the list of limits.**
- A file that was committed *and* removed before the blamed commit reads `exact` too (reproduced, `pr5.sh`). The general clause covers it ("neither the blamed commit nor the commit that the blame started from has"), but the list behind the colon names only "committed after the blamed commit and gone again".
- Shorter and complete, for §5.7 and the help: "one that was never committed, or one that neither of the two commits has any more or yet".

## The questions

**1. Memory.** Bounded as claimed. My script again, an ID of 1 MB:

| Files in the call | Round 3 | Round 4 |
|---|---|---|
| 1 | 23 MB | 19 MB |
| 100 | 124 MB | 20 MB |
| 300 | 325 MB | 20 MB |

- The implementer has 12 to 13 MB. My absolute numbers are higher and I did not look for the reason; what matters is that they no longer grow with the files.
- What I found kept for each call or path: the path itself (once, from the transcript), one shared `Written`, one shared `Prompt`. The third thing is R1.
- A clone for each path turns `what_is_kept_has_each_id_once` red.

**2. Two trees.** My cases of round 3 again (`pr34.out`):

| The call wrote | Round 3 | Round 4 | D84 |
|---|---|---|---|
| a file in a submodule | `exact` | `candidate` | as it says |
| a file behind a symbolic link | `exact` | `candidate` | as it says |
| a file committed one commit later | `exact` | `candidate` | as it says |
| the directory in other letters | `exact` | `exact` | a limit that it names |

- `ls-tree` fails (the tree of `docs` lost, both Gits; a clone without trees): `candidate`. By reading, a failure for either of the two commits leaves every end as a file; the cli test does it for each.
- The other way round, I found no `exact` lost that D84 does not name. A repository below a directory whose name is that of one of its own links or submodules loses it, which D84 says under "What it costs".
- Without `<rev>` the second tree is that of `HEAD`, read after the search. A commit made between the blame and that moment could change the answer. I take that as harmless and did not try it.

**3. `./<name>`.** Right, in both Gits (2.56.1 and 2.34.8). I asked `ls-tree` directly, in a commit with a file `f` in each of these directories:

| Asked | Answer, the same in both |
|---|---|
| `./-d/f`, `./:c/f`, `./:(top)x/f`, `./:!y/f`, `./\b/f`, a name with a line feed | that file |
| `./*/f`, `./?/f`, `./[a]/f` | only the directory of that very name, never `a` or `ab` |
| `./a*/f`, `./:(literal)a/f` | nothing |

- *Globs:* `ls-tree` compares names letter by letter, so `*` cannot match another file. The program sets neither `--literal-pathspecs` nor the environment, and does not need to for this command.
- *The user's environment:* with `GIT_LITERAL_PATHSPECS` or `GIT_NOGLOB_PATHSPECS` the answers are the same. With `GIT_GLOB_PATHSPECS` or `GIT_ICASE_PATHSPECS` Git refuses with status 128, so nothing is claimed.
- *`..`:* Git would resolve `./b/../a/f` to `a/f`. It cannot get there: a path with `..`, `.` or an empty part is refused before (`longer_ends`).
- *Where it is asked from:* top, subdirectory and linked worktree with both Gits, a bare repository and one with `core.worktree` elsewhere with the current one: each gave the right answer, because of `--full-tree`.

**4. The ID.** Cut at 64 bytes at a character boundary, with `…` behind it. The test has a character over the boundary and an ID of exactly 64 bytes, which stays whole. The 1 MB ID now prints 403 bytes in all, and `--json` has it whole (the same test compares it). Without the mark the test goes red.

**5. The help.** 39 lines; the test asks for fewer than 40 and was not changed. It says everything that §5.7 asks for: each of the limits is there, in one sentence. The shortening of the paragraph on `exact` took words away and no statement: "of several calls it is the last one, shown with the last prompt before it", "nor one that failed or took the line away". There is no room left, so the next sentence needs a decision. R3 would give one or two lines back.

**6. Anything bent.** Nothing. No new `allow`, no loosened bound, no change outside the packet's list. Changed expectations of existing tests:

| Test | Change | Reason holds |
|---|---|---|
| `the_help_of_why_says_what_can_be_wrong` | the new sentence of the limits | Yes, §5.7 |
| `git_is_asked_once_for_the_files_of_the_commit` | the names have `./` and the directories | Yes, N6 and D84. "Once" now means once for each commit, and the test checks both |
| `the_ends_that_are_asked` | the directories are asked too; `:(top)x` and `--output=x` are now placed | Yes, D84 and N6. Real Git confirms it (question 3) |
| `a_question_has_an_end` | a path that is too large alone is added; the bounds of 60,000 and 65,536 stay | Yes |
| `the_files_that_git_prints`, now `what_git_prints_of_a_tree` | a submodule is listed; a path that is not UTF-8 is left out | Yes. What is asked for is always UTF-8 |
| the property test | takes one or two trees with links and submodules; `-` and `:` are no longer refused | Yes. It counts two more rules that decide alone, with the same bound of 50 cases |

My breaks, each put back:

| Break | Red |
|---|---|
| `Written` cloned for each path | `what_is_kept_has_each_id_once` |
| Earliest calls first (green in round 3) | `the_latest_calls_are_asked_for_first` |
| Only the inner of two names (green in round 3) | `a_call_that_wrote_several_files` |
| Mine: a link that is the end itself is no file | `a_file_that_one_of_two_trees_has`, the property |
| Mine: a path that does not fit is asked in part | `a_question_has_an_end` and one more core test |
| Mine: the ID is cut without `…` | `an_id_of_any_size` |

**7. The two readings.** Both agree with §5.7 and D84.
- *The 64 KiB without `./`:* D84 counts "the directories of the ends in the question (more names within the same 64 KiB)", which is what is built. The text does not speak of `./`. The two bytes a name do not endanger the command line: 40,000 calls with short names ran.
- *A path whole or not at all:* one end that is not asked already makes the path name no file, so asking for part of it has no use and takes room from others.
- Sentence for §5.7, in the place of "At most 64 ends of a path are asked for; a path with more names no file":

> A path is asked about whole, with the directories of its ends, or not at all: one with more than 64 ends, or one that does not fit into what is left of the 64 KiB, names no file (with names of ten characters that is a path of some thirty levels).

*Time of the larger question:* 10,000 calls against a directory with 200,000 files took 0.75 s, 40,000 calls with short names 3 s (debug build, loaded machine).

## Not verified
- `scripts/gate fast`, the whole cli and e2e packages, `cargo mutants`, `nix build`, Linux
- a transcript of a real agent
- the time for many sessions (N4, left out on purpose)
- a blame during a merge, where the working tree has two parents and only `HEAD` is asked

The guard hook refused no command. No process of mine is running, and every break was put back. Scripts and outputs are in `/Users/tomas/experiments/gitregister/.work/_scratch/audit-m57`: `mem4.sh`/`mem4.out`, `pr34.sh`/`pr34.out`, `pr4.sh`/`pr4.out`, `pr5.sh`/`pr5.out`, `mut5.sh`/`mut5.out`. Some temporary directories of my runs are left under `/tmp/nix-shell.*`.

VERDICT: PASS with notes R1 to R3.
