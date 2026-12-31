# Roadmap

Revision 2 (2026-12-22), reordered after design review 1 so that the local product and its privacy controls exist before anything is shared.

Milestones are closed in order. A milestone closes when its exit criteria hold, `scripts/gate full` and `nix flake check` are green, the codex review has no open blocking finding, and the architect has recorded the result in `docs/plan/STATUS.md`. MUST requirements block their milestone; SHOULD requirements (marked ~) are built after them and may slip with a note in STATUS.

Task packets live in `docs/plan/tasks/`. One packet is one unit of work for one implementer. The architect writes packets; implementers do not create or edit them.

| # | Milestone | Requirements | Exit criteria |
|---|---|---|---|
| M0 | Foundations (closed) | NFR-001, NFR-002, TOOL-001..003 | Workspace builds; Nix dev shell, `nix build` and `nix flake check` work; gate green |
| M1 | Data contracts | STORE-006, LEDGER-001, LEDGER-002, LINK-001, LINK-002, LINK-004, LINK-006, REDACT-001..004, NFR-007, VER-001, VER-002 | Kernel: SHA-256, canonical codec, map union, span replacement, names, limits. Core: record model and validation, tolerant JSON reader, ledger and session tree model, detectors. Every reference vector passes; property tests for K1 to K7 |
| M2 | Local product | STORE-001..005, STORE-007, LEDGER-003, LINK-003, LINK-009, CAPTURE-003, CAPTURE-005, CAPTURE-006, REDACT-005, QUERY-001, QUERY-005, QUERY-006, QUERY-009, INST-003, INST-005, INST-006, NFR-006, NFR-008 | In a real repository: create the store, `import` a generic transcript, `link`, `unlink`, `show`, `sessions`, `transcript`, `status`, `verify`, `doctor`, `repair`. The footprint, repository-kind and crash rows of the scenario matrix pass |
| M3 | Capture | CAPTURE-001, CAPTURE-002, CAPTURE-007, CAPTURE-008, CAPTURE-009, LINK-005, LINK-007, LINK-008, LINEAGE-001, INST-001, INST-002, INST-004, PRIV-004, NFR-004 | A real Claude Code session and a real Codex session end with a linked, redacted, locally stored record and no manual step. The attribution, rewrite and hook rows of the matrix pass. Hook latency measured |
| M4 | Sharing | SYNC-001..007, SYNC-009, LEDGER-004, LEDGER-005, PRIV-001, PRIV-002, PRIV-003, PRIV-005, NFR-009, ~SYNC-008 | Two clones and a bare remote: `share`, `sync --dry-run`, `sync`, `fetch`, on-demand transcripts, `purge`, `scrub`. The sharing, transport and deletion rows of the matrix pass, including an offline clone that syncs later |
| M5 | Reading history and team workflows | QUERY-002, QUERY-003, LINEAGE-002, LINEAGE-005, FORGE-003, SKILL-001..002, ~QUERY-004, ~QUERY-007, ~QUERY-008, ~LINEAGE-003, ~LINEAGE-004, ~FORGE-001, ~FORGE-002, ~FORGE-004, ~FORGE-005 | `log`, `blame`, `resolve`, `check` with the three exit codes; then the SHOULD items against fake forges |
| M6 | Viewer and more agents | ~SERVE-001..003, ~CAPTURE-004, MCP-001..003 | Viewer usable in a browser, read endpoints match the contract and agents can query the register on stdio and HTTP |
| M7 | Hardening and release | NFR-003, NFR-005 | Performance fixture and report; the host compatibility table, with live GitHub and GitLab rows once the owner provides test repositories; user documentation including the privacy and deletion limits; man pages made from the argument table and installed by the flake, so that `git register --help` works (Git opens the man page `git-register` and never starts the binary); release artifacts and install path |
| V | Verification layer (beside M2 to M7; blocks only the release) | VER-003, VER-004, VER-005 | Kani packaged in the dev shell; a harness per K-property with a stated bound, all passing; mutation testing of `kernel` and `core` with no unreviewed survivor |
| S | Stretch | ~VER-006 | Unbounded proofs of K2 and K3 |

## Order inside a milestone

1. Architect writes the packets and adds the milestone's MUST requirements to `docs/plan/required.txt` as their packets are accepted.
2. Implementer (Opus 5.6) works one packet: tests first, then code, then `scripts/gate fast`.
3. A complex change gets a second and at most a third pass by an implementer with a fresh context, from the committed checkpoint; a simple one needs proof that it is right and in scope (DECISIONS D98).
4. Architect reviews, runs the gate, commits the packet on `dev`.
5. Codex (gpt-6.3-astra) reviews the milestone diff; blocking findings become packets.
6. Architect closes the milestone after `scripts/gate full`.

