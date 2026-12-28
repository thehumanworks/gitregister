# M5-8 `stats` and `export`: the fresh passes and the landing (2026-12-28)

By DECISIONS D98 two agents with a fresh context worked on the code again from the checkpoint "M5-8: merge the paused work on stats and export (round 3) onto main", in place of a review agent. With the first pass that makes three, so there is no further one. What each did is in `docs/plan/reports/M5-8-stats-export.md` ("Round 4", "Round 5"). The lead read every change to the product code and the new tests.

| Found by | Fault | Weight | Corrected |
|---|---|---|---|
| Round 4 | Many sessions with worktrees of their own shared one question: lines `unknown`, no note, where `why` was `exact` | medium | yes |
| Round 4 | A private session that a person had withdrawn from the commit was named in `startedSessions.of` | medium, privacy | yes |
| Round 4 | `GIT_ICASE_PATHSPECS` and its like in the environment: every line `unknown`, and `why` only `candidate` | low to medium | yes |
| Round 4 | 664 MB of memory with a hostile transcript, now 24 MB | low | yes |
| Round 5 | A session made private while `export` runs: the records before that name it, and nothing said so | low to medium, privacy | yes, by a sentence: a written record cannot be taken back |
| Round 5 | An export that ends midway did not say what it had left out | low | yes |

At the merges with `main`: the marks of the sessions are read by `crates/cli/src/marks.rs`, which came with `forge comment`; the copy of this packet is gone, and `sync/mod.rs` and `sync/there.rs` are those of `main`. `export` and `forge comment` still look for the sessions above one in their own ways. An end-to-end test shows that they agree but for the sessions of mixed scope that D97 exports.

## Trial by hand

The built program with an isolated home in a `mktemp -d` repository (a path with a blank, a file with a letter outside ASCII, a binary file, a session that started another): records and hashes compared with `sha256sum`, `why` of the same line, `private` and `allow`, a closed pipe, a full disk, wrong arguments, `stats` as text and JSON. No fault. No text of a prompt was in the output.

## Open, known

- macOS was not tried. Git 2.43 to 2.45 were not run.
- An `info/attributes` inside the store changes what is binary (decided: a known gap). A text file of more than 512 MiB is called binary by its size; not tried.
- The search for who wrote the lines has a limit. A commit with some 50,000 separate runs, or 2,000 runs in a file that was written whole 200 times, reaches it after 2 to 3 seconds, and nearly all its lines are `unknown`, with a note.
- A ledger record that is damaged ends the command with status 2, and the sentence names its path, which has the ID of the session, also of a private one.
- An entry of a newer format cannot say who started its session, so a private session above it is not seen. `forge comment` has the same rule.

## The Nix build and a test of `main`

`nix build` on `7f660f1` failed on one test that is not of this packet: `query::tests::those_that_a_session_started_are_counted_in_one_pass` (item 96 of `docs/plan/tasks/M7-5-hardening.md`). It holds the time of the session list against a measure that is right only for a debug build. Measured alone, ten runs or more each: 0.42 in a debug build; 1.02 to 1.32 in a release build of this branch, and 0.78 to 1.06 of `main` (7 of 10 over the limit). `nix build` uses a release build, so `main` has the same fault, on a quiet machine too.

The corrected test of the hardening work (`claude/project-thread-fsqt7z`) was taken over unchanged, that one file only, so the two branches merge without a conflict. Right code takes 0.02 to 0.07 of the measure in both builds. In its first form (`66fc926`) the cheapest slow way, one bare scan for each row, still passed 3 of 10 runs here; the lead of that work then set the limit to a quarter (`aa84d0e`, the form taken here) and reports that the slow way failed 5 of 5 runs.

## Checks by the lead

| What | On | Result |
|---|---|---|
| `scripts/gate fast` | `7f660f1` | PASS |
| `cargo build --workspace && cargo test -p e2e --no-fail-fast`, Git 2.56.1 and 2.34.8 | `7f660f1` | 503 passed, 0 failed |
| `cargo fmt --check`, clippy and unit tests (release build) of `register-core` | `c539adf` (after it, only that test file differs) | clean |
| `nix build` | `c539adf` | passed, 3,620 tests, 0 failed |

## The merges after that

`main` moved three times while this was checked: signed ledger commits with M4-3 and the model store work, the hardening groups 2 and 3, and the capture speed work (M7-7).

- One conflict in `crates/host/src/environment.rs` and one in `crates/cli/src/lib.rs`: two neighbouring additions, both kept.
- One test of the signing work failed on the merged code: `signing::commands::the_commands_about_a_signature_have_these_variables`. This packet makes every command on the store run with `GIT_ATTR_NOSYSTEM=1`, and the three commands on the store that signing added are such commands. The expected list now names the variable.

| What | On | Result |
|---|---|---|
| `scripts/gate fast`, e2e with both Gits (506), `nix build` (3,721 tests) | `ab9dea1` | all passed, 0 failed |
| `scripts/gate fast`, e2e with both Gits (506), after the merge of M7-7 | `ce1aeb4` | passed, 0 failed |

`nix build` was not run on `ce1aeb4`.

## Left for the hardening list

Item 19 (a repository without a commit): `stats` and `export` say that Git cannot list the commits of 'HEAD', with status 2, as `show`, `link` and `resolve` do. `log` alone says that there is no commit yet. The one place to change them all is `crates/cli/src/code.rs` with the question `is_unborn` of `log.rs`.

