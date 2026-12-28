# Performance

quiet: no (the highest load average was 12.27; a quiet machine has at most 2)

Each number is the wall time of the built program, started as a process: the start of the program and of every Git that it
starts is in it. A hook is the file that `init` wrote, called as Git calls it. What happens after a hook is the time from
its start until its work is done: the ledger has the new link, or nothing is left in the queue. Runs that do not count come first, up to 20. Then there are 200 runs, or as
many as fit in the time that a measurement may take, and never fewer than three; the column `Runs` says how many. With
fewer than 20 the 95th percentile is the slowest run. A bound is kept when the 95th percentile is below it. `Git` is the
number of processes of Git that the program itself starts in one run, and `Memory` is the most that the program had in
memory at once, without its Gits; both come from one more run that does not count.

## The machine

| What | Value |
| --- | --- |
| system | Linux 6.18.44-fc-v5796 x86_64 |
| processor | 4 cores, Intel(R) Xeon(R) Processor @ 2.10GHz |
| file system | ext4 |
| Git | git version 2.56.1 |
| the other Git of the dev shell | git version 2.34.8 |
| gitregister | gitregister 0.1.0 |
| source | ccf1698-dirty |
| load average, `hooks` in `sha1` | 3.48, 3.07 (start, end) |
| load average, `ledger` in `sha1` | 8.05, 6.31 (start, end) |
| load average, `drain` in `sha1` | 3.07, 8.05 (start, end) |
| load average, `hooks` in `sha256` | 6.68, 8.48 (start, end) |
| load average, `ledger` in `sha256` | 11.69, 4.16 (start, end) |
| load average, `drain` in `sha256` | 4.64, 12.27 (start, end) |

## The fixtures

- `sha1`: 10000 commits; 100000 links of 20000 sessions; 200 transcripts; 520 ledger commits, 20 of them merges
- `sha256`: 10000 commits; 100000 links of 20000 sessions; 200 transcripts; 520 ledger commits, 20 of them merges
- `absent`: 1 commits; 100000 links of 20000 sessions; 0 transcripts; 1 ledger commits, 0 of them merges

## What the requirements name, `sha1`

