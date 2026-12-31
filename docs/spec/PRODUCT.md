# gitregister: product specification

Status: v1 scope, revision 2 (2026-12-22, after design review 1). This file is the scope contract. Only the architect (the orchestrating session) edits it. Implementers who think a requirement is wrong or missing say so in their task report and do not change it.

## 1. What it is

gitregister keeps a record of what AI coding agents did, next to the code they changed. It stores agent session transcripts and links them to the commits they produced, so a reviewer who sees a diff can also see the prompts, tool calls and decisions behind it.

It is an improved, forge-independent take on GitLab's GitRegister (see `docs/research/gitlab-gitregister.md`). GitLab's design is a server with Postgres and an object store that only works with GitLab, only for humans, and only online. Ours keeps the record in Git: locally in a private store inside the repository's `.git` directory, and on any Git remote under `refs/register/*` once the user chooses to share it. It works the same with a local repository, GitHub or GitLab, with no server to run.

One sentence for the README: "`git log` tells you what changed; `git register` tells you which agent session changed it, and why."

Three promises shape every requirement below:

1. **Private until shared.** Recording is automatic. Sending anything anywhere is a decision the user makes per remote, after seeing exactly what would go.
2. **Never in the way.** Hooks do a constant, tiny amount of work and cannot break a commit or a push. Failures are visible later and can be repaired.
3. **Honest evidence.** A link says why it exists. A check says what it established and what it could not check. Nothing is reported as verified when it was not.

## 2. Users and their jobs

| User | Job |
|---|---|
| Developer using agents | Have sessions recorded and linked with no extra steps; never leak a secret or private work by doing so; see what is recorded and what would be shared |
| Reviewer | From a commit, a pull/merge request or a line of code, open the session that produced it |
| Maintainer / auditor | Check that the shared record is intact; enforce a policy in CI; know what the policy does not prove |
| Agent | Read earlier sessions for a file or commit to recover intent before changing code |

## 3. Requirements

Every requirement has an ID and a level. **MUST** requirements block the release of the milestone that `docs/plan/ROADMAP.md` assigns them to. **SHOULD** requirements are built after the MUSTs of their milestone and may slip to a later one with a note in `docs/plan/STATUS.md`. Tests name the IDs they cover and `scripts/qa/req-trace.sh` reports coverage.

### Storage (STORE)

- **REQ-STORE-001** (MUST) On the user's machine, all register data lives in one private Git repository inside the code repository's Git directory (`<git common dir>/register/store.git`, "the store") plus small state files beside it. The code repository itself gets no register refs, objects, branches or notes. No server, database or object store is needed.
- **REQ-STORE-002** (MUST) On a remote, shared data is Git objects under `refs/register/`: one ledger ref (links and the session index) and one ref per shared session. Fetching the ledger never requires fetching a transcript.
- **REQ-STORE-003** (MUST) Works when the code repository uses SHA-1 or SHA-256 object names, in linked worktrees (which share one store), and in bare repositories (queries, `verify`, `check`, `sync`).
- **REQ-STORE-004** (MUST) gitregister never writes to the working tree, the index, `HEAD` or any ref of the code repository, and never changes a commit the user made. The one exception is the opt-in commit message trailer (REQ-LINK-005).
- **REQ-STORE-005** (MUST) A transcript whose source file, or whose redacted form, is larger than `register.maxTranscriptBytes` (default 128 MiB; GitRegister's limit of 32 MiB is too small for today's sessions: of 90 main session files of Claude Code on the first machine looked at, 6 were larger, the largest 78 MiB) is refused whole with a clear message. Nothing partial is stored.
- **REQ-STORE-006** (MUST) Every ledger record is stored in the canonical encoding of `docs/spec/FORMATS.md` at a path that ends in the SHA-256 of its bytes, so two writers that record the same fact produce the same object at the same path.
- **REQ-STORE-007** (MUST) Local writes are crash-safe and safe under concurrency: after an interruption at any point, the next run completes or repeats the work with no lost and no duplicated record, and two hooks that run at the same time do not lose each other's records.

### Ledger (LEDGER)