The verifier (Opus 5.6, highest effort) works the V packets independently of the product milestones. The first one, V-1 (Kani in the dev shell, harnesses for K1 and K5), lands before M1 closes: `scripts/gate full` fails on a skipped model-checking step, and M1 is not closed with `GATE_ALLOW_SKIP`.

M4 starts with a spike packet in `tests/e2e` against plain Git remotes, before any sharing code depends on it: fetch into the store's object directory and push through alternates (DECISIONS D18), creating, replacing and deleting session refs with an expected old value, two clones racing, a partial clone, a linked worktree, a remote with several push URLs, Git 2.34 and the current release.

## M1 packets

| Packet | Content | Depends on |
|---|---|---|
| `M1-1-hash-codec` | kernel: `sha256`, `limits`, `canonical` (value type, encoder, strict decoder) | none |
| `M1-2-names-union-replace` | kernel: `names` (validators, ref and path builders), `union`, `redact` (the `Redacted` type, span replacement, the assembler); a depth ceiling for the canonical codec | M1-1 |
| `M1-3-json-reader` | core: tolerant JSON reader and compact writer for transcripts | none |
| `M1-4-records` | core: record model, validation and paths for Link, Void, SessionEntry, Tombstone, Manifest; the envelope for unknown formats; titles | M1-1, M1-2, M1-3 (tests read vectors with it) |
| `M1-5-detectors` | core: secret detectors, text units for JSON Lines, the redaction pipeline | M1-2, M1-3 |
| `M1-6-ledger` | core: the ledger as a value: reading a tree, which links count per pair, current snapshots and the one-entry-per-snapshot rule, merge, the append-only check, what `link`, `unlink` and an observation write. Vectors: `trees.json` (ledgers, merges in every order, refused trees, plans) | M1-4 |
| `M1-7-session-tree` | core: session trees as values: validity, what a reader uses under a ledger, merge, the commit bytes. Vectors: `trees.json` (session sections) | M1-6 |

## M2 packets

| Packet | Content | Depends on |
|---|---|---|
| `M2-1-host` | host: the `Host` trait, finding the repository, creating the store, running Git with a built environment, files, the lock, the log; a fake for the crates above | M1 |
| `M2-2-store-io` | core: plans (objects to write, refs to move, state files). host: reading a ledger (whole, or the part for some commits and sessions) and a session tree out of the store as the values of M1, writing a plan with `fast-import` and one ref transaction | M2-1 |
| `M2-3-cli` | cli: arguments, `--help`, `gitregister` and `git register`, error messages; `init` (the store; hooks come in M3), `status`, `doctor` | M2-2 |
| `M2-4-adapter-generic` | adapters: the reader interface, the generic transcript format, the facts of a session, the AgentSession v1 view | M1 (beside M2-2) |
| `M2-4-import` | core: the capture plan (redact, manifest, entry, what it replaces). cli: `import`, `redact --check` | M2-2, M2-3, M2-4-adapter-generic |
| `M2-5a-render-pages` | render: a session as Markdown and as a self-contained HTML page (ARCHITECTURE §7.6) | M2-4-adapter-generic (beside M2-3) |
| `M2-3b-cli-fixes` | the findings of the second model on M2-3 and M2-5a: `status` counts what it knows, one list of hidden characters, no write through a symbolic link, parser and exit-status rules | M2-2b, M2-4-import |
| `M2-5b-queries` | cli: `link`, `unlink`, `show`, `sessions`, `transcript` (text, Markdown, JSON, HTML), each with `--json` | M2-4-import, M2-5a |
| `M2-6-verify-repair` | `verify` (structure, history, signatures as not checked, content), with a ledger check that reports every problem and not only the first; `repair`, which also packs (D30) and removes leftovers at any age on a file system without locks, on the person's word (D31; `Store::tidy` from M2-2b) | M2-5 |
| `M2-2b-store-hardening` | The findings of the second-model review of M2-2 (D31): Git writers hold the lock, every ref a plan depends on is in its transaction, leftovers do not depend on the next plan, age decides without locks, 511 snapshots per session at most. Host: `remove_dir`, the store created with the `files` ref format on every Git that has the option, code commands refuse `--textconv`, `--ext-diff` and `--filters` | M2-3 (both change `crates/host`) |
| `M2-2c-store-review` | The findings of the second-model review of M2-2b (D35): without locks no fixed-name lock file is removed by a writer, a failed lock is a failed write, ref listings are read as bytes, the snapshot count before the content, the atomic-write test | M2-2b |
| `M2-7-e2e` | acceptance tester: the footprint, repository and crash rows of the scenario matrix, written from the specification alone | M2-3 onwards, beside the others |
| `M2-5c-host-reads` | host, cli: the reads of a query in few Git processes | M2-6 |
| `M2-8-prompt-in-manifest` | core, adapters, cli: the start of the first prompt in the manifest (D40, FORMATS 4), so that `show` opens no transcript; the format text and vectors come with the packet | M2-5e |
| `M3-9-parent-shown` | core, render, cli: outputs say which session started which (REQ-CAPTURE-010, FORMATS 8) | M2-5e |

