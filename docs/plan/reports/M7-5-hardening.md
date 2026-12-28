# M7-5: the hardening list, sorted

2026-12-28, piece I, on `main` at `7ce4d8a`. "Tried" means with the built binary in a throwaway repository; the rest is from reading the code. The open branches that I compared with: B `c7kwb2`, C `4u0suo`, E `rpks14`, F `pse1e5`, G `obnb8x`, H `ad4f7z`.

## To do now

In this order. The first group is what a user can meet.

| Item | What is so today |
|---|---|
| 2, 23 | **Tried: passwords are printed.** `gitregister https://ada:pw@host.test/x`, `help <url>`, `--https://ada:pw@…` and `show <url>` repeat the login. The sentence of `show` is in `code.rs`, which B changes: that line after B |
| 19 | Tried: `log` in a repository without a commit says that Git cannot list the commits of 'HEAD', status 2. `blame` and `why` say it well already |
| 36, 37, 35 | `resolve` at the limit of 500 failing Git calls: wrong `candidatesNotSearched`, status 0 with nothing written; the commits asked about use up the limit; one line more after a write |
| 67 | `init` beside `uninstall` without locks: the event can be left without its command, and every commit then fails. The cure is decided |
| 131 | `forge comment` that created its comment and then cannot list again does not say so |
| 95 b | `forge comment`: two GitLab servers on one host name with different ports are taken for one |
| 7 | `pause` on a register that goes between its two steps |
| 9 | Tried: `uninstall` after `core.hooksPath` changed takes the lines off where `init` put them. Left: to say where the hooks now are |
| 38 | `share` over the pieces of a deleted register: one advice with `init` |
| 47 | A line that somebody adds to a hook file between the last look and the deletion |
| 98 | The test of `forge sync` that names real hosts with a made-up login |
| 61 (part) | `forge sync` in the table of option-like names (tried: the answer is right); the JSON functions that `forge/page.rs` copies from `resolve/page.rs` |
| 22 | The lines that explain `~` and `?`, twice in `log` and `blame` |
| 45, 119 | Two guards that perhaps no test holds: break them and see |
| 80, 96 | Tests that judge by the clock |

## Done already

| Item | Where |
|---|---|
| 3 | `Consent::shown` is gone; `shown_url` is the one way |
| 12 | The loops in `host/lock.rs` and `store/killed.rs` have a bound |
| 15 | §7.1 and M4-2b round 5 |
| 16 | `mailmap.file` and `mailmap.blob` are switched off for the commands that would open them |
| 17 | M3-15 |
| 18 | `flake.nix` gives the checks both variables; the tests fail without them |
| 20, 55 | Tried: "names no commit of this repository" for `show`, `log`, `blame`; `resolve --from=--output=x` says that the commit is missing |
| 53, 63 | As the list says |
| 71 | `why/search.rs` leaves out calls that failed or were cancelled |
| 89 | The model `Announce` |
| 102 | `[profile.dev]` has `opt-level = 1` |
| 109, 110 | 110 as the list says; 109 is about `scripts/`, see below |

## Waits for a landing

| For | Items |
|---|---|
| C, then M3-22 (drain) | 14, 26, 27, 29, 30, 31, 32, 33, 41, 42, 43, 48, 59, 69, 76, 78, 79, 86, 87, 90, 94, 99, 101, 106, 107, 113, 126, 127, 128, 129 |
| D, M3-23, M2-9 (store) | 1, 68, 70, 88, 104, 112, 124, 130 |
| E (`purge`) | 5, 6, 8, 52, 54, 58, 60, 81, 97, 111, 118 |
| E and F (sync, fetch) | 4, 11, 28, 34, 39, 40, 44, 82, 83, 84, 92, 114, 115, 116, 121, 122, 123, 125 |
| B | 19 (the range of `show` and others, `code.rs`), 21, 25, 72, 73, 75, 85, 93, 100, 103, 117 |
| G | 13 |
| M7-1 (measuring) | 24 (see below), 75, 93, 103, 105, 117, 129 |
| M7-3 (the guide) | 62, 88, 91, 95 a, 105, 108, 111, 120, 122 |
| All of it | 10, the message pass: last, when no piece changes messages any more |

## Needs a decision of the architect

My proposal stands beside each. **Decided the same day (DECISIONS D100):** 24, 49, 50 and 51 as proposed; 65 is built at once; 66 is not built; 74 as the tests have it; 109 is mine.

| Item | Proposal |
|---|---|
| 24 | One time limit for the lookups of Antigravity's hook. It needs a way to stop a Git of the host after a time, in `real.rs`, which H changes: a packet of its own after H |
| 49 | `show`: one row with the decision that counts, all under `--all`; JSON as it is |
| 50 | Yes: the first 8 characters of the agent's own ID name a session when exactly one fits. It needs a requirement |
| 51 | Yes: once, after one second, on standard error, for commands that a person typed |
| 65 | A requirement for `register.<remote>.forge`; until then as documented |
| 66 | Not now: one question more for each request, for a case in which `resolve` offers the right candidate |
| 74 | As the tests of M5-6 have it; say it in FORMATS §8 |
| 109 | One more try in `scripts/qa/tla.sh` when Java crashed: yours, or give it to me |

## Not worth it

| Item | Why |
|---|---|
| 46 | A move that is killed at one moment, and `doctor` is silent about one file. A mark in `state/` costs more than it helps |
| 56 | §5.12 and `help serve` say it, the address that `serve` prints is safe, and holding `::1` too fails where IPv6 is off |
| 57 | Small, and `serve` works; the `Host` sentence of the 403 says what to do |
| 61 (rest) | An ssh alias as a forge's host: `ssh -G` runs a program with the user's configuration; `--remote` with a real URL is the way |
| 64 | No failure since the runs are alone on their machine; 80 and 96 are the tests that did fail |
| 77 | A property holds the two bounds together |

---

## Added after the list was sorted

| Item | State |
|---|---|
| 51 | Signing is on `main` since f039e86: free, given out after M7-5c |
| 24 | Packet M7-5d |
| 132, 133 | Done with the group of M7-5b |
| new | `a_program_that_lost_its_reader_has_failed_and_was_not_killed` (`crates/host/tests/host/process.rs`) fails where the gate was started as a shell job with `&`, because its children then ignore SIGINT. It is to set the signals for its own shells: in M7-5d |
| new | A remote with ssh and a GitLab pipeline whose server has another web port: the API is asked on the usual port of the host; the port of the pipeline is the better guess |
| new | `sessions --path <path>` without a range takes `HEAD`, so on a branch without a commit it is status 2 although nobody typed a name. It is to give an empty list with status 0 (report of M7-5f) |