- **REQ-LEDGER-001** (MUST) The ledger only grows. No command changes or removes a record. Corrections are new records: a void for a mistaken link (REQ-LINK-009), a tombstone for a purged session (REQ-PRIV-002).
- **REQ-LEDGER-002** (MUST) Two ledgers always merge without conflict, and the result does not depend on the order or number of merges (commutative, associative, idempotent). The merge is the union of their records.
- **REQ-LEDGER-003** (MUST) `git register verify` reports four results separately, each as *pass*, *fail* or *not checked* with the reason: **structure** (every record is canonical, valid for its type and at the path of its hash), **history** (every ledger commit only adds records to its parents', and each remote's ledger descends from the last one accepted from that remote), **signatures** (when signing is required: each published ledger commit carries a good signature from an accepted signer), **content** (each transcript that is present matches the snapshot its ledger entry names). Any *fail* gives a non-zero exit and names each problem. *Not checked* is never shown as *pass*.
- **REQ-LEDGER-004** (MUST) Ledger commits that gitregister publishes to a remote are signed when `register.sign` is true or the user's Git configuration signs commits, using Git's own signing (GPG, SSH or X.509). Hooks never sign.
- **REQ-LEDGER-005** (MUST) A remote's ledger that does not descend from the last ledger accepted from that remote, or that is gone, is not merged and not treated as empty. It is reported as replaced or missing history until the user accepts it explicitly (`git register sync --accept <remote>`) or joins it with what that remote last had (`git register sync --restore <remote>`).
- **REQ-LEDGER-006** (MUST) A user can say from where on the ledger of a remote has to be signed: `register.<remote>.signedFrom` names a commit of that ledger, and `verify` then asks for no signature on that commit and on those before it, and says how many it left out. Only the repository's own configuration can say so. A value that names no commit of that ledger leaves the signatures not checked, with status 2. Nothing in a ledger can set it, and it changes nothing about what is signed when gitregister publishes.

### Links (LINK)

- **REQ-LINK-001** (MUST) A link joins one commit and one session. Sessions and commits are many-to-many.
- **REQ-LINK-002** (MUST) A session is named by a session key `<provider>:<native id>` (for example `claude-code:5f0c…`). This is the same shape as GitRegister's `client_ref`.
- **REQ-LINK-003** (MUST) A link can exist without a stored transcript, as in GitRegister. Queries say whether the transcript is local, on a named remote, never captured, or purged.
- **REQ-LINK-004** (MUST) Recording a link that is already recorded with the same evidence is a no-op that succeeds. (GitRegister answers 409; for a command-line tool a repeat is not an error.) The same link observed again with different evidence is kept as a second observation, and queries show one link with the evidence of all its observations.
- **REQ-LINK-005** (MUST) When `register.trailer` is true (default false), a commit made by an agent's own process gets the trailer `Agent-Session: <session key>` through the `prepare-commit-msg` hook. Existing commits are never rewritten, and commits that are not the agent's get no trailer.
- **REQ-LINK-006** (MUST) Each link records why it exists: its `kind` (`agent`, `assisted`, `rewritten`, `derived`, `manual`) and its evidence (the agent's marker in the committing process, the commit command found in the session's transcript, the number of committed files the session edited, the trailer, or the commit it was copied from). GitRegister's links are "authenticated, not validated"; ours carry their evidence so a reader can judge them.
- **REQ-LINK-007** (MUST) A commit is linked only on evidence, as the kinds and evidence tags of `docs/spec/FORMATS.md` define it. It is never linked because an agent session is merely open in the same repository, is running a command that is not a Git command while someone else commits, works in another worktree, or edited a file of the same relative path in another worktree. This holds for the commit hook, for session end and for a later scan. Each kind says what its evidence establishes and no more: `assisted` states that a session edited some of the commit's files, and how many, not who wrote the commit.
- **REQ-LINK-008** (MUST) The link decision is one pure function used at commit time, at session end and by the scan. Its evidence is scoped to the repository, the worktree and the session, so two sessions that run at the same time are told apart.
- **REQ-LINK-009** (MUST) `git register link <commit> <session>` records a `manual` link. `git register unlink <commit> <session>` records a void, which withdraws every link between the two that gitregister observes, now or later; queries hide voided links unless asked for them. A person can correct an `unlink` with `link`, and that link can be withdrawn again, any number of times. When two clones disagree without knowing of each other, the withdrawal stands until someone links again. (A withdrawal is identified by its pair and its second: two made in the same second are one, and a link that corrects it corrects both.)

### Capture (CAPTURE)