## M3 packets

| Packet | Content | Depends on |
|---|---|---|
| `M3-0-parent` | core, adapters: the optional `parent` of a session (DECISIONS D32), the root of a session as a function of a ledger; vectors `families.json` | M2-4-import |
| `M3-1-link-decision` | core: which sessions a commit is linked to, on what evidence, and for each other session why not (ARCHITECTURE §5.2) | M1 |
| `M3-2-adapter-claude` | adapters: Claude Code session files, sub-agent files included; a counting run over real files | M3-0 |
| `M3-3-adapter-codex` | adapters: Codex rollout files, in the pattern M3-2 sets | M3-2 |
| `M3-4-events-hooks` | host, cli: the event files, the `hook` entry points for Git (`post-commit`, `post-rewrite`, `pre-push`, `prepare-commit-msg`) and for the agents, inside the 20 ms budget; fail open | M2-3b |
| `M3-5a-drain-plan` | core: every decision of the drain as functions of values (the queue, the session state, the facts kept for linking, which commit events wait, are decided again or are settled, failures); the state files `session-state`, `facts`, `tried` | M3-1, M3-2, M3-4 part a |
| `M3-5b-drain-sessions` | cli, host: the command `drain` (the detached one that hooks start): the lock, the rounds of `core::drain` for `session` events, capture with the files of sub-sessions, state, in the three steps of §5.1; `Store::tidy` and packing (D30, D31). `commit` and `rewrite` events stay in the queue | M3-5a, M2-2c, M2-3c |
| `M3-5c-drain-commits` | cli, host: `drain` for `commit` events: the candidates, the file a marker names, what Git is asked about a commit, the links; decided again while a transcript is behind; every command that reads drains first; what `status` shows of the queue | M3-5b, M2-5b |
| `M3-6-install` | core, cli: `init` installs and `uninstall` removes the Git hooks (own files, hooks in the configuration, or lines in existing scripts: D34) and the agents' hook settings, as text edits that keep every other byte; `pause`, `resume`, `private`, `allow`. Part a (the pure texts and edits) depends on nothing | M3-4, M2-5b |
| `M3-6c-install-review` | core, cli, host: the review findings on the installer (D44): `uninstall --shared-hooks`, hook changes under the lock, a section is ours by its command, `init` leaves working shared lines unless `--shared-hooks` | M3-6 |
| `M3-6d-hand-calls` | core, cli: a call by hand is a hook's way in every hooks directory (nothing is put beside it); a text that a shell hook prints is no call | M3-6c |
| `M3-10-tool-commit-output` | core: a call whose output names the commits it made gives no `tool-commit` to another commit of the same second | M3-5d |
| `M3-11-register-stays-deleted` | host, cli: a write below the register never creates the register itself, so nothing that ran during `uninstall --delete-data` brings it back | M3-6d, M2-5c |
| `M3-12-found-session-is-news` | core, cli: a captured session is news for every commit that waits for it, whoever caused the capture (found by M3-7a; DECISIONS D55) | M3-7a |
| `M3-13-fsmonitor-off` | host: `core.fsmonitor=false` for every Git call, so that the drain's `diff-tree` neither runs the user's monitor program nor starts Git's daemon (found by M5-4) | M3-7a, M2-5c |
| `M3-14-commit-during-uninstall` | install: a `git commit` that overlaps `uninstall` does not fail ("died of signal 9", "No such file"; found by the audit of M3-11, also on the code before it) | M3-11 |
| `M3-15-unreached-commit-waits` | drain: a commit that nothing reaches waits 60 seconds for its pair before its event is dropped (an amend at once lost the session in most runs; fourth audit of M3-12, M7-5 item 17) | M3-12 |
| `M3-7-rewrites-scan` | core, cli: `post-rewrite` and the lineage of §5.4; `scan` with `--since` | M3-5 |
| `M3-8-e2e` | acceptance tester: the attribution, rewrite and hook rows of the scenario matrix; a real Claude Code session and a real Codex session, when the owner allows the run | M3-5 onwards |

## M4 packets

