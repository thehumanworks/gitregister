# M7-1-performance, first pass (2026-12-28)

The [30 December trials](verification-integration.md#full-size-hook-and-ledger-trials)
cover the expanded hook and ledger commands on the full SHA-1 fixture.
They include the [reporting correction](verification-integration.md#how-the-report-describes-a-short-run)
for short samples and separately built binaries. The first pass below
describes an older checkout.

`tests/perf` builds the fixture and measures; `docs/perf/REPORT.md` has the numbers of the last run of each command. `sha1` was run more than once: the first runs, at a load of 9 to 13, missed the bound of most hooks and once that of `link` (112 ms), and were replaced when the load fell. **The run is not quiet** (the load average was between 3 and 12, on 4 cores that other checks shared). It is on Linux, on the cloud container. The run on a quiet machine is still owed.

## Commands

```
nix develop -c bash
cargo build --release -p gitregister          # the program that is measured
cargo run --release -p perf -- fixture <dir>  # sha1, sha256 and absent; what is there is left
cargo run --release -p perf -- hooks  <dir>   # about 1 min     (--format sha256 for the other one)
cargo run --release -p perf -- drain  <dir>   # about 5 min
cargo run --release -p perf -- ledger <dir>   # about 6 min, takes 'absent' in
cargo run --release -p perf -- report <dir> --to docs/perf/REPORT.md
```

- The whole fixture is in `/home/user/gitregister/.work/_scratch/m71/full` (345 MB) and can be used again. `report` takes the last results of every command there; delete `full/results` before the quiet run, or the old loads stay in it for whatever is not measured again.
- To try things: `fixture <dir> --part 100` (30 s), then `--runs 5 --seconds 3`. `--git "$GITREGISTER_OLD_GIT"` measures with Git 2.34.8, `--program <file>` another build, such as that of `nix build`.
- Each command measures in a copy of the fixture and removes it. Only Ctrl-C or a kill leaves a `copy-...` in the directory; delete it.
- A measurement ends after 200 runs or 20 seconds (`--seconds`), so slow ones have few runs; the report has a column for that. Of 3 to 19 runs the 95th percentile is the slowest.
- A command that lands later (`stats`, `export`, `scan`, `purge`) is one line in `tests/perf/src/ledger.rs`; the place is marked.

## The fixture

10,000 commits, each with a file of its own; 100,000 links of 20,000 sessions (10 on each commit, 5 commits for each session); 200 sessions with a transcript of 1 MiB; 520 ledger commits, 20 of them merges; packed by `repair`. The sessions stand in the messages of the commits (plain `git fast-import`), and two clones record them with `resolve --write` in 500 turns and exchange them with `sync`. So the links have the evidence `trailer`, and the 19,800 sessions without a transcript have no session record, only links. `absent` is a clone that has 100,000 links to 100,000 commits which it lacks.

Building it took 24 min (`sha1`, load 6 to 18), 31 min (`sha256`) and 20 min (`absent`). What makes it slow is the product, finding 3.

## Findings

1. **A 30 MiB transcript misses its bound: 3.8 to 4.6 s, not 2 s**, by the hook and by `import`. A quiet machine of this kind will miss it as well: one `import` takes 4.4 s of processor time. The search for secrets is 1.1 s of it (`redact --check` alone) and **about 1.7 s is compression that is thrown away**. `fast-import` first writes a pack, compressed at Git's default level; because it holds few objects, Git then unpacks it and compresses each object again at level 1. With `pack.compression=1` in the store's configuration, tried by hand, twice in turns with the setting off:

   | | Wall time | Processor time |
   |---|---|---|
   | as it is | 5.0 to 5.4 s | 4.3 to 4.4 s |
   | `pack.compression=1` | 3.3 to 3.5 s | 2.6 to 2.8 s |

   What is stored is the same size either way (15,020 KiB for one such text, `fast-import` alone). The load was 8 to 9, and the text is made up.
2. **A commit of an agent whose session has 30 MiB takes 4.5 to 4.7 s, not 1 s.** The drain captures the whole transcript before it writes the link, although the marker names the session. With 1 MiB it is 0.24 to 0.29 s. So finding 1 alone does not bring this under 1 s.
3. **Everything that reads the whole ledger takes 2 to 3 s and 216 MiB** with 100,000 links: `sessions`, `resolve` of one commit (2.9 s), and `transcript` of one session (2.7 s for 1 MiB; it lists the whole ledger, I take it for the commits of the session). Git needs 0.3 s for the listing and 0.5 s for the records; the rest is spent in the program. No requirement bounds these.
4. **`sync` of one new link takes 11.8 s and 935 MiB** (`sha256`: 13.3 s, 1,043 MiB), with the remote on the same disk. It lists and reads a whole ledger five times, about 2 s each. No bound either, but this is the command that a team runs most.
5. **`resolve` with the linked commits absent** (the item added on 2026-12-25): 4.8 s where it was 23 s then, on another machine. About 2.5 s of it is reading the ledger (`sessions` there takes 2.6 s). The rest I did not take apart.
6. `resolve --write` of 1,000 commits took up to 26 s when 93,000 commits had links (loaded machine): it compares each with every linked commit. `resolve` also starts two Gits for each commit that is named by itself, and only a few for a range.
7. **The hooks keep their bound**: 95th percentile 2.7 to 14.6 ms at a load of about 3. At a load of 9 to 12 most of them missed it (20 to 51 ms), so a busy machine says nothing here. `post-rewrite` is the slowest, 9.6 ms where the program alone takes 2.8: the shell text around it starts `mktemp`, `tee` and `rm` to keep the input for a hook that follows. The only Gits a hook starts are `rev-parse` and `config`. A `git commit` takes 19.2 ms with the hooks and 12.8 without.
8. `log` of all 10,000 commits takes 4 s and starts 40 Gits; `log -n 10` 32 ms.
9. **Each capture of a large session adds a whole copy of it.** 13 imports of a transcript of 29.5 MiB that grew by one line each time left a store of 190 MB, about 15 MB each. An agent's `Stop` hook captures after every answer, and the drain packs only at about 6,700 loose objects or 50 packs, so a long session can fill gigabytes first. Seen by hand; I did not run it until a `gc` came.

Items of `M7-5-hardening.md` that name M7-1:

- 55 (memory of the viewer), tried by hand with a transcript of 29.5 MiB: after four pages and four JSON answers of 31 MiB the peak was 85 MiB and 55 MiB stayed. The 1.0 to 1.5 GB of macOS do not show on Linux.
- 59 (memory of a round): one transcript of 30 MiB makes the drain need 128 MiB. Two of 40 MiB for one commit were not tried.
- 93 (`why` with many sub-agents), 117 (`export`) and 129 (`learn_all`) were not measured. The last two are not on `main`.

## How sure the numbers are

- The time after a hook is taken from outside: from the start of the hook until the ledger's ref has moved, or until the queue is empty. For a commit of an agent it ends with the link; its event stays in the queue until the agent stops, as designed.
- The transcript says that the agent's call ended two seconds after the commit. Without that the drain waits, rightly, for a later line, and the measurement would be of that second.
- Hooks are measured while `.git/rebase-merge` is there, so that the drain they start ends at once and does not run beside the next one. `post-rewrite` is called with `amend` for 1,000 pairs too, because after `rebase` a drain waits up to 10 seconds. `drain` measures a real `rebase` of 100 commits.
- The environment of a hook is `GIT_EDITOR` and `GIT_INDEX_FILE`, from Git's documentation; I did not compare it with what this Git really sets (a trial hook that printed its environment was refused by the permission system, and I left it).
- Gits that a hook starts inside a real `git commit` are not counted: Git puts its own directory first on `PATH`.
- "Without reading any transcript" is not proved here. `show` took as long and as much memory with a transcript here as without.
- "Uses no network" follows from the commands of Git that were seen, not from a trace of the system.
- Memory is what Linux reports for the program (`VmHWM`), read every half millisecond; its Gits are not in it. On macOS the column stays empty.

## Needs a decision

1. **Finding 1.** I recommend `-c pack.compression=1` on the command line of the `fast-import` that writes to the store. It costs no space where Git unpacks the pack; a write of more than 100 objects keeps its pack, which is then larger until the next `gc`. The 2.6 s that remain are still above 2 s, so the search for secrets needs work too, or the bound does.
2. **Finding 2.** Either the drain writes a link that a marker proves before it captures the transcript (a change of the protocol, so the model comes first), or REQ-NFR-004 says up to which transcript size its 1 s holds.
3. **Finding 9.** Whether the drain also packs by size (Git counts only objects). I recommend it; `git count-objects -v` gives the size of the loose objects.
4. **Findings 3 and 4.** I recommend a packet for `sync` first (read each ledger once), then one for `transcript` and `resolve`, and bounds for all of them in REQ-NFR-005.

## Not done

- A quiet run, and macOS.
- Acceptance 1 asks for two builds with the same counts. That was done with the small fixture (all three kinds, equal). The whole one was built once for each kind; `sha1` and `sha256` have equal counts.