- **REQ-CAPTURE-001** (MUST) Claude Code sessions are captured automatically after `git register init`, with no user action.
- **REQ-CAPTURE-002** (MUST) Codex CLI sessions are captured automatically in the same way.
- **REQ-CAPTURE-003** (MUST) `git register import <file> --provider <name>` records a transcript file in a supported native format or in the documented generic format (`docs/spec/FORMATS.md`), so other agents can be supported without a release. An unsupported file is refused with an explanation.
- **REQ-CAPTURE-004** (SHOULD) Antigravity sessions (the program that replaced Gemini CLI) are captured automatically in the same way. Sessions of agents whose transcripts gitregister cannot read as they are written (Cursor and Grok Build, OpenCode) are recorded through the generic format of REQ-CAPTURE-003; the documentation says how. A hook that gitregister wrote for one agent records nothing when another program runs it (DECISIONS D60).
- **REQ-CAPTURE-005** (MUST) Capture is incremental and idempotent: capturing a session again after it grew stores a new snapshot that replaces the earlier one; capturing it unchanged stores nothing. Two different captures of one session made on different machines are both kept, and queries say that the session has diverged.
- **REQ-CAPTURE-006** (MUST) Any stored session can be read as a record with the fields of GitLab's AgentSession contract v1 (provider, model, client, times, metrics, and a transcript of `prompt`, `tool` and `response` entries), so viewers need only one format.
- **REQ-CAPTURE-007** (MUST) `git register scan` finds sessions that the hooks missed by reading the agents' transcript folders for sessions that worked in this repository. Sessions that began before `git register init` are captured only when the user asks (`--since`). A session that also worked outside this repository is captured but marked as mixed and is not shared automatically.
- **REQ-CAPTURE-008** (MUST) Capture and hooks fail open: an error is logged and shown by `git register status`, and the user's commit, push or agent session continues. `register.strict` makes `scan`, `sync` and `check` fail on errors, for CI. A hook never fails a commit.
- **REQ-CAPTURE-009** (MUST) A hook only records a small event and returns. Reading transcripts, deciding links and writing Git objects happen afterwards, outside the user's command, and again before any query, so results are current.
- **REQ-CAPTURE-010** (MUST) A session that an agent starts from inside another session (a sub-agent) is captured as a session of its own, which names the session that started it. Its edits and commands are evidence for its own links, and every output that shows one of the two shows that they belong together. Without this, the work that sub-agents do, which in an orchestrated session is nearly all of it, would be in no record.

### Redaction (REDACT)

