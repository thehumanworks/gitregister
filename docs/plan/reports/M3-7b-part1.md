PACKET: M3-7b-scan
STATUS: done
REQS: REQ-CAPTURE-007, REQ-CAPTURE-008 (the key only), REQ-LINEAGE-001 (the pair of an amend), REQ-STORE-005, REQ-NFR-004, REQ-NFR-006, REQ-NFR-008, REQ-INST-004, REQ-INST-005

This is part 1 only, as the lead's decision 1 divides the packet. There is no public command yet. `done` means part 1, not the packet. Paths of tests and sources are below `/home/user/gitregister/crates/`.

## What changed

- **a. `state/since`.** The codec is `core::drain::Since`. `init` writes the file through `cli::scan::since` when `state/` was absent before it made the store. It takes the clock at that moment, creates the file only where nothing is (mode 0600), and never replaces it. A dry run writes nothing. A bare repository gets the file too. If it cannot be written, `init` says so in one line and still ends with 0. `uninstall --delete-data` needed no change; a test shows that the file goes with the rest.
- **b. The bound.** `adapters::bound` reads a value with `Moment::parse`. The error names the three forms and never repeats the value. `cli::scan::bound` takes the option, or else `state/since`, or else gives a sentence that asks for `--since`.
- **c. The places.** `adapters::places` is pure, with at most 2,000 places for each directory of an agent. For `all`, for more than 1,000 days, and for more than 1,000 project names, it gives fewer and wider places. The days of `all` are found by the new pattern `Name::Digits`: the shell lists the directories, and only names of 4, 2 and 2 digits count. There are no places for Antigravity or for the generic format. `cli::scan::files::find` lists them through `drain/folders.rs` and `drain/places.rs`. It opens no file, does not list a directory that leads out of the agent's folders, and an unreadable directory loses only itself.
- **d. Unpacking.** `host::unpack` runs `zstd -dc` through the existing `run_within`, which already had the two-way pipe, the limit plus one byte, the dropped standard error, the environment, and the end of the process. A file has 120 seconds. `import` uses it. The size on the disk stays the one in `state/captured`, so the next import knows the file again. The drain does not unpack.
- **e. The reflog.** The host takes the second exact form `--format=%H %ct %gs`. The parser is `core::scan::Reflog`. The read in `drain/reflog.rs` is now shared (`head`, `printed`), with no change for the drain. `cli::scan::reflog::made` reads each worktree once.
- **f. `register.strict`.** `config::strict` asks Git with `--type=bool`. It is a function of its own, so a wrong value never stops a drain or an import.
- **Dead code.** `scan` is a `pub mod` of the cli library, as `drain`, `sync` and `status` are, and its tests call it from outside. No new `allow`.

Test support changed. `Disturbed` lets the real `zstd` run, lets `state/since` be made by a test that does not install hooks, and calls `before_write` for a file made with `exchange` too. `a_lock_that_cannot_be_had_ends_the_command` now starts from a register that has its `state/since`: it asserts that nothing changes, and `init` notes its time before it waits for the lock.

One existing case moved. `what_cannot_be_imported_is_refused_with_advice` had a damaged zstd frame and expected the adapter's message. With `zstd` on `PATH` that file is now "could not unpack". The old expectation stands in `a_compressed_file_that_cannot_be_unpacked_is_refused`, on a `PATH` without `zstd`, with the exact text.

### Signatures for part 2