| Packet | Content | Depends on |
|---|---|---|
| `M4-1-sync-plan` | core: what a remote may receive as functions of values: the consent and whether it still stands, the sharing state of a session, eligibility, the selection with what is held back and why, what is written to a session ref on the remote, what a merge removes locally | M1, M3-0 |
| `M4-0-transport-spike` | acceptance tester: what plain Git does with the commands of ARCHITECTURE 5.5, as tests on Git 2.34.8 and the Git of the dev shell; its results are D45 | none |
| `M4-2a-transport` | core, host: look, fetch into the store, push from it, exactly as 5.5 and D45 say; each surprise of the spike has a test | M4-0, M2-2c |
| `M4-2d-transport-review` | core, host: the findings of the second review of the transport (D51): no push to a name that only ends like the ref, only commits of the store are pushed, `Whole` for commits only, the lock during a push in a partial clone, limits by kind of file, results read against what was asked | M4-2a |
| `M4-2b-share-fetch` | core, cli: `share` (the view, the consent, the configuration) and `fetch` (look, fetch into the store, validate against what was trusted, merge): the receiving half that `sync` calls | M4-1, M4-2a, M2-6 |
| `M4-2c-sync` | cli: `sync` with `--dry-run`, `--accept` and `--restore`: selection, the published ledger commit, the session refs, the retry when the remote moved, the second try and the remembered refusal | M4-2b |
| `M4-3-signing` | core, host, cli: the published commit signed by the user's Git under gitregister's name (D47), a commit that cannot be signed is not published, and the `signatures` result of `verify` | M4-2c |
| `M4-9-signed-from` | core, host, cli: `register.<remote>.signedFrom`, the commit up to which `verify` asks for no signature (REQ-LEDGER-006) | M4-3 |
| `M4-4a-purge` | core, cli, host: `purge` (D48): tombstone, the session out of the store with its objects, on each remote the tombstone and the deletion of the ref, what is not finished kept in `purging/` and finished by `sync` | M4-2c |
| `M4-4b-scrub` | core, cli: `scrub`: each current snapshot redacted again, replaced here and on the remotes, sent only where sending is allowed | M4-4a |
| `M4-5a-on-demand` | core, cli, host: `transcript --fetch` (D49): one session from a remote, checked, kept under the remote's name, read from there and never sent on; shallow and partial clones (REQ-NFR-009) | M4-2c |
| `M4-5b-auto-status` | cli: `sync --after-push` started by `pre-push` (never asks, never repeats a remembered failure), and what `status` and `doctor` say about remotes | M4-2c, M4-3, M4-4a |
| `M4-6a-e2e-sharing` | acceptance tester: the sharing and transport rows of the scenario matrix with two clones and bare remotes, written from the specification before the commands exist; the list of what the specification did not decide | the specification |
| `M4-6b-e2e-deletion` | acceptance tester: the deletion row (`purge`, `scrub`, an offline clone), `transcript --fetch`, signing, the automatic sync | M4-6a |

## M5 packets

The MUST items first (DECISIONS D52), then the SHOULD items (DECISIONS D53).

| Packet | Content | Depends on |
|---|---|---|
| `M5-1-reading-core` | core: reading a message for named sessions and agent marks, named sessions of a commit, what `resolve` records, the verdicts of `check`, all as functions of values | none |
| `M5-2-log-named` | cli, render: `log` written in pieces with its filters; `named` in `show` and `log` | M5-1 |
| `M5-3-blame` | core, cli, host: `blame` over Git's `blame --porcelain`, nothing written | M5-2 |
| `M5-4-resolve` | cli, host: `resolve` (named, candidates by patch ID, `--from`), `--write` as one transaction | M5-2 |
| `M5-11-message-memory` | cli, host: what is kept of a commit's message has a bound (subject 4,096 bytes, 64 co-author values), and the messages of many commits are never held at once (re-audit of M5-3: 731 MB for 40 commits) | M5-2 |
| `M5-5-check` | cli: `check` with `linked`, `transcripts`, `signed` and the three statuses | M5-2, M4-3, M4-5a |
| `M5-6-e2e-reading` | acceptance tester: these commands from the specification, and what it leaves open | M4-6b (the tester's time) |
| `M5-7-why` | core, cli: the matcher of writing calls, the block rule, `why` with its three answers | M5-3 |
| `M5-8-stats-export` | core, cli: `stats`; the patch reader and `export --format agent-trace` (FORMATS 9) | M5-7 |
| `M5-9-forge-sync` | core, host, cli: which forge, `gh`/`glab`/`curl` with the token on standard input, `forge sync` against stand-in programs | M5-4 |
| `M5-10a-forge-comment` | render, cli: `forge comment` (one comment, no transcript text); starts from the model `comment`. Split from the pipeline files on 2026-12-26 so that it does not wait for `check` | M5-9 |
| `M5-10b-forge-ci` | the two pipeline files and their test | M5-10a, M5-5 |
| `M5-12-skills` | Embed, load and install user skills for history and setup. Model publication before changing the CLI. | M5-7, M4-5a |