| Requirement | Measurement | Bound | p95 | Median | Max | Runs | Git | Result |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-commit, a person` | 20.0 ms | 6.9 ms | 4.5 ms | 8.1 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-commit, an agent` | 20.0 ms | 6.3 ms | 4.5 ms | 8.9 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-rewrite, 1 pair` | 20.0 ms | 14.6 ms | 9.6 ms | 33.2 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-rewrite, 1 pair, an agent` | 20.0 ms | 11.9 ms | 8.8 ms | 14.3 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-rewrite, 1,000 pairs` | 20.0 ms | 12.7 ms | 9.6 ms | 19.9 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `pre-push` | 20.0 ms | 5.1 ms | 3.5 ms | 6.8 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `pre-push, an agent` | 20.0 ms | 5.9 ms | 3.9 ms | 8.0 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `prepare-commit-msg, a person` | 20.0 ms | 2.7 ms | 2.1 ms | 4.1 ms | 200 | 0 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `prepare-commit-msg, an agent, the trailer is on` | 20.0 ms | 6.2 ms | 5.2 ms | 11.4 ms | 200 | 2 | met |
| REQ-NFR-004: Processing a commit afterwards takes under 1 s | `a commit of an agent, its session has 1 MiB` | 1000 ms | 255 ms | 238 ms | 263 ms | 55 | 19 | met |
| REQ-NFR-004: Processing a commit afterwards takes under 1 s | `a commit of an agent, its session has 30 MiB` | 1000 ms | 5309 ms | 4548 ms | 5309 ms | 3 | 19 | **missed** |
| REQ-NFR-004: Processing a commit afterwards takes under 1 s | `a commit of a person` | 1000 ms | 52.7 ms | 44.9 ms | 62.7 ms | 200 | 10 | met |
| REQ-NFR-004: Capturing a 30 MiB transcript takes under 2 s | `an answer in a session of 30 MiB, captured` | 2000 ms | 4260 ms | 4141 ms | 4260 ms | 5 | 14 | **missed** |
| REQ-NFR-004: Capturing a 30 MiB transcript takes under 2 s | `import of a transcript of 30 MiB that has grown` | 2000 ms | 3924 ms | 3819 ms | 3924 ms | 6 | 11 | **missed** |
| REQ-NFR-005: `show` for one commit answers in under 100 ms | `show <commit>` | 100 ms | 17.4 ms | 15.8 ms | 28.4 ms | 200 | 8 | met |
| REQ-NFR-005: `show` for one commit answers in under 100 ms | `show <commit>, a transcript is here` | 100 ms | 18.4 ms | 16.3 ms | 21.7 ms | 200 | 8 | met |
| REQ-NFR-005: Recording a link takes under 100 ms | `link <commit> <session>` | 100 ms | 40.2 ms | 34.3 ms | 44.8 ms | 200 | 10 | met |
| REQ-NFR-005: Verifying 100 new ledger commits takes under 1 s | `verify, 100 new ledger commits` | 1000 ms | 100.0 ms | 80.2 ms | 121 ms | 200 | 9 | met |
| REQ-NFR-005: A full `verify` takes under 60 s | `verify --full` | 60000 ms | 4723 ms | 4542 ms | 4723 ms | 5 | 8 | met |

## What else was measured, `sha1`

| Measurement | p95 | Median | Max | Runs | Git |
| --- | --- | --- | --- | --- | --- |
| `the program alone: post-commit` | 3.7 ms | 2.9 ms | 4.8 ms | 200 | 1 |
| `the program alone: post-rewrite, 1 pair` | 3.3 ms | 2.8 ms | 3.7 ms | 200 | 1 |
| `gitregister --version` | 1.2 ms | 0.9 ms | 1.7 ms | 200 | 0 |
| `git rev-parse HEAD` | 1.6 ms | 1.4 ms | 1.9 ms | 200 | 1 |
| `Claude Code: Stop` | 5.1 ms | 4.4 ms | 5.8 ms | 200 | 1 |
| `git commit, without the hooks` | 14.6 ms | 12.8 ms | 18.3 ms | 200 | 1 |
| `git commit, with the hooks` | 20.8 ms | 19.2 ms | 23.2 ms | 200 | 1 |
| `sessions <range of 10>` | 29.5 ms | 26.1 ms | 33.2 ms | 200 | 9 |
| `sessions` | 3255 ms | 2359 ms | 3255 ms | 8 | 6 |
| `log -n 10` | 104 ms | 31.7 ms | 108 ms | 200 | 10 |
| `log` | 4322 ms | 3957 ms | 4322 ms | 6 | 40 |
| `transcript, 1 MiB` | 2862 ms | 2683 ms | 2862 ms | 8 | 7 |
| `status` | 273 ms | 236 ms | 282 ms | 84 | 7 |
| `doctor` | 104 ms | 27.6 ms | 113 ms | 200 | 11 |
| `sync, one new link, the remote is on this disk` | 12900 ms | 11831 ms | 12900 ms | 3 | 42 |
| `resolve <commit>` | 3157 ms | 2929 ms | 3157 ms | 7 | 11 |
| `verify, nothing new` | 38.2 ms | 22.4 ms | 45.8 ms | 200 | 8 |
| `resolve HEAD, the linked commits are absent` | 4921 ms | 4805 ms | 4921 ms | 5 | 10 |
| `sessions, the linked commits are absent` | 2880 ms | 2613 ms | 2880 ms | 8 | 6 |
| `an agent commits and stops, its session has 1 MiB` | 374 ms | 293 ms | 493 ms | 55 | 24 |
| `an answer in a session of 1 MiB, captured` | 324 ms | 231 ms | 340 ms | 80 | 14 |
| `redact, a transcript of 30 MiB` | 1398 ms | 1297 ms | 1398 ms | 16 | 3 |
| `a session of 30 MiB that did not change` | 34.6 ms | 21.2 ms | 134 ms | 200 | 7 |
| `a rebase of 100 commits with 10 links each` | 244 ms | 212 ms | 245 ms | 34 | 14 |

## What Git was asked for, and memory, `sha1`

| Measurement | Memory | Processes of Git in one run |
| --- | --- | --- |
| `post-commit, a person` | - | rev-parse |
| `post-commit, an agent` | - | rev-parse |
| `post-rewrite, 1 pair` | - | rev-parse |
| `post-rewrite, 1 pair, an agent` | - | rev-parse |
| `post-rewrite, 1,000 pairs` | - | rev-parse |
| `pre-push` | - | rev-parse |
| `pre-push, an agent` | - | rev-parse |
| `prepare-commit-msg, a person` | - |  |
| `prepare-commit-msg, an agent, the trailer is on` | - | config, rev-parse |
| `the program alone: post-commit` | - | rev-parse |
| `the program alone: post-rewrite, 1 pair` | - | rev-parse |
| `gitregister --version` | - |  |
| `git rev-parse HEAD` | - | rev-parse |
| `Claude Code: Stop` | - | rev-parse |
| `git commit, without the hooks` | - | commit |
| `git commit, with the hooks` | - | commit |
| `show <commit>` | 6 MiB | 2 cat-file, 2 for-each-ref, ls-tree, rev-list, rev-parse, version |
| `show <commit>, a transcript is here` | 6 MiB | 2 cat-file, 2 for-each-ref, ls-tree, rev-list, rev-parse, version |
| `link <commit> <session>` | 5 MiB | 2 cat-file, diff-tree, fast-import, 2 for-each-ref, rev-list, rev-parse, update-ref, version |
| `sessions <range of 10>` | 6 MiB | 2 cat-file, 2 for-each-ref, rev-list, 3 rev-parse, version |
| `sessions` | 216 MiB | cat-file, 2 for-each-ref, ls-tree, rev-parse, version |
| `log -n 10` | 6 MiB | 3 cat-file, for-each-ref, 2 rev-list, 3 rev-parse, version |
| `log` | 37 MiB | 12 cat-file, 10 for-each-ref, 14 rev-list, 3 rev-parse, version |
| `transcript, 1 MiB` | 216 MiB | cat-file, 2 for-each-ref, 2 ls-tree, rev-parse, version |
| `status` | 35 MiB | cat-file, 3 for-each-ref, ls-tree, rev-parse, version |
| `doctor` | 5 MiB | cat-file, 2 config, 3 for-each-ref, hook, 2 rev-parse, 2 version |
| `sync, one new link, the remote is on this disk` | 935 MiB | 4 cat-file, 9 config, diff-tree, fast-import, 11 for-each-ref, ls-remote, 5 ls-tree, push, 4 rev-list, 2 rev-parse, 2 update-ref, version |
| `resolve <commit>` | 217 MiB | 3 cat-file, config, diff-tree, for-each-ref, ls-tree, rev-list, 2 rev-parse, version |
| `verify, 100 new ledger commits` | 6 MiB | cat-file, diff-tree, 3 for-each-ref, 2 rev-list, rev-parse, version |
| `verify, nothing new` | 4 MiB | cat-file, 3 for-each-ref, 2 rev-list, rev-parse, version |
| `verify --full` | 129 MiB | cat-file, diff-tree, 3 for-each-ref, rev-list, rev-parse, version |
| `resolve HEAD, the linked commits are absent` | 214 MiB | 2 cat-file, config, diff-tree, for-each-ref, ls-tree, rev-list, 2 rev-parse, version |
| `sessions, the linked commits are absent` | 213 MiB | cat-file, 2 for-each-ref, ls-tree, rev-parse, version |
| `a commit of an agent, its session has 1 MiB` | 12 MiB | 3 cat-file, config, 3 diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, 2 rev-list, rev-parse, update-ref, version |
| `a commit of an agent, its session has 30 MiB` | 128 MiB | 3 cat-file, config, 3 diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, 2 rev-list, rev-parse, update-ref, version |
| `an agent commits and stops, its session has 1 MiB` | 13 MiB | 4 cat-file, 2 config, 3 diff-tree, fast-import, 5 for-each-ref, gc, ls-tree, 2 rev-list, 2 rev-parse, update-ref, 2 version |
| `a commit of a person` | 8 MiB | 3 cat-file, config, diff-tree, 2 for-each-ref, rev-list, rev-parse, version |
| `an answer in a session of 1 MiB, captured` | 12 MiB | 2 cat-file, config, diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, rev-parse, update-ref, version |
| `an answer in a session of 30 MiB, captured` | 127 MiB | 2 cat-file, config, diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, rev-parse, update-ref, version |
| `import of a transcript of 30 MiB that has grown` | 126 MiB | cat-file, config, diff-tree, fast-import, 3 for-each-ref, ls-tree, rev-parse, update-ref, version |
| `redact, a transcript of 30 MiB` | 64 MiB | config, rev-parse, version |
| `a session of 30 MiB that did not change` | 6 MiB | 2 cat-file, config, 2 for-each-ref, rev-parse, version |
| `a rebase of 100 commits with 10 links each` | 11 MiB | 3 cat-file, config, diff-tree, fast-import, 3 for-each-ref, gc, rev-list, rev-parse, update-ref, version |

## What the requirements name, `sha256`

| Requirement | Measurement | Bound | p95 | Median | Max | Runs | Git | Result |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-commit, a person` | 20.0 ms | 6.2 ms | 4.2 ms | 10.6 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-commit, an agent` | 20.0 ms | 6.1 ms | 4.2 ms | 8.1 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-rewrite, 1 pair` | 20.0 ms | 11.3 ms | 8.8 ms | 12.9 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-rewrite, 1 pair, an agent` | 20.0 ms | 11.8 ms | 9.2 ms | 15.2 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `post-rewrite, 1,000 pairs` | 20.0 ms | 14.0 ms | 10.9 ms | 18.2 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `pre-push` | 20.0 ms | 5.4 ms | 3.7 ms | 7.6 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `pre-push, an agent` | 20.0 ms | 6.2 ms | 3.8 ms | 7.9 ms | 200 | 1 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `prepare-commit-msg, a person` | 20.0 ms | 2.8 ms | 1.8 ms | 4.3 ms | 200 | 0 | met |
| REQ-NFR-004: Each Git hook returns within 20 ms | `prepare-commit-msg, an agent, the trailer is on` | 20.0 ms | 7.4 ms | 5.6 ms | 12.5 ms | 200 | 2 | met |
| REQ-NFR-004: Processing a commit afterwards takes under 1 s | `a commit of an agent, its session has 1 MiB` | 1000 ms | 315 ms | 287 ms | 341 ms | 45 | 19 | met |
| REQ-NFR-004: Processing a commit afterwards takes under 1 s | `a commit of an agent, its session has 30 MiB` | 1000 ms | 5089 ms | 4687 ms | 5089 ms | 3 | 19 | **missed** |
| REQ-NFR-004: Processing a commit afterwards takes under 1 s | `a commit of a person` | 1000 ms | 57.7 ms | 44.6 ms | 123 ms | 200 | 10 | met |
| REQ-NFR-004: Capturing a 30 MiB transcript takes under 2 s | `an answer in a session of 30 MiB, captured` | 2000 ms | 4709 ms | 4581 ms | 4709 ms | 5 | 14 | **missed** |
| REQ-NFR-004: Capturing a 30 MiB transcript takes under 2 s | `import of a transcript of 30 MiB that has grown` | 2000 ms | 4752 ms | 4590 ms | 4752 ms | 5 | 11 | **missed** |
| REQ-NFR-005: `show` for one commit answers in under 100 ms | `show <commit>` | 100 ms | 25.5 ms | 20.7 ms | 37.1 ms | 200 | 8 | met |
| REQ-NFR-005: `show` for one commit answers in under 100 ms | `show <commit>, a transcript is here` | 100 ms | 29.0 ms | 22.8 ms | 72.3 ms | 200 | 8 | met |
| REQ-NFR-005: Recording a link takes under 100 ms | `link <commit> <session>` | 100 ms | 63.8 ms | 48.6 ms | 74.2 ms | 200 | 10 | met |
| REQ-NFR-005: Verifying 100 new ledger commits takes under 1 s | `verify, 100 new ledger commits` | 1000 ms | 87.5 ms | 73.9 ms | 96.6 ms | 200 | 9 | met |
| REQ-NFR-005: A full `verify` takes under 60 s | `verify --full` | 60000 ms | 5610 ms | 4756 ms | 5610 ms | 4 | 8 | met |

## What else was measured, `sha256`

| Measurement | p95 | Median | Max | Runs | Git |
| --- | --- | --- | --- | --- | --- |
| `the program alone: post-commit` | 5.5 ms | 3.4 ms | 9.7 ms | 200 | 1 |
| `the program alone: post-rewrite, 1 pair` | 5.1 ms | 3.3 ms | 8.8 ms | 200 | 1 |
| `gitregister --version` | 1.7 ms | 0.9 ms | 2.3 ms | 200 | 0 |
| `git rev-parse HEAD` | 2.7 ms | 1.4 ms | 4.8 ms | 200 | 1 |
| `Claude Code: Stop` | 8.8 ms | 6.5 ms | 15.0 ms | 200 | 1 |
| `git commit, without the hooks` | 24.9 ms | 19.9 ms | 26.9 ms | 200 | 1 |
| `git commit, with the hooks` | 32.6 ms | 27.7 ms | 38.8 ms | 200 | 1 |
| `sessions <range of 10>` | 59.2 ms | 40.2 ms | 68.3 ms | 200 | 9 |
| `sessions` | 4081 ms | 2673 ms | 4081 ms | 7 | 6 |
| `log -n 10` | 109 ms | 85.0 ms | 118 ms | 200 | 10 |
| `log` | 5202 ms | 4636 ms | 5202 ms | 5 | 40 |
| `transcript, 1 MiB` | 3240 ms | 2431 ms | 3240 ms | 9 | 7 |
| `status` | 421 ms | 274 ms | 493 ms | 67 | 7 |
| `doctor` | 34.2 ms | 22.9 ms | 104 ms | 200 | 11 |
| `sync, one new link, the remote is on this disk` | 13307 ms | 13270 ms | 13307 ms | 3 | 42 |
| `resolve <commit>` | 3240 ms | 2877 ms | 3240 ms | 7 | 11 |
| `verify, nothing new` | 21.0 ms | 17.6 ms | 23.5 ms | 200 | 8 |
| `resolve HEAD, the linked commits are absent` | 5542 ms | 5501 ms | 5542 ms | 4 | 10 |
| `sessions, the linked commits are absent` | 2916 ms | 2257 ms | 2916 ms | 9 | 6 |
| `an agent commits and stops, its session has 1 MiB` | 353 ms | 315 ms | 363 ms | 52 | 24 |
| `an answer in a session of 1 MiB, captured` | 286 ms | 240 ms | 308 ms | 79 | 14 |
| `redact, a transcript of 30 MiB` | 1610 ms | 1461 ms | 1610 ms | 14 | 3 |
| `a session of 30 MiB that did not change` | 39.3 ms | 29.4 ms | 44.4 ms | 200 | 7 |
| `a rebase of 100 commits with 10 links each` | 357 ms | 325 ms | 361 ms | 38 | 14 |

## What Git was asked for, and memory, `sha256`

| Measurement | Memory | Processes of Git in one run |
| --- | --- | --- |
| `post-commit, a person` | - | rev-parse |
| `post-commit, an agent` | - | rev-parse |
| `post-rewrite, 1 pair` | - | rev-parse |
| `post-rewrite, 1 pair, an agent` | - | rev-parse |
| `post-rewrite, 1,000 pairs` | - | rev-parse |
| `pre-push` | - | rev-parse |
| `pre-push, an agent` | - | rev-parse |
| `prepare-commit-msg, a person` | - |  |
| `prepare-commit-msg, an agent, the trailer is on` | - | config, rev-parse |
| `the program alone: post-commit` | - | rev-parse |
| `the program alone: post-rewrite, 1 pair` | - | rev-parse |
| `gitregister --version` | - |  |
| `git rev-parse HEAD` | - | rev-parse |
| `Claude Code: Stop` | - | rev-parse |
| `git commit, without the hooks` | - | commit |
| `git commit, with the hooks` | - | commit |
| `show <commit>` | 6 MiB | 2 cat-file, 2 for-each-ref, ls-tree, rev-list, rev-parse, version |
| `show <commit>, a transcript is here` | 6 MiB | 2 cat-file, 2 for-each-ref, ls-tree, rev-list, rev-parse, version |
| `link <commit> <session>` | 5 MiB | 2 cat-file, diff-tree, fast-import, 2 for-each-ref, rev-list, rev-parse, update-ref, version |
| `sessions <range of 10>` | 6 MiB | 2 cat-file, 2 for-each-ref, rev-list, 3 rev-parse, version |
| `sessions` | 236 MiB | cat-file, 2 for-each-ref, ls-tree, rev-parse, version |
| `log -n 10` | 6 MiB | 3 cat-file, for-each-ref, 2 rev-list, 3 rev-parse, version |
| `log` | 40 MiB | 12 cat-file, 10 for-each-ref, 14 rev-list, 3 rev-parse, version |
| `transcript, 1 MiB` | 236 MiB | cat-file, 2 for-each-ref, 2 ls-tree, rev-parse, version |
| `status` | 43 MiB | cat-file, 3 for-each-ref, ls-tree, rev-parse, version |
| `doctor` | 5 MiB | cat-file, 2 config, 3 for-each-ref, hook, 2 rev-parse, 2 version |
| `sync, one new link, the remote is on this disk` | 1043 MiB | 4 cat-file, 9 config, diff-tree, fast-import, 11 for-each-ref, ls-remote, 5 ls-tree, push, 4 rev-list, 2 rev-parse, 2 update-ref, version |
| `resolve <commit>` | 236 MiB | 3 cat-file, config, diff-tree, for-each-ref, ls-tree, rev-list, 2 rev-parse, version |
| `verify, 100 new ledger commits` | 6 MiB | cat-file, diff-tree, 3 for-each-ref, 2 rev-list, rev-parse, version |
| `verify, nothing new` | 4 MiB | cat-file, 3 for-each-ref, 2 rev-list, rev-parse, version |
| `verify --full` | 146 MiB | cat-file, diff-tree, 3 for-each-ref, rev-list, rev-parse, version |
| `resolve HEAD, the linked commits are absent` | 216 MiB | 2 cat-file, config, diff-tree, for-each-ref, ls-tree, rev-list, 2 rev-parse, version |
| `sessions, the linked commits are absent` | 215 MiB | cat-file, 2 for-each-ref, ls-tree, rev-parse, version |
| `a commit of an agent, its session has 1 MiB` | 12 MiB | 3 cat-file, config, 3 diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, 2 rev-list, rev-parse, update-ref, version |
| `a commit of an agent, its session has 30 MiB` | 128 MiB | 3 cat-file, config, 3 diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, 2 rev-list, rev-parse, update-ref, version |
| `an agent commits and stops, its session has 1 MiB` | 12 MiB | 4 cat-file, 2 config, 3 diff-tree, fast-import, 5 for-each-ref, gc, ls-tree, 2 rev-list, 2 rev-parse, update-ref, 2 version |
| `a commit of a person` | 7 MiB | 3 cat-file, config, diff-tree, 2 for-each-ref, rev-list, rev-parse, version |
| `an answer in a session of 1 MiB, captured` | 12 MiB | 2 cat-file, config, diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, rev-parse, update-ref, version |
| `an answer in a session of 30 MiB, captured` | 127 MiB | 2 cat-file, config, diff-tree, fast-import, 4 for-each-ref, gc, ls-tree, rev-parse, update-ref, version |
| `import of a transcript of 30 MiB that has grown` | 126 MiB | cat-file, config, diff-tree, fast-import, 3 for-each-ref, ls-tree, rev-parse, update-ref, version |
| `redact, a transcript of 30 MiB` | 64 MiB | config, rev-parse, version |
| `a session of 30 MiB that did not change` | 6 MiB | 2 cat-file, config, 2 for-each-ref, rev-parse, version |
| `a rebase of 100 commits with 10 links each` | 12 MiB | 3 cat-file, config, diff-tree, fast-import, 3 for-each-ref, gc, rev-list, rev-parse, update-ref, version |

## Where the time goes when a bound is missed

### `a commit of an agent, its session has 30 MiB`, `sha1`

One run took 4451 ms while each Git was watched (this makes a run slower). Its processes of Git, some of which run at the same time or wait for the program:

```text
2.6 ms  version
2.2 ms  rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-di...
2.3 ms  config --get-regexp -z ^register\.(maxtranscriptbytes|exclude|redact\.(literal|env))$|^core\.(bare|w...
3.4 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]
2.5 ms  cat-file blob 8bf25ace605c9d7714b7fed5c8d8888cce07e665:format
2.4 ms  for-each-ref --format=%(refname) %(objectname) refs/register/sessions
2.3 ms  cat-file --batch-check
3.2 ms  rev-list --stdin --not --all
3.7 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/sessions/12/12f5f7e258c669dc6fc23cc0...
2.9 ms  ls-tree -r -z -l 11724b9a9ee4880859a740388fffa2b3180b2fc4
5.0 ms  diff-tree --stdin --always --root --diff-merges=first-parent -r --no-renames -z --format=tformat:%H ...
60.1 ms  rev-list --first-parent --stdin --max-count=100
5.1 ms  diff-tree --stdin --always --root --diff-merges=first-parent -r --no-renames -z --format=tformat:%H ...
2.9 ms  for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger refs/register/...
2624.6 ms  cat-file --batch-command --buffer
1732.0 ms  fast-import --quiet
3.8 ms  diff-tree -r -z --raw --no-renames 8bf25ace605c9d7714b7fed5c8d8888cce07e665 52c8cac3e87fbc24b807490e...
4.3 ms  update-ref --stdin
3.2 ms  gc --auto --quiet
```

### `an answer in a session of 30 MiB, captured`, `sha1`

One run took 5056 ms while each Git was watched (this makes a run slower). Its processes of Git, some of which run at the same time or wait for the program:

```text
7.4 ms  version
10.5 ms  rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-di...
5.7 ms  config --get-regexp -z ^register\.(maxtranscriptbytes|exclude|redact\.(literal|env))$|^core\.(bare|w...
5.4 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]
5.3 ms  cat-file blob bac300954f9ec69d1f95194bf80d8334155c3e84:format
5.9 ms  for-each-ref --format=%(refname) %(objectname) refs/register/sessions
3.8 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/sessions/9d/9de8dada2cfeed83461d6bd2...
7.9 ms  ls-tree -r -z -l aacf7861f196378ee8cf346ec0b5d53c297aaa4a
5.0 ms  for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger refs/register/...
2720.0 ms  cat-file --batch-command --buffer
2068.2 ms  fast-import --quiet
6.8 ms  diff-tree -r -z --raw --no-renames bac300954f9ec69d1f95194bf80d8334155c3e84 4eecdfdb3c90ac89f7214967...
15.9 ms  update-ref --stdin
8.0 ms  gc --auto --quiet
```

### `import of a transcript of 30 MiB that has grown`, `sha1`

One run took 3747 ms while each Git was watched (this makes a run slower). Its processes of Git, some of which run at the same time or wait for the program:

```text
4.0 ms  version
2.3 ms  rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-di...
3.8 ms  config --get-regexp -z ^register\.(maxtranscriptbytes|exclude|redact\.(literal|env))$|^core\.(bare|w...
2.7 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]
2.5 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/sessions/aa/aab4feaf697dae6854d84aea...
2.4 ms  ls-tree -r -z -l dc961c1dff904164702b09fd9ad08a3b54b76247
2.8 ms  for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger refs/register/...
415.1 ms  cat-file --batch-command --buffer
1618.3 ms  fast-import --quiet
3.1 ms  diff-tree -r -z --raw --no-renames 2b938806a9912edc9915020fcfd50e0421fc4863 f9ca2b7fc9879cb03c153911...
3.8 ms  update-ref --stdin
```

### `a commit of an agent, its session has 30 MiB`, `sha256`

One run took 5006 ms while each Git was watched (this makes a run slower). Its processes of Git, some of which run at the same time or wait for the program:

```text
8.1 ms  version
5.1 ms  rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-di...
4.1 ms  config --get-regexp -z ^register\.(maxtranscriptbytes|exclude|redact\.(literal|env))$|^core\.(bare|w...
4.5 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]
4.2 ms  cat-file blob 741e3ed4f0f6fbe06f47ef0f4a81b2bde5de562d51067d241be711a310ec6471:format
2.8 ms  for-each-ref --format=%(refname) %(objectname) refs/register/sessions
3.1 ms  cat-file --batch-check
3.9 ms  rev-list --stdin --not --all
4.3 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/sessions/12/12f5f7e258c669dc6fc23cc0...
3.5 ms  ls-tree -r -z -l 9c34a0a603457a69e244fe94c49d23f802210b44b10d2ab541c8ec5e44851c1d
3.8 ms  diff-tree --stdin --always --root --diff-merges=first-parent -r --no-renames -z --format=tformat:%H ...
65.7 ms  rev-list --first-parent --stdin --max-count=100
6.3 ms  diff-tree --stdin --always --root --diff-merges=first-parent -r --no-renames -z --format=tformat:%H ...
3.2 ms  for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger refs/register/...
2979.2 ms  cat-file --batch-command --buffer
1895.4 ms  fast-import --quiet
2.8 ms  diff-tree -r -z --raw --no-renames 741e3ed4f0f6fbe06f47ef0f4a81b2bde5de562d51067d241be711a310ec6471 ...
3.8 ms  update-ref --stdin
2.3 ms  gc --auto --quiet
```

### `an answer in a session of 30 MiB, captured`, `sha256`

One run took 5461 ms while each Git was watched (this makes a run slower). Its processes of Git, some of which run at the same time or wait for the program:

```text
2.8 ms  version
4.3 ms  rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-di...
6.7 ms  config --get-regexp -z ^register\.(maxtranscriptbytes|exclude|redact\.(literal|env))$|^core\.(bare|w...
3.0 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]
2.7 ms  cat-file blob 9128e34d1f1a92dc6678261929933e8fc9c654e9a157588cc6af12d73e33b3dd:format
4.5 ms  for-each-ref --format=%(refname) %(objectname) refs/register/sessions
2.9 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/sessions/9d/9de8dada2cfeed83461d6bd2...
7.7 ms  ls-tree -r -z -l 0e63e7123ec5ad0205e5e6b1a07a244a9a3a402f22c4143445ddd6282fce87c2
4.3 ms  for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger refs/register/...
3010.7 ms  cat-file --batch-command --buffer
2259.0 ms  fast-import --quiet
8.1 ms  diff-tree -r -z --raw --no-renames 9128e34d1f1a92dc6678261929933e8fc9c654e9a157588cc6af12d73e33b3dd ...
5.7 ms  update-ref --stdin
5.9 ms  gc --auto --quiet
```

### `import of a transcript of 30 MiB that has grown`, `sha256`

One run took 4931 ms while each Git was watched (this makes a run slower). Its processes of Git, some of which run at the same time or wait for the program:

```text
2.9 ms  version
3.2 ms  rev-parse --path-format=absolute --is-bare-repository --show-object-format --git-common-dir --git-di...
5.5 ms  config --get-regexp -z ^register\.(maxtranscriptbytes|exclude|redact\.(literal|env))$|^core\.(bare|w...
3.5 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/ledge[r]
5.8 ms  for-each-ref --format=%(objectname) %(objecttype) refs/register/sessions/aa/aab4feaf697dae6854d84aea...
2.9 ms  ls-tree -r -z -l ee5407822529c135c1cb2888c76675dae29fee90e2879eb02dc1fbe229c0964e
7.7 ms  for-each-ref --format=%(refname) %(objectname) refs/register/tmp refs/register/ledger refs/register/...
657.6 ms  cat-file --batch-command --buffer
2193.8 ms  fast-import --quiet
3.2 ms  diff-tree -r -z --raw --no-renames 58cca198be6467b65462d9ba2e6a21954f93b1883110ddbef77b111e101d8254 ...
4.9 ms  update-ref --stdin
```
