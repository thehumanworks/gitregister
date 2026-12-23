# Status

Updated: 2026-12-23

**Milestone:** M1 (data contracts), starting. M0 is closed (tag `M0-done`).

| Item | State |
|---|---|
| Research record (`docs/research/`) | done |
| Specification | revision 3, after design review 2 (`docs/plan/reviews/spec-r2-formats.md`): transport in the code repository with the store as object directory, ledger-only snapshot currency, sharing levels `none`/`ledger`/`all`, voids that a person can link after, closed evidence grammar, transactional local writes (DECISIONS D18 to D23) |
| Formats and reference vectors (`docs/spec/FORMATS.md`, `docs/spec/vectors/`) | revised with the specification; vectors come from `scripts/dev/gen-vectors.py`, which shares no code with the product. `trees.json` states whole ledgers and session trees: which links count, which snapshots are current, merges, refused trees, what commands write |
| QA harness (`scripts/gate`, `scripts/qa/`), hooks, agents, skills | in place; a requirement now counts as covered only when a test names it |
| Nix dev shell, `nix build`, `nix flake check` | in place |
| Workspace (packet M0-1) | accepted: seven crates, lint policy, kernel `hex`, `gitregister --version` |
| Verification layer | tooling in place: Kani 0.69.0 and its Rust toolchain are pinned in the dev shell (`nix/kani.nix`), `verification/proofs` has a first harness, `scripts/qa/kani.sh` compares runs with `verification/harnesses.txt`, the perimeter check refuses deleted harnesses and lowered bounds. Verified on macOS (Apple silicon) only; the Linux package evaluates but has not been built |

## Next

