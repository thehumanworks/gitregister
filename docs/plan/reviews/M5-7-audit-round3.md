AUDIT: M5-7-why, round 3 (`git diff --cached dc82e0e` in `.work/accept-m57b`, 14 files)
VERDICT: BLOCK, for one small fix (N1). The rest is PASS with notes.

The five rules of D79 work and each has a test that fails without it. The findings of the first audit are closed, except for what §5.7 now lists as limits. N1 is new in this round: a crafted transcript makes `why` take memory without a bound. N2 needs a decision from you, or a wider sentence in §5.7.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-QUERY-004 | The contract of §5.7: yes. "Never more certain": the holes of N2 | Yes; five rules, seven breaks, all red | Q1, Q2 |
| REQ-CAPTURE-010 | Yes | Yes | the parent is named, also when it was withdrawn (Q4b) |
| REQ-QUERY-006 | Yes, as FORMATS §8 has it | Yes | `why.json`, `shapes` 2 passed |
| REQ-NFR-008 | No: N1 (memory), N3 (the entry's ID) | No test for either | below |

**What I ran**, in a scratch copy with the same `crates` and `tests`: core `written` 21, cli `why` 13, `table` 17, `shapes` 2, `blame` 12, e2e `why` 21, `footprint` 9. All passed.

## Findings (by weight)

**N1 (blocks): memory grows with the entry's ID times the files of the call.**
- `crates/cli/src/why/search.rs:219` keeps a clone of `Written` for every path by which a call could be the writer. `Written` holds the entry's ID, which is not cut (line 37).
- One Codex patch, an ID of 1 MB, every file ending in `/f`, asked for `f:1`:

| Files in the call | Transcript | Peak memory |
|---|---|---|
| 1 | 1.00 MB | 23 MB |
| 100 | 1.01 MB | 124 MB |
| 300 | 1.02 MB | 325 MB |

- That is 1 MB for each file. A line may have 8 MiB (`json::Limits::TRANSCRIPT_LINE`). By calculation, not run: an ID of 4 MB beside some 100,000 short changes asks for hundreds of GB.
- The transcript can come from a remote, so this is REQ-NFR-008. Round 2 kept one `Written` and did not have this.
- Fix: share one `Written` among the paths of a call, or keep only its entry number. Add a test with a long ID and many files.
- Reproduce: `mem.sh`, output in `ms.out`.

**N2 (decision): `exact` for a file in another directory that does exist.** All four reproduced with the built binary (`pr3.sh`, `pr3.out`). The root's `README.md` is a person's, and the call wrote the same line elsewhere:

| The call wrote | Why rule 1 misses it |
|---|---|
| `sub/README.md`, where `sub` is a submodule of the commit | `ls-tree` prints nothing for a path inside a submodule |
| `link/README.md`, where `link` is a symbolic link to `docs`, and `docs/README.md` is in the commit | the same for a path through a link |
| `Docs/README.md`, where the commit has `docs/README.md` (a file system that ignores case, as on macOS) | the names differ |
| `docs/README.md`, which was committed one commit after the blamed one | the blamed commit does not have it yet |

- The first two can be answered from the commit: an end that runs through an entry that is no directory (a submodule or a link) should count as a file. That needs the directories of the ends in the same question.
- The fourth is ordinary work: an agent writes everything and commits it in pieces. Asking the tree of the commit that the question is about as well would close it where the file is still there.
- What you do not close belongs in the sentence of §5.7 (Q1).

**N3 (low to medium): the entry's ID is printed whole.**
- `crates/cli/src/why/page.rs:133`. The 1 MB ID put 1,000,336 bytes on the terminal. It is escaped.
- `tool.entry` and `prompt.entry` in `--json` have to be whole, because FORMATS §8 says they are the ID that `transcript --json` gives. The text form can cut: the entry's number beside it is enough to find it.

**N4 (low to medium): the time now grows with the number of sessions.** See Q5: 101 sessions took 3.7 s where round 2 took 0.3 s.

**N5 (low): two rules without a test.**
- "The latest calls are asked first": with the order turned round, cli `why` and e2e `why` stay green.
- A string below two nested members that both name a possible file: with only the inner one counted, core `written` stays green, the property test too.

**N6 (low): ends that begin with `-` or `:` are never asked.** The comment (written.rs:265) says Git takes `-` for an option. Behind `--` it does not. The effect is only a needless `candidate` for a repository below such a directory.

## The questions

**1. My findings of the first audit.** `probe.sh` and `pr2.sh` ran again, unchanged.

| Finding | State |
|---|---|
| F1, table length | Closed |
| F2, Codex deletion (C, C2) | Closed: C names `exec-add`, C2 is `candidate` |
| F3, same name elsewhere (A) | Closed when the commit has both files. As my script runs it: still `exact`, see below |
| F4, patch of two files (B) | Closed |
| F5, call after the commit (D) | Closed |
| F6, unread session (F) | Closed: "1 session could not be read. It may have written the line later." |
| F7, name and summary (E) | Closed: 637 bytes instead of 6,000,307. The ID is left (N3) |
| F8, short line and damaged transcript | Closed as D79 decided: "No transcript was read." |
| F8, `tool.at` | Closed, whole seconds |
| F8, unlinked sub-agent (G), failed call | Closed |
| F8, patch context, partial line, one-string diff | Still `exact`; §5.7 and the help list them |

*Case A.* The implementer is right about my script: its commit never had `docs/README.md`. It is the limit in kind, but the text names it too narrowly. §5.7 says "a longer path which the commit **no longer** has". In case A the commit never had it, and in N2 the file is there in another form. The help says "does not have", which is right for case A and still does not cover a submodule or a link. I judge case A as an accepted limit once the sentence is true, and the submodule and the link as a hole in rule 1. Proposed sentence, if nothing of N2 is built:

> and a file that a call wrote under a longer path which the blamed commit does not have as a file under that very name: one of another repository or of a submodule, one reached through a symbolic link or by another case of its letters, one that was never committed, or was committed later or removed before.

**2. The five rules.** Each has a test that fails without it.

| Break | Red |
|---|---|
| Rule 1 gone | five core tests, the property among them |
| Rule 2 gone (one of the implementer's) | `a_call_that_wrote_several_files`, the property |
| Rule 3, `delete` gone (one of the implementer's) | `a_file_that_was_deleted`, the property |
| Rule 4 gone | `a_call_that_was_too_late_or_failed`, the property |
| Rule 5 gone | the same two |
| Mine: `delete` does not reach what is nested below | `a_file_that_was_deleted`, `the_old_text_in_an_array_of_edits`, the property |
| Mine: no 64 KiB limit | `a_question_has_an_end` |
| Mine: the status of `ls-tree` is ignored | `git_is_asked_once_for_the_files_of_the_commit` |
| Mine: earliest calls first; only the inner name | nothing (N5) |

The second implementation has all five rules and takes its files from the generated call.

**3. `ls-tree`.** The right choice: it needs directories only, and `cat-file` cannot tell a missing blob from a missing path in a partial clone. It is already in the host's list. Each case below had both files in the commit, and `candidate` is the right answer:

| Case | Answer |
|---|---|
| Directory with a line feed, a tab, a quote, `*` | `candidate`; with only the root's file `exact`, also right |
| Directory `-dash` or `:colon` | `candidate`; with only the root's file also `candidate` (N6) |
| SHA-256 repository | `candidate` |
| `GIT_LITERAL_`, `GLOB_`, `NOGLOB_`, `ICASE_PATHSPECS` set | `candidate` |
| 10,000 calls, each with ends of its own | `candidate`, 0.4 s |
| The tree of `docs` is lost, Git current and 2.34.8 | `ls-tree` ends with status 1, `candidate` |
| Clone without trees (`--filter=tree:0`) | `candidate` |
| Submodule, symbolic link | wrong `exact` (N2) |

*Failure of `ls-tree`.* I found no way to turn it into a wrong `exact`. An end is taken for a file until an answer says otherwise (written.rs:223), an end that was not asked fails the test in `Ends::name` (written.rs:243), any status but 0 leaves everything as it is, and output that is cut or not understood ends the command with an error. A call whose path is the blamed path itself (`/` and the path) needs no question and still counts, which is right.

**4. The two decisions.**

a. *64 KiB, latest calls first:* right. It can only take claims away. When a later call cannot be placed, an earlier one can be named, as with every other rule. Sentence for §5.7:

> All ends of one question together have at most 64 KiB, and those of the latest calls are asked for first; an end that did not fit counts as a file of the commit, so its path names no file.

b. *A sub-agent that a withdrawn sub-agent started:* I agree with your reading. The person judged one pair, and the ledger has a record of that pair only. The answer is not misleading: it says `started by my-agent:b`. Sentence:

> Only its own pair counts: a session that a withdrawn session started is still looked at, unless its own pair was withdrawn too.

**5. The cost of reading all transcripts.**
- One linked session with 99 sub-agents, 0.2 MB each, all with a matching call, debug build on the loaded machine, three runs each:

| Build | Time |
|---|---|
| Round 2 | 0.3 s (first run 1.2 s) |
| Round 3 | 3.7 to 3.9 s |

- That is about 35 ms a session, so 1,000 sub-agents would take over half a minute (calculated). About 40 % of the processor time is system time; I take that for the Git processes of each session, but did not measure it apart.
- The bytes stay bounded: one transcript is held at a time. What is kept from each is not (N1).
- It can be avoided. Only a session *after* the named one in the order can have "written the line later". Reading from the last session backwards, and stopping at the first call that is placed, says the same with less. The states of the other sessions are known from their manifests, except for damage inside a transcript. The count in the text would then have to mean the later sessions.

**6. Privacy and output.** The ID is the one thing of a transcript that is not cut in the text (N3). Name, summary and prompt are cut in both forms. Everything passes `Safe::escape`; no raw escape byte in case E. The paths that go to Git are arguments in a vector behind `--`, not a shell string; they show in the process list while Git runs. By reading, no transcript text reaches an error message or a log.

**7. Anything bent.** Nothing found.
- No new `allow`, dependency, or change of a script, a check or the specification. All files are in the packet's list.
- Expectations changed together with the code, each with a reason in D79 or FORMATS §8: the sentences of `no tool call matches` and `line too short`, `bytesLeftOut`, whole seconds, `mayBeIncomplete` in `why.json`, and a summary with a line feed over two lines instead of `\u{a}`.
- The dates of the calls in the older tests moved before the commits, because of rule 4. The tests still check what they checked.

## Not verified
- `scripts/gate fast`, the whole cli and e2e packages, `cargo mutants`, `nix build`, Linux
- a transcript of a real agent
- N1 beyond 300 files, and the case of N2 on a file system that keeps case apart

My scratch copy differs from the audited tree in nothing under `crates`; every break was put back. No process of mine is running. Scripts and outputs are in `/Users/tomas/experiments/gitregister/.work/_scratch/audit-m57`: `probe3.out`, `pr23.out`, `pr3.sh`/`pr3.out`, `mem.sh`/`speed.sh`/`ms.out`, `mut3.sh`/`mut3.out`, `mut4.sh`/`mut4.out`. Some temporary directories of my runs are left under `/tmp/nix-shell.*`, which I did not clear because other agents have theirs there too.

VERDICT: BLOCK (N1). With N1 fixed: PASS with notes N2 to N6.