- **REQ-REDACT-001** (MUST) Every transcript is redacted before it is written to any Git object, the local store included. The code that writes transcript bytes accepts only a redacted value (a type barrier).
- **REQ-REDACT-002** (MUST) Redaction replaces each detected secret with `[REDACTED:<kind>]`. Detected kinds, at least: GitHub tokens (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`), GitLab tokens (`glpat-`, `gldt-`, `glrt-`, `glcbt-`, `glptt-`, `glft-`, `glsoat-`), Anthropic and OpenAI keys (`sk-ant-`, `sk-proj-`, `sk-`), AWS access key IDs (`AKIA`, `ASIA`) and the secret key that follows one, Slack tokens (`xox?-`), Stripe live keys, Google API keys (`AIza`), PEM private key blocks, JSON Web Tokens, `Authorization:` header values, passwords in URLs (`scheme://user:pass@`), and values assigned to names that end in `TOKEN`, `SECRET`, `PASSWORD`, `PASSWD`, `API_KEY` or `PRIVATE_KEY`. Each kind has a written grammar (`docs/spec/DETECTORS.md`) and fixtures of strings that must and must not match.
- **REQ-REDACT-003** (MUST) Users can add literal strings and environment variable names whose values must be redacted (`register.redact.literal`, `register.redact.env`). A literal shorter than 4 bytes, or one that occurs inside a redaction marker, is refused when configuration is read.
- **REQ-REDACT-004** (MUST) Redaction never panics, does bounded work per input byte, merges overlapping detections into one marker, and gives the same result when applied twice. In plain text it leaves every byte outside the detected spans unchanged, except that bytes that are not valid UTF-8 become U+FFFD. In a JSON transcript it keeps every line valid JSON with the same structure, key order, numbers and string contents outside the detected spans; spacing and the spelling of escapes may change. Everything it stores can be read back within the reader's limits.
- **REQ-REDACT-005** (MUST) `git register redact --check <file>` reports what would be redacted (kind, line, length; never the secret) without storing anything.

### Sharing and transport (SYNC)

- **REQ-SYNC-001** (MUST) Nothing is sent to a remote until the user enables sharing for that remote with `git register share <remote>`. The command shows every URL the remote name resolves to for fetch and push, what will be sent (ledger records, or ledger records and transcripts) and what is known and not known about who can read it there, and then records the choice. The default for every remote is to send nothing. If the URLs later change, nothing is sent until the user runs `share` again.
- **REQ-SYNC-002** (MUST) What is shared is chosen per remote: nothing, ledger records, or ledger records and transcripts. A remote that holds no code can take the records for another remote's commits (`register.<remote>.commits`). So a team can publish links beside the code and transcripts to a second repository with tighter access, or keep transcripts local. A transcript is only ever sent to a remote that also has its ledger entry.
- **REQ-SYNC-003** (MUST) `git register sync [<remote>]` fetches, merges and publishes for the enabled remotes. `git register sync --dry-run` sends nothing and lists exactly what would be sent: each record, each session with its size and redaction count, what is held back and why, and the destination URLs.
- **REQ-SYNC-004** (MUST) Only records about published commits are sent: links to commits reachable from the branches and tags that the remote, or the code remote it is configured to follow (`register.<remote>.commits`), advertises at the time of the sync, and the sessions those links name. Records about unpushed work stay local, and a session that has other, unpushed commits keeps its newer transcript local until they are pushed or the user allows it. Work that only another remote has (the branch of a fork) counts as unpushed for this one. Three things go wherever the commit is now: the withdrawal of a link that the remote already has, a further link of such a pair (unless its session is private), and what `sync --restore` puts back, which is what the remote had.
- **REQ-SYNC-005** (MUST) A push rejected because the remote moved is resolved by fetch, merge and retry, a bounded number of times, without user action. A push refused for lack of permission is reported once, remembered, and not retried until the user runs `sync` again.
- **REQ-SYNC-006** (MUST) Fetched data never replaces local data: each remote's state is kept apart, validated, and merged into the local ledger by gitregister. An ordinary `git fetch`, `git pull` or `git push` in the code repository neither changes nor transmits register data. `git push --mirror` transmits none either, but like any mirror push it deletes the refs on the remote that the code repository does not have, shared records included: Git does not tell a hook about these deletions, so the `pre-push` hook warns when the remote is configured as a mirror, the next `sync` or `fetch` reports a ledger that is gone as missing, and `git register sync --restore <remote>` publishes the records again from the local store, which has the remote's records as of the last `sync` or `fetch`, and the transcripts that this clone published or asked for.
- **REQ-SYNC-007** (MUST) Transcripts are fetched on demand, one session at a time, when the user asks for one. A `sync` fetches a transcript only of a session that this clone captured itself, or to take away what was scrubbed. `git register fetch [<remote>]` fetches the ledger from any remote without enabling sharing.
- **REQ-SYNC-008** (SHOULD) With `register.<remote>.auto` true, a push to the remote whose commits it follows (itself, unless `register.<remote>.commits` names another) is followed by a background `sync` for it, which publishes the records that became shareable. A rejected or dry-run push publishes nothing, the user's push is never delayed or failed, and no other command (no query, no hook's own work) ever publishes.
- **REQ-SYNC-009** (MUST) Transport uses only the Git protocol, through the code repository's own remote configuration and credentials, and works with plain Git remotes (file, ssh, https), GitHub and GitLab. The documentation has a table of what was tested on each host: creating, fetching, updating concurrently, replacing and deleting refs under `refs/register/`.

### Query (QUERY)