```rust
// register_core::scan
pub enum Bound { All, From(Time) }                      // Copy
impl Bound { pub fn takes(self, at: Time) -> bool }
pub struct Made { pub commit: CommitId, pub at: Time, pub origin: Origin }
pub enum Origin { New, Amend(Option<CommitId>) }
pub struct Reflog { pub made: Vec<Made>, pub is_cut: bool }  // newest first
impl Reflog { pub fn parse(printed: &[u8], bound: Bound, asked: usize) -> Reflog }

// register_core::drain
pub struct Since { pub at: Time }
impl Since {
    pub fn encode(&self) -> Option<Vec<u8>>;
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Since>, StateError>;
}

// register_adapters
pub struct NoBound;                                     // Display names the three forms, without a full stop
pub fn bound(text: &str) -> Result<Bound, NoBound>;
pub fn places(format: Format, worktrees: &[String], homes: &[String], bound: Bound, today: Moment) -> Vec<Candidate>;
pub fn is_compressed(bytes: &[u8]) -> bool;
pub enum Name { /* as before, and */ Digits(usize) }

// register_host::unpack
pub enum Unpacked { Bytes(Vec<u8>), NoProgram, TooLarge, Failed }
pub fn unpack(host: &mut impl Host, packed: &[u8], limit: u64) -> Unpacked;

// register_cli::scan
pub fn bound(host: &mut impl Host, layout: &Layout, asked: Option<&str>) -> Result<Bound, String>;
pub fn is_strict(host: &mut impl Host, program: &str) -> Result<bool, String>;
// register_cli::scan::since
pub fn is_first(host: &mut impl Host, layout: &Layout) -> bool;
pub fn write(host: &mut impl Host, layout: &Layout, now: u64) -> Result<(), HostError>;  // now in nanoseconds
pub fn read(host: &mut impl Host, layout: &Layout) -> Option<Time>;
// register_cli::scan::files
pub struct Transcript { pub path: String, pub format: Format, pub size: u64, pub modified: u64 }  // nanoseconds
impl Transcript { pub fn can_be_within(&self, bound: Bound) -> bool }
pub struct Found { pub files: Vec<Transcript>, pub outside: usize, pub unreadable: usize }
pub fn find(host: &mut impl Host, worktrees: &[String], bound: Bound) -> Found;
// register_cli::scan::reflog
pub struct InWorktree { pub worktree: String, pub reflog: Option<Reflog> }
pub fn made(host: &mut impl Host, layout: &Layout, worktrees: &[String], bound: Bound) -> Vec<InWorktree>;

// inside the cli crate: crate::drain::{folders, places, reflog} are pub(crate) now
pub fn head(host: &mut impl Host, layout: &Layout, worktree: &str) -> Result<Option<String>, HostError>;  // drain::reflog
pub fn printed(host: &mut impl Host, head: &str, format: &str) -> Option<Vec<u8>>;                        // drain::reflog
```

What part 2 has to know:

- `find` gives files that were last changed before the bound too. `can_be_within` says which need not be opened (`files.notOpened`).
- A plain Codex file and its `.zst` twin are both in `Found.files`. Part 2 has to take one of them.
- Before it uses `Origin::Amend(Some(old))`, part 2 must check that both commits have the same parents. Git can have dropped the entry between the two, and then the next older entry names another commit.
- `InWorktree.reflog` is `None` also while a branch has no commit yet, so that is not always a fault.
- `worktrees::all` gives a worktree under its written and its real name. `made` reads such a one once and keeps the first name.

## Evidence

`scripts/gate fast`, last run, on the final code:

```
RESULT: PASS
```

This was the fourth run:

1. FAIL: a clippy lint in my test, and two cli tests that the guard in `Disturbed` stopped (see above). Fixed.
2. FAIL: `fetch::a_remote_that_gives_no_answer_says_why` in the transport tests of the host.
3. FAIL: `private::a_password_in_a_url_is_in_no_text`, in the same test program.
4. PASS, with no change to the code since run 2.

The failures of runs 2 and 3 are older than this packet. I ran each of the two tests 200 times, eight at once, on an untouched export of `HEAD` and on my tree:

| Test | `HEAD` | with this packet |
|---|---|---|
| `a_remote_that_gives_no_answer_says_why` | 40 of 200 fail | 36 of 200 fail |
| `a_password_in_a_url_is_in_no_text` | 98 of 200 fail | 93 of 200 fail |

So expect the gate to fail now and then on a busy machine. See the observations for the likely cause.

- The e2e suite passes: `cargo build --workspace` and `cargo test -p e2e --no-fail-fast`, as root without the two capabilities, as the scripts do it.
- Real Git, 2.56.1 and 2.34.8, SHA-1 and SHA-256: `the_times_and_the_pairs_are_those_of_the_entries` compares every time and pair with the raw file `logs/HEAD`, which has the old commit and the entry's own time. It covers `commit`, `(initial)`, `(merge)`, `(cherry-pick)`, `(amend)`, `cherry-pick`, `revert`, an empty subject, an amend and a new commit at a stop of a rebase, an amend after a reset, a fast-forward, and `GIT_COMMITTER_DATE` with an offset.
- Real `zstd`: 40 MiB out of a small file, 5 MiB of noise in and out, one byte over the limit, a program that never ends (its process is gone afterwards), damaged, cut and trailing bytes.
- Tests added: `core/tests/scan.rs`, `core/tests/drain/since.rs`, `adapters/tests/bound.rs`, `adapters/tests/places.rs`, one in `adapters/tests/claude_files.rs`, `host/tests/host/unpack.rs`, `cli/tests/cli/scan.rs` with `scan/{since,files,reflog}.rs`, two in `cli/tests/cli/import.rs`. Two in `host/tests/host/git.rs` now cover both forms.
- Property tests: the reflog against a second reader and on damaged input; a damaged `since`; the bound against `Moment`; a session anywhere below a worktree is at one of the places.
- Mutation check: 12 lines broken one at a time, 12 caught in the end, all restored.

