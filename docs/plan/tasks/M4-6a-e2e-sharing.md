# M4-6a-e2e-sharing: the sharing and transport rows, end to end

Milestone: M4    Agent: acceptance-tester    Depends on: the specification only (the commands land with M4-2b and M4-2c; the tests are written before them and run when they are there)

## Goal

Black-box tests of `share`, `fetch` and `sync`, written from the specification alone, with two or three clones and bare remotes in scratch directories and real Git. The sharing and transport rows of the scenario matrix (ARCHITECTURE 9.1) each have at least one test. Because the commands do not exist yet, the second product of this packet is a list of every place where the specification did not let you decide what a test must expect.

## Requirements

REQ-SYNC-001 to REQ-SYNC-007, REQ-SYNC-009, REQ-LEDGER-005, REQ-PRIV-001, REQ-PRIV-004, REQ-PRIV-005, REQ-STORE-004, REQ-NFR-009 (read each in `docs/spec/PRODUCT.md` and name it in the tests that cover it).

## What to read, and what not

Read: `docs/spec/PRODUCT.md`; ARCHITECTURE §4.2, §4.5, §5.5 (all of it), §7.3, §7.4, §7.5, §9.1; FORMATS §2, §3, §4, §6 (`consent`, `trusted`, `remote-error`), §8 (`share`, `fetch`, `sync`, `show`, `sessions`, `status`); DECISIONS D45, D46; the existing helpers in `tests/e2e/src/` and how `tests/e2e/tests/queries.rs` and `transport_spike.rs` build repositories. Do not read `crates/`, the packets of the implementers (`M4-2b`, `M4-2c`), or their reports.

## How the scenes are built (from the specification)

- A scratch `HOME`; unset `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `CLAUDECODE`, `CLAUDE_CODE_SESSION_ID`, `CODEX_THREAD_ID`, and every `GIT_*` variable of the caller in each child.
- A session: `import` of a transcript in the generic format (FORMATS §5.1) and `link <commit> <session>`; where a scenario needs `agent` or `assisted` links, the way of `attribution.rs` if it is on `dev`, otherwise say that the scenario waits.
- A remote: `git init --bare` in the scratch directory, reached by path and by `file://`. For ssh: a stand-in for the `ssh` program (a script on the `PATH` or `GIT_SSH`) that runs the remote's command locally with a clean environment, as ARCHITECTURE §9.1 says. No socket, no http.
- What a remote holds is read with plain Git (`git --git-dir=<remote> for-each-ref refs/register/`, `cat-file`), never through gitregister.
- Marker strings: every transcript has a title, a prompt and a "secret" of your own that occur nowhere else, so that a test can search a remote, an output or a state file for them.

## Scenarios (one test or more each)

Sharing:
1. Nothing is sent before `share`: after `import`, `link`, `git push` and `sync`, the remote has no ref under `refs/register/`; `sync` says why.
2. `share` shows both URLs (a remote with a `pushurl` and an `insteadOf`: all of them, resolved), the level, and the sentences about readers; a URL with a password is never printed with it. It writes the three configuration keys and nothing else in the code repository.
3. Level `ledger`: the link of a pushed commit goes, the transcript does not (no session ref on the remote; none of the marker strings in any object of the remote). Level `all`: the transcript goes after its entry, and the remote's objects hold the transcript's text but not the "secret" (redacted).
4. Selection by reachability: the link of a commit on an unpushed branch stays local and is listed as held back with its reason; after `git push` and `sync` it is there. A session with other commits that are not pushed keeps its newer transcript local (REQ-SYNC-004).
5. `--dry-run` equals what is then sent: compare the two JSON documents (`records`, `transcripts`, `refs`, `held`); the dry run changed nothing on the remote and no ref of the store (compare `for-each-ref` of `.git/register/store.git` before and after).
6. `private` and `allow`: a private session's link and transcript stay local; `allow` lets them go.
7. Ledger and transcripts on different remotes: remote L at `ledger`, remote T at `all` with `register.T.commits=L` (a remote without code); each gets what its level says.
8. The second clone: `fetch` alone brings the links (its `show` prints the first clone's link) and sends nothing; it works without `share`.
9. Two clones publish at once (as far as a test can drive it: the second publishes between the first's `sync --dry-run` and `sync`, and a hook on the remote that delays the first push): both sets of records end on the remote and in both clones after one more `sync` each.
10. Permission refused: a `pre-receive` hook on the remote that declines `refs/register/*` → status 2, the refusal is named once, `status --json` shows it remembered; a second `sync` tries again.
11. Missing remote ledger: delete `refs/register/ledger` on the remote with plain Git → `sync` says `missing` and sends nothing; `sync --restore origin` brings it back as it was. Replaced history: replace the remote's ledger by an unrelated commit → `replaced`; `sync --accept origin` goes on.
12. The URLs changed (`git remote set-url`) → nothing is sent, the output says to run `share` again; after `share origin` it goes.
13. `share origin none`: later syncs send nothing; what is on the remote stays.
14. An offline clone: it records links while the remote moves on through the other clone; its later `sync` merges both.

Transport:
15. A second push URL: both get the records. One of the two refuses: the other has them, the refusing URL is named, status 2.
16. A fetch refspec over `refs/register/` (`+refs/*:refs/remotes/origin/*`), `remote.origin.mirror=true`, and an `ext::` URL: each refused with the setting named, nothing sent, nothing written in the code repository.
17. Hooks of the code repository's configuration and of its hooks directory (`pre-push`, `reference-transaction`, `post-merge`) do not run for gitregister's own fetch and push (each writes a file when it runs).
18. A URL rewrite (`url.<base>.insteadOf`) in the code repository's local configuration is honoured; so is a credential helper there (a helper that records that it was asked, with the ssh stand-in or a `file://` remote as far as Git asks one).
19. The second clone is a shallow clone, then a partial clone (`--filter=blob:none` from a `file://` remote with `uploadpack.allowFilter`): `fetch`, `show`, `sync` work or say what they could not read (REQ-NFR-009), and the code repository gained no object and no ref (compare `count-objects -v` and `for-each-ref`).
20. ssh through the stand-in: scenarios 3 and 8 once more.
21. Footprint after all of it, in every clone: `git status --porcelain` empty, `git log --all` shows no register commit, `git for-each-ref` of the code repository unchanged apart from what the test's own pushes moved, `git push --mirror --dry-run` to a new, empty repository names no `refs/register` ref (against a remote that holds shared records it names them, because a mirror push deletes them there), the configuration differs only in `register.*`.
22. Both Gits where the harness has the switch (`GITREGISTER_TEST_OLD_GIT`).

## Files

May create or change: `tests/e2e/tests/sharing.rs`, `tests/e2e/tests/transport.rs`, `tests/e2e/src/**` (helpers; keep what existing tests use).
Must not change: anything else.

## Acceptance

1. Every scenario has at least one test that names its requirement; the tests compile and `cargo clippy` is clean for the package (`scripts/gate fast`).
2. The tests fail today only because the commands are missing (say how each fails), and the scene-building helpers are tried on their own: a helper test shows that the remote, the ssh stand-in and the two clones work with plain Git.
3. The report has the list "what the specification did not decide": each with the place, the two readings, and the one the test took. This list goes to the architect before the implementers finish.
4. No test sleeps a fixed time to wait for something; a wait has a condition and a bound.

## Out of scope

`purge`, `scrub`, `transcript --fetch`, signing, the automatic sync (M4-6b), http(s) (the compatibility table of M7), real forges.