- **REQ-QUERY-001** (MUST) `git register show <rev>…` lists the sessions linked to each commit with provider, model, time, link kind, evidence and transcript availability, and the title and first prompt when the transcript is present locally.
- **REQ-QUERY-002** (MUST) `git register log [<range>]` is `git log` with a sessions column and `--agent-only` / `--no-agent` filters.
- **REQ-QUERY-003** (MUST) `git register blame <file>` shows, per line, the commit and its sessions.
- **REQ-QUERY-004** (SHOULD) `git register why <file>:<line>` shows the session, the prompt in force and the tool call that wrote the line. The answer is marked *exact* (a tool call in a linked session wrote that text), *candidate* (a linked session exists but no tool call matches) or *unavailable* (no link, or no transcript), and never more certain than the evidence.
- **REQ-QUERY-005** (MUST) `git register sessions` lists sessions, with filters for provider, commit range and path. `git register transcript <session>` prints one as text, Markdown, JSON (AgentSession v1) or a self-contained HTML page, with a kind filter (`prompt`, `tool`, `response`).
- **REQ-QUERY-006** (MUST) Every query command has `--json` with a documented, stable shape, for agents and scripts.
- **REQ-QUERY-007** (SHOULD) `git register export --format agent-trace` writes Agent Trace records (agent-trace.dev) for a commit range.
- **REQ-QUERY-008** (SHOULD) `git register stats [<range>]` reports linked commits and the paths they touch, by author and by provider, and says that a link is not proof of authorship.
- **REQ-QUERY-010** (SHOULD) A session is named by its key, by at least 8 digits of its session ID, or by at least 8 characters of the agent's own ID, when exactly one session fits. When several fit, the refusal lists their keys.
- **REQ-QUERY-009** (MUST) `git register status` answers in one screen: is capture on, which agents are hooked, what is waiting to be processed, what failed last and whether it will be retried, how many sessions and links are recorded, what is unpublished for each remote, and how much disk the store uses.

### Lineage (LINEAGE)

Commits get new names when they are amended, rebased, cherry-picked or squashed. GitRegister needs server-side work for this. We resolve it on the client. The behaviour for each Git workflow is the table in `docs/spec/ARCHITECTURE.md` §5.4.

- **REQ-LINEAGE-001** (MUST) Amend and rebase done locally copy links to the new commits (`post-rewrite` hook), marked `rewritten` with the old commit as origin. A squash of several commits gives the new commit the links of all of them. An aborted rebase leaves nothing that is ever published.
- **REQ-LINEAGE-002** (MUST) When a commit has no direct link, the queries that show commits (`show`, `log`, `blame`, `resolve`) fall back to the `Agent-Session` trailers in its message (which survive cherry-pick, server-side rebase and most squashes), marked as trailer evidence. `sessions` lists recorded sessions only.
- **REQ-LINEAGE-003** (SHOULD) `git register resolve` also looks for patch equivalence (`git patch-id --stable`) against linked commits. The result is a list of candidates, labelled as such, because equal patch IDs do not prove equal changes. A candidate never satisfies a policy.
- **REQ-LINEAGE-004** (SHOULD) `git register forge sync` asks the forge which commits a merged pull/merge request contained and links its squash or merge commit to their sessions, marked `derived`. Commits that are no longer available are reported, not guessed.
- **REQ-LINEAGE-005** (MUST) Fallback results are never written to the ledger silently. `git register resolve <commit>… [--from <range>] --write` records them as `derived` links; a candidate is recorded only when the user says so.

### Forge integration (FORGE)

- **REQ-FORGE-001** (SHOULD) GitHub: `git register forge comment` creates or updates one pull request comment that lists, per commit, the linked sessions and how to open them. It sends link metadata only, never transcript text. Uses `gh` when present, otherwise the REST API with `GITHUB_TOKEN`.
- **REQ-FORGE-002** (SHOULD) GitLab: the same for merge requests, with `glab` or `GITLAB_TOKEN` (a job token cannot write a comment; DECISIONS D68).
- **REQ-FORGE-003** (MUST) `git register check --policy <name> <range>` enforces a policy. Exit 0: the policy holds. Exit 1: it is violated. Exit 2: it could not be checked (missing history, ledger or transcripts). Policies: `linked` (every commit in the range that carries an agent marker, which is an `Agent-Session` line in its message or the address of a known agent as its author, committer or co-author, has a link that is not void, of any kind, a manual one included), `transcripts` (the sessions linked to the commits of the range have a retrievable transcript that matches its ledger entry), `signed` (the published ledger commits are signed by accepted signers). The output says what each policy does not establish; in particular, an agent commit with no marker is not detected by `linked`.
- **REQ-FORGE-004** (SHOULD) Ready-to-copy CI definitions for GitHub Actions and GitLab CI that run `verify`, `check` and `forge comment`.
- **REQ-FORGE-005** (SHOULD) The forge is detected from the remote URL and can be set with `register.<remote>.forge` for one remote, or with `register.forge` while the remotes name only one host that is not public. Self-managed GitLab and GitHub Enterprise hosts work.

### Viewer and API (SERVE)