| Line broken | Test that caught it |
|---|---|
| `Bound::takes`: `>=` to `>` | `every_entry_is_judged_by_its_own_time` and 3 more |
| reflog: the fast-forward exclusion removed | `the_word_before_the_colon_says_whether_the_commit_was_made_here` |
| reflog: `count >= asked` to `>` | `a_list_that_does_not_reach_the_bound_is_cut` |
| places: no day before the bound | `a_codex_thread_lies_in_the_directory_of_its_day` |
| places: the name below a worktree without `/` | `a_claude_session_lies_in_the_directory_of_a_worktree_or_of_one_below` |
| unpack: any status counts as success | `a_damaged_file_gives_nothing` |
| unpack: limit plus one | `what_is_larger_than_the_limit_is_refused` |
| files: directory check off | `what_leads_out_of_the_folders_is_not_looked_at` |
| init: written in a dry run too | none at first; I added the missing case to `a_later_init_writes_nothing`, which now catches it |
| since: written although `state/` is there | `a_later_init_writes_nothing` |
| import: never unpacks | `a_compressed_file_is_unpacked` |
| cli reflog: the drain's form | `the_times_and_the_pairs_are_those_of_the_entries` |

- Verification: n/a (no kernel code changed).

## Not done / known gaps

- Not run: `scripts/gate full`, Kani, `nix build`. New files are not tracked by Git yet, so `nix build` will not see them until they are staged.
- A register that `import` made before `init`, or one from an older version, has a `state/` already, so it never gets a `since` and `scan` will ask for `--since`. That is what FORMATS 6 says. An `init` that is killed between making `state/` and the file has the same result.
- An amend by `exec git commit --amend` inside a rebase is written as `commit (amend)` by Git 2.56 and as `rebase: <subject>` by 2.34, so with the old Git it is not seen.
- The reflog of a linked worktree whose directory was deleted by hand, without `git worktree remove`, is not read.
- `zstd` refuses a frame with a window over its default memory limit. That is reported as `Failed`.

## Needs a decision

1. `cherry-pick: fast-forward` begins with `cherry-pick`, and ARCHITECTURE 5.10 says that such entries count. It is what `git cherry-pick --ff` writes when it made no commit, so the commit can be anybody's. I leave it out, because the same section says that a session is never linked to somebody else's commit. Please confirm and add it to the text.
2. Codex moves archived threads to `archived_sessions/`. ARCHITECTURE 5.10 names only the day directories, so `scan` does not look there, though the drain does for a thread it knows. Should it?
3. `Found.outside` has no reason of its own in FORMATS 8. Should it count as `unreadable`, or not be told?

## Out-of-scope observations

- The two unsteady transport tests above fail with the old Git. In the first one the error is `Killed { program: "git", signal: 13 }`: that Git was ended by SIGPIPE. My reading, not proved, is that it writes to a remote helper that has ended already. For the second I did not see the error itself. If so, it is not only a matter of the tests: a remote that gives no answer can then be reported as a killed Git and not as `Unreachable`.
- `docs/spec/vectors/local.json` has no vectors for `since`. Proposal: accept `{"at":0,"t":"since","v":1}` and `{"at":99999999999,"t":"since","v":1}`; refuse `{"at":100000000000,"t":"since","v":1}` and `{"t":"since","v":1}`; newer `{"at":1,"t":"since","v":2}`.
- FORMATS 6 calls `bytes` of `captured` the size of the source file. For an unpacked file that is the packed size, while the stored transcript is the unpacked one. A sentence there would help.
- Not verified: Claude Code's own naming probably counts UTF-16 units, so a character outside the basic plane would give two `-`. The existing function `project` gives one.