| Packet | State |
|---|---|
| `M1-1-hash-codec` | accepted (`27d56d8`) |
| `M1-3-json-reader` | accepted (`e8045e6`) |
| `M1-2-names-union-replace` | accepted (`0825a7a`) |
| `M1-4-records` | accepted |
| `M1-5-detectors` | accepted, after three rounds: the detector grammar is at version 2 (`docs/spec/DETECTORS.md`), attacked by the second model (`docs/plan/reviews/detectors-v2.md`) and by a long generated run (6,000,000 texts, 1,500,000 transcripts) |
| `M1-6-ledger` | accepted, after two rounds: it found that a pair could be made impossible to unlink, which changed the format (DECISIONS D25) |
| `M1-7-session-tree` | accepted. Its report raised six questions about what `sync` may bring back, keep or lose; all are decided in FORMATS §3.0, §3.3, §4 and ARCHITECTURE §5.5 |
| `M1-8-review-fixes` | accepted: the 13 fixes from the second-model review of M1 (`docs/plan/reviews/M1-*.md`) |
| `M2-1-host` | accepted: the `Host` trait, the real host and the fake, finding the repository, creating the store, the environment rules for Git, files, the lock, the log. Verified on macOS with Git 2.56.1 only (also in the Nix sandbox); Linux and older Gits are M7 |
| `M2-2-store-io` | accepted: `core::plan` (what to write, as a value: the `fast-import` stream and the ref transaction) and the host's `Store` (reading a ledger whole or in part, a session with or without transcripts, applying a plan). Interrupted at every host call and killed for real, two writers raced, objects planted by plain Git refused. With 100,000 links: a commit's records in 27 ms, one new link in 48 ms (medians; packed store, macOS, Git 2.56.1). Its questions are DECISIONS D29 (a killed Git can leave a transaction half done) and D30 (the drain packs the store) |
| `M2-3-cli` | accepted: one table of commands that the parser, the help and the nearest-name hint all read; `render::terminal::Safe`, the only text a command can print; `init`, `status`, `doctor`, with `--json`, under both names. `status` on 100,000 links: 0.27 to 0.30 s (it counts by paths and opens at most 10,000 records; numbers it cannot settle are "at least N"). A closed output, a full disk (simulated) and an unwritable Git directory end with the right status. `doctor` probes the lock only when its file exists; `Host::metadata` is new. `git register --help` cannot reach the binary without a man page (M7). I tried the built binary by hand. macOS and Git 2.56 only |
| `M2-2b-store-hardening` | running. The second-model review of M2-2 (`docs/plan/reviews/M2-2-store-io.md`) said BLOCK with nine findings; all nine are taken: 1 to 6 and 8 in this packet and DECISIONS D31, 7 in the M2-4-import packet (the time of a transcript without times is the file's, never the clock), 9 in AGENTS.md and D10 |
| `M2-4-import` | running, beside M2-2b in a copy of its own (their file lists do not overlap). The refusal of a 512th snapshot waits for M2-2b's `PlanError`; the message for it is one line in M2-5b |
| `M2-3b-cli-fixes` | packet written. The second model reviewed M2-3 and M2-5a (`docs/plan/reviews/M2-3-5a-cli-render.md`): BLOCK, fourteen findings, none against the Markdown and HTML pages. Thirteen are taken: 6, 7 and 11 went into the running M2-2b, the rest are this packet, and ARCHITECTURE §7.2, §7.5 and §7.6 say the rules (a large ledger is "counted by name" with no claim about pairs; no write through a symbolic link; `doctor` exits 1 with its checks; one rule for JSON errors). Not taken: naming a wrong argument by position only. Starts when M2-2b and M2-4-import are accepted |
| `M2-5b-queries` | packet written (`link`, `unlink`, `show`, `sessions`, `transcript`); starts when M2-3b is accepted |
| `M2-6-verify-repair` | packet written; starts with M2-5b, in a copy of its own |
| `M2-5a-render-pages` | accepted, after two rounds: a session as Markdown and as an HTML page (`render::markdown`, `render::html`), every untrusted string through one place per format, compared with `cmark-gfm` and Python's parser on each test run. It found that GitHub's reader stops honouring long backtick delimiters (ARCHITECTURE §7.6 now limits a run to 79). I looked at the page in a browser at two widths, dark scheme; the first filter bar lay over the entries and was rebuilt. 30 MiB of transcript becomes a page in about 0.2 s. Not seen: the light scheme, printing, any browser but Chrome |
| `M2-4-adapter-generic` | accepted, after two rounds: the generic reader, the facts of a session, the AgentSession v1 view (active time, label, links and the summary form were settled in FORMATS §5.2 on the way) |
| `V-1-kani-k1-k5-k7` | accepted: 13 harnesses for K1, K5 and K7, each shown to fail on broken code; all verified in 12 minutes; limits in ARCHITECTURE §8.4; SHA-256 vectors for every length from 0 to 200 bytes added |
| `V-2-kani-k2-k3-k4-k6` | running |

Then: codex review of the M1 diff, `scripts/gate full`, close M1.

## Open questions for the owner

- Live GitHub and GitLab rows of the compatibility table (M7) need a test repository on each. Nothing is pushed anywhere until the owner provides them.

## Notes

- The colima profile `rattle` (stopped) is left over from the dropped Rattle plan. `colima delete rattle` removes it.
- Hardening, to settle before M1 closes: `Assembler::json_string` escapes a whole piece before it checks the size (up to six times the piece in memory for a moment); `UnionError` has no `Display`; `RecordError::Encoding` cannot be reached by a test.
- Test time is settled: tests are built with `opt-level = 1` (`[profile.test]` in `Cargo.toml`), which takes the kernel and core suites from 39 s to 7 s with the same checks on. No generated run was made smaller.
- The branch `dev` is on the owner's GitLab remote. Since 2026-12-23 the owner's instruction is to push it after every accepted packet without asking, and to report when the whole tool is done.
- From M2-2, for the hooks and drain packets (M3): the drain packs (`git gc --auto` under the lock, D30), and the measurement of REQ-NFR-005 is repeated on a store with loose objects. Recording a link costs 82 ms in Git processes alone (head 7, part 27, apply 48), nine processes at up to 7 ms each; if the whole command does not fit in 100 ms, fewer processes is where to look (one `cat-file --batch` for sizes and content).
- From M2-2, for the sync packet (M4): a fetch must not write into the store's object directory without the lock (ARCHITECTURE §5.1, Leftovers). To hold the lock over a network call would block every drain, so first look at fetching into an object directory of its own, with the store as alternate, and moving the pack in under the lock. A merge without a local ledger takes the remote commit as it is, so the checks of §7.2 run before the plan is made.
- From the review of M2-2, for the drain packet (M3): the drain calls `Store::tidy` when it has the lock, also when it then writes nothing; only the detached drain packs (ARCHITECTURE §5.1), and `gc` gets the lock like every Git writer (D31). For M7: the documentation says that on a file system without locks a killed write can make writes fail for up to an hour, and that `repair` ends that.
- The gate under load: the kill test of M2-2 used fixed delays and failed when the machine was busy (load 20 and more, `[40, 0]`). Since `M2-2c` it measures one write and steers the delays from what each kill showed; 16 of 16 runs passed under a load where the old test failed 3 of 3, with 3 to 12 kills per run landing in the middle of Git's work. From its report, for M2-2b: the test support's `collect` panics when a file vanishes while it reads, which a Git left alive can cause.
- From M2-3, for the queries packet (M2-5b): `run` takes a function that opens the host, for `-C`; messages quote commands in one way (the host's "not in a Git repository" message uses backticks, the rest quotes). `doctor`'s `binary` check compares only the version line.
- From M2-5a, for the queries packet (M2-5b): `render::markdown::write_session` and `render::html::write_session` take a `Session`, the entries (an iterator that can be cloned, or none for a summary) and the kinds; `max_text` cuts each untrusted string of the Markdown form. Entry numbers are places in the whole transcript, whatever the filter. For M6 (the forge comment): check that a line starting with `/` inside a fence is not read as a quick action by GitLab, and limit the number of entries.
- From M2-2, for the queries packet (M2-5): one read of a ledger stops at 1,000,000 files. Say what `sessions` and `verify` do past that, with the time and memory of a whole read at the limit; `show` and `link` read parts and do not meet it.
- From M2-2, for the kernel packet after V-2: the names of temporary refs (`core::plan::TempRef`) move into the kernel's `names`, under K6.
- From M2-2, for M7: `core.fsync` is ignored by Git 2.34 and 2.35, so there a power cut can leave a ref to an object that never reached the disk; test and document, or raise the minimum. Seven tests that start freshly written scripts once took 60 s instead of 5 s on macOS and never again in six runs.
- For the capture packet (M2-4-import), from the adapter's report: when `Facts::is_partial()` is true because of the directories, the scope is `mixed`; a relative `cwd` is not in the worktree and so leads to `mixed`; a session ID that redaction changes is refused; a marker can turn a text line into a JSON line, so facts always come from the redacted bytes.
- For the capture packet (M2): a title, and every other fact of a manifest, is computed from the redacted bytes; no public path builds the manifest of a new capture from text that did not go through redaction (review of M1, kernel question 1), with a test that a secret in the first prompt gives a title with the marker.
- After V-2: a kernel packet for the canonical writer and the assembler, which build the whole escaped string before they check the size limit (review of M1, kernel finding 3). The same packet: `impl std::error::Error for UnionError`; `names::parse_record_path` refuses `format` as a class itself (today the ledger reader does); the K4 property tests print their smallest failing case, which is generated text, and should print lengths.
- For the sync packet (M4): the four cases where step 7 of ARCHITECTURE §5.5 holds back, each with an end-to-end test; `Ledger` needs a query for "this session has a record of unknown format among its entries or tombstones"; a session-tree function that tells a snapshot without any entry from a replaced one.
- For the `verify` packet (M2): `ledger::read` stops at the first problem, and REQ-LEDGER-003 wants each one named. For queries (M2): the count of records of unknown format is for the whole ledger; REQ-NFR-007 needs to know whether the commit or session asked about is affected.
- For the hooks packet (M3): the 20 ms of REQ-NFR-004. Measured in M2-1: finding the repository 11.2 ms (two Git processes), one event file 5.0 ms (nearly all of it the sync to disk), background start 0.3 ms. To decide in the packet: no `git version` in a hook (the drain checks), the layout from `GIT_DIR` and its `commondir` file without running Git when Git set them, and no sync for an event file (a drain must cope with a damaged event anyway, and `scan` finds a commit whose event a power cut took).
- For `repair` and `doctor` (M2): a store whose creation a power cut interrupted can have `HEAD` and lack other parts; event files need hard links (no events on exFAT: `doctor` should say so); two processes that rotate the log at once can lose `log.1`; a writer that waited 250 ms or has no locks leaves a `.gitregister.tmp.<pid>.<n>` file when killed.
- For M7: the `safe.directory` limit for Git before 2.38 may not exist for commands that name `--git-dir` (seen with 2.56.1); check with an old Git before the documentation states it.
- Remote names that differ only by case can collide as loose refs on a file system that ignores case, as in Git itself. To document with `init` (M2).
- Design review 2 was run on revision 2 before the formats met more code; its dispositions are DECISIONS D23. Revision 3 itself is reviewed with the M1 diff.