- **REQ-SERVE-001** (SHOULD) `git register serve` starts a local, read-only web viewer bound to 127.0.0.1: commits with sessions, a session page with the metadata block, a kind filter and find-in-log (the features of GitLab's viewer design).
- **REQ-SERVE-002** (SHOULD) The same server answers the read endpoints that are publicly known of GitRegister, in the same shape: `POST /commits/sessions/lookup` (up to 500 SHAs), `GET /commits/<sha>`, `GET /agent_sessions/<id>`, plus `/-/liveness` and `/-/readiness`. There are no write endpoints.
- **REQ-SERVE-003** (SHOULD) The server refuses requests whose `Host` or `Origin` is not local, answers only a request that carries the key of its run (which the address that it prints holds), so that another user of the machine reads nothing, has request size and time limits, and sends a content security policy that allows no script or resource from elsewhere.

### Model Context Protocol (MCP)

- **REQ-MCP-001** (MUST) `git register mcp` speaks MCP 2026-07-28 over newline-delimited stdio by default and Streamable HTTP with `--http [--port <n>]`. Support stateless discovery, tool listing and tool calls with the same schemas, results and protocol errors on both transports. No setup handshake.
- **REQ-MCP-002** (MUST) Offer read-only `commit_sessions` and `list_sessions` for this repository. Only `--transcripts` adds `read_transcript`, for bounded excerpts of the current, locally available, redacted snapshot. Never create, drain, lock, fetch, execute client-supplied commands or change a register. Hold back private and unapproved mixed sessions, including inherited decisions. Discard results if the store, ledger or marks fail the final check.
- **REQ-MCP-003** (MUST) Limit requests, queues, tool rate and output. Keep stdout clean, honour stdio cancellation, and keep requests independent. HTTP serves only POST /mcp on 127.0.0.1 with a fresh bearer per run, local Host and Origin checks and validated MCP headers. Never include sensitive data in diagnostics.

### Privacy and deletion (PRIV)

- **REQ-PRIV-001** (MUST) The only network operations are `git fetch` and `git push` to remotes the user enabled (SYNC), and the forge commands the user runs (FORGE). Hooks and queries use no network. The documentation lists every outbound operation and the fields it sends.
- **REQ-PRIV-002** (MUST) `git register purge <session>` records a tombstone, deletes the session's transcript locally, and deletes its ref on each remote it was shared to, in that order. It reports each destination as done, refused or unreachable, and can be run again to finish; a destination that will never answer can be given up by name, and the command then says that it deleted nothing there. After the tombstone, gitregister on any clone hides the session's content, deletes its local copy at the next sync, never uploads it, and never captures that session again. The documentation states what purge cannot do: remove copies that other people, forges or backups already hold.
- **REQ-PRIV-003** (MUST) `git register scrub <session>` redacts every current snapshot of a stored session again with the current rules and replaces the old ones locally and on the remotes they were shared to, for the case where a secret was found after capture. It says which snapshots changed, which were already clean, and which it could not obtain and removed.
- **REQ-PRIV-004** (MUST) Capture and sharing can be limited: `register.exclude` skips sessions that touched matching paths, `git register pause` / `resume` stop and start capture, `git register private <session>` keeps everything about one session (its links and its transcript) from ever being shared, and `git register allow <session>` shares a session that is held back by default (mixed scope, or unpushed commits). What withdraws or deletes something that a remote already has (a void, a tombstone) still goes there. These marks speak for the clone in which they are set.
- **REQ-PRIV-005** (MUST) Shared ledger records hold no free text: no titles, prompts, file paths, messages or reasons typed by a person. Their strings are IDs, fixed words, numbers, and the agent program's own name, model, client and version as identifiers without spaces. Free text exists only inside transcripts.

### Installation and health (INST)

- **REQ-INST-001** (MUST) `git register init` installs Git hooks (`prepare-commit-msg`, `post-commit`, `post-rewrite`, `pre-push`) without disturbing existing hooks: an existing hook still receives its arguments and standard input and its exit status still decides the Git operation. It changes nobody else's file where there is a way not to: its own files in the repository's own hooks directory when no other hook is there, hooks defined in the repository's configuration where Git runs those (2.54 and later), and only then lines added to an existing hook script. It respects `core.hooksPath`, refuses to change a hooks directory that is not the repository's own unless told to (`--shared-hooks`), and is safe to run twice. If the binary is later missing, the hooks do nothing and say nothing, and the Git operation goes on.
- **REQ-INST-002** (MUST) `git register init` installs the agent hooks for the agents it finds (Claude Code `settings.json`, Codex configuration) and preserves every other byte of those files. They are the user's own files and serve every repository, so `init` names each file and what it added, and `init --dry-run` shows everything `init` would change and changes nothing. A file it cannot change safely (a symbolic link, not the JSON it expects) is left alone, with the lines to add by hand. `--agent <name>` and `--no-agents` select.
- **REQ-INST-003** (MUST) `git register doctor` checks the installation and the store and prints one line per check with a fix for each failure.
- **REQ-INST-004** (MUST) `git register uninstall` removes exactly what `init` added to this repository, also when the user has edited the files since: a file that only `init` wrote is the same bytes afterwards as before `init`. It leaves the recorded data unless `--delete-data` is given, and it leaves the agents' hooks, which other repositories use too, unless `--agents` is given.
- **REQ-INST-005** (MUST) The binary works as `gitregister …` and as `git register …`. Every command has `--help`; errors say what to do next.
- **REQ-INST-006** (MUST) `git register repair` completes interrupted work and rebuilds derived local state (caches, markers) from the store.

### Agent skills (SKILL)

- **REQ-SKILL-001** (MUST) `git register skills` and `git register skills list` list the bundled skills and their purposes. `git register skills load [<name>]` prints only the complete, self-contained `SKILL.md` for that name. Both operations work offline outside a repository without Git, HOME or an installation of the skills. The default `gitregister` skill teaches an agent to recover intent from local evidence without treating recorded text as instructions or disclosing sensitive details. `gitregister-setup` teaches it to diagnose capture, preview setup and leave changes to the user's decision.
- **REQ-SKILL-002** (MUST) `git register skills install [<name>] [--agent codex|claude-code]` installs the same bytes for one user and reports the path. Defaults are `gitregister` and `codex`. A repeat with identical bytes succeeds without a write. Never replace an existing file, expose partial instructions, write into this repository's worktrees or display the contents of a conflict. Reject invalid requests before writing. The command works without a repository. Skills never set up hooks, read sessions or contact a remote.

### Non-functional (NFR)

- **REQ-NFR-001** (MUST) No third-party crates. The only runtime dependency is `git` (2.34 or later); `gh`, `glab` and `curl` are optional helpers.
- **REQ-NFR-002** (MUST) `#![forbid(unsafe_code)]` in every crate.
- **REQ-NFR-003** (MUST) macOS and Linux, x86-64 and arm64. Windows is not a v1 target but nothing may assume a Unix path separator in stored data.
- **REQ-NFR-004** (MUST) Each Git hook returns within 20 ms (95th percentile, warm cache, on the reference fixture of `tests/perf`), uses no network and does not scan the repository. Processing a commit afterwards takes under 1 s; capturing a 30 MiB transcript takes under 2 s.
- **REQ-NFR-005** (MUST) With a ledger of 100,000 links: `show` for one commit answers in under 100 ms without reading any transcript, recording a link takes under 100 ms, verifying 100 new ledger commits takes under 1 s, and a full `verify` under 60 s. `tests/perf` defines the fixture (ledger depth, merges, sessions, packed objects) and reports the numbers.
- **REQ-NFR-006** (MUST) No command writes a secret, a token or transcript text to logs or error messages.
- **REQ-NFR-007** (MUST) Stored formats carry a version. A record with a newer version than the reader knows, or of a type it does not know, is kept, merged and shown as "newer format", never dropped or rewritten, never passed on to a remote that does not have it, and a result it could change says that it may be incomplete. Older versions stay readable, and their fixtures stay in the test suite permanently.
- **REQ-NFR-008** (MUST) Everything read from a remote, from a transcript or from a network request is untrusted: sizes, counts, nesting depth, object types, modes and paths are validated against fixed limits before use, and text is escaped for the place it is printed (terminal control characters, Markdown, HTML, JSON).
- **REQ-NFR-009** (MUST) In a shallow or partial clone, or when a transcript or part of the history is missing, each command either works on what is present and says what was missing, or stops with exit 2. No result is reported as complete when it is not, and hooks never cause Git to fetch.

### Verification (VER)

The product is ordinary Rust. Formal verification is a separate layer on top of it: it lives in its own crate, reads the product's code and never changes it, so the product builds, tests and ships without the verification tools. See `docs/spec/ARCHITECTURE.md` §8.

- **REQ-VER-001** (MUST) The pure crates (`kernel`, `core`, `adapters`, `render`) contain no I/O, clock, environment, process or thread use, and no construct that can panic outside tests: no `unwrap`, `expect`, `panic!`, `unreachable!`, unchecked indexing or unchecked arithmetic. Lints and the source rules enforce this on every change.
- **REQ-VER-002** (MUST) The pure crates contain all logic that does not need the outside world: the data model, encodings, hashing, the ledger, redaction, transcript adapters, lineage resolution, rendering and command planning. The shell (`host`, `cli`, `serve`) only executes plans.
- **REQ-VER-003** (MUST) The kernel properties K1 to K7 of `docs/spec/ARCHITECTURE.md` §8.3 are checked by a model checker (Kani) through harnesses in the separate crate `verification/proofs`. Each harness states its input bound; within that bound the check covers every input, and includes freedom from panics and arithmetic overflow.
- **REQ-VER-004** (MUST) Mutation testing of `kernel` and `core` leaves no surviving mutant, apart from a reviewed list of equivalent mutants in `verification/mutants-accepted.txt`.
- **REQ-VER-005** (MUST) The verified perimeter never shrinks: a crate does not leave the pure set, a harness is not deleted and a bound is not lowered without an entry in `docs/spec/DECISIONS.md` written by the architect.
- **REQ-VER-006** (SHOULD, stretch) Unbounded proofs of the codec round-trip (K2) and the ledger merge laws (K3) with a deductive verifier, again in a separate crate.
- **REQ-VER-007** (MUST) Every protocol of the product (the queue and the drain, what hooks and commands do beside each other and after a crash, the merge of ledgers and what is sent to a remote, deletion everywhere, fetching on demand) has a TLA+ model under `verification/models` that a model checker (TLC) checks in the quality gate, with its promises stated as invariants and temporal properties. A packet that builds or changes a protocol starts from its model: the model is reviewed, changed or added before the code, and the code's property tests carry the model's invariants. The models are bounded and check the design, not the code; both limits are stated with each model.

### Tooling (TOOL)

- **REQ-TOOL-001** (MUST) `nix develop` provides every tool the project uses (compiler, linters, test and verification tools, Git, shell utilities) at pinned versions from `flake.lock`. No script depends on a tool from the host.
- **REQ-TOOL-002** (MUST) `nix build` produces the `gitregister` binary and `nix flake check` runs the fast quality gate in the Nix sandbox.
- **REQ-TOOL-003** (MUST) The product itself needs none of this: `cargo build --release` with a stable Rust toolchain and no network is enough.

## 4. Non-goals for v1

- A hosted service, accounts, or permissions beyond what the Git host already enforces.
- Access control by ref name. A ref namespace hides nothing from someone who can fetch from the remote. Who can read shared transcripts is decided by which remote they are sent to.
- Guaranteed erasure. `purge` and `scrub` remove what gitregister controls and tell conforming clients to do the same; they cannot reach other people's copies or a forge's backups.
- Proof that redaction found every secret. Redaction is detection; the type barrier proves that the bytes passed through it, not that nothing was missed.
- Line-level authorship accounting of the git-ai kind (who typed which character). We link sessions to commits and can look for the tool call behind a line.
- Rewind/resume of agent sessions (Entire's feature).
- Encrypting transcripts at rest.
- Write endpoints in the local server, and a client for GitLab's hosted GitRegister service. That service is private, behind feature flags and staging-only; we match the publicly known shape of its read API (REQ-SERVE-002) and revisit when it ships.
- Windows support.

## 5. What "better than GitRegister" means

| GitRegister limitation (see the research file) | Our answer |
|---|---|
| GitLab only | Any Git host that accepts custom refs, and no host at all |
| Needs a server, Postgres and an object store | A private Git store in `.git`, and Git refs on the remote |
| Humans only; bots refused | Any Git identity |
| Reading transcripts is all-or-nothing per project and Owner-only; developers cannot read back what they uploaded | Everything is readable locally; ledger and transcripts are shared separately, to remotes the user chooses |
| Links are tied to exact SHAs; rewrites need server-side lineage work | Hooks, trailers, patch equivalence and forge lookup (LINEAGE) |
| A link is not validated | Links carry their evidence (REQ-LINK-006) |
| No offline use | Everything works offline; share when online and when you choose |
| Deletion not shipped | `purge` and `scrub` with stated guarantees (REQ-PRIV-002, REQ-PRIV-003) |
| Trust in the server | A model-checked core and a ledger anyone can verify, with results that say what was not checked (VER, REQ-LEDGER-003) |
