# gitregister: product specification

Status: v1 scope baseline. This file is the scope contract. Only the architect
(the orchestrating session) edits it. Implementers who think a requirement is
wrong or missing say so in their task report and do not change it.

## 1. What it is

gitregister keeps a record of what AI coding agents did, next to the code they
changed. It stores agent session transcripts and links them to the commits they
produced, so a reviewer who sees a diff can also see the prompts, tool calls and
decisions behind it.

It is an improved, forge-independent take on GitLab's GitRegister
(see `docs/research/gitlab-gitregister.md`). GitLab's design is a server with
Postgres and an object store that only works with GitLab, only for humans, and
only online. Ours stores everything in the Git repository itself, under
`refs/register/*`, so it works the same with a local repository, GitHub, GitLab
or any other Git host, with no server to run.

One sentence for the README: "`git log` tells you what changed; `git register`
tells you which agent session changed it, and why."

## 2. Users and their jobs

| User | Job |
|---|---|
| Developer using agents | Have sessions recorded and linked with no extra steps, and never leak a secret by doing so |
| Reviewer | From a commit, a pull/merge request or a line of code, open the session that produced it |
| Maintainer / auditor | Check that the record is complete and untampered; enforce a policy in CI |
| Agent | Read earlier sessions for a file or commit to recover intent before changing code |

## 3. Requirements

Every requirement has an ID. Tests name the IDs they cover (`REQ-…` in a
comment or test name) and `scripts/qa/req-trace.sh` reports coverage. "MUST"
requirements are release blockers for the milestone given in `docs/plan/ROADMAP.md`.

### Storage (STORE)

- **REQ-STORE-001** All shared data lives in Git objects reachable from refs under `refs/register/`. No server, database or object store is needed.
- **REQ-STORE-002** The ledger (links and the session index) is one ref, `refs/register/ledger`. Transcripts are separate refs, one per session, under `refs/register/sessions/`. Fetching the ledger never requires fetching any transcript.
- **REQ-STORE-003** Works in repositories that use SHA-1 or SHA-256 object names, in linked worktrees, and (for read-only commands) in bare repositories.
- **REQ-STORE-004** gitregister never writes to the working tree, the index, `HEAD` or any ref outside `refs/register/`, and never changes commits the user made. The one exception is the opt-in commit message trailer (REQ-LINK-005).
- **REQ-STORE-005** A transcript larger than `register.maxBlobBytes` (default 32 MiB, GitRegister's limit) is refused with a clear message; nothing partial is stored.
- **REQ-STORE-006** Every ledger record is stored in the canonical encoding of `docs/spec/ARCHITECTURE.md` §4 at a path derived from its content, so two writers that record the same fact produce the same object.

### Ledger (LEDGER)

- **REQ-LEDGER-001** The ledger only grows. No command except `purge` (which adds a tombstone, REQ-PRIV-002) changes what an earlier record says, and no command removes a record.
- **REQ-LEDGER-002** Two ledgers always merge without conflict, and the result does not depend on the order or number of merges (commutative, associative, idempotent). `git register sync` does this merge when a push is rejected and retries.
- **REQ-LEDGER-003** `git register verify` detects: a record whose path does not match its content, a record that is not canonical, a ledger commit that removed or altered a record of one of its parents, a link whose session is neither indexed nor marked link-only, and (when signing is required) a missing or bad signature. It exits non-zero and names each problem.
- **REQ-LEDGER-004** Ledger commits are signed when the user's Git configuration signs commits (`commit.gpgsign`) or `register.sign` is true, using Git's own signing (GPG, SSH or X.509).

### Links (LINK)

- **REQ-LINK-001** A link joins one commit and one session. Sessions and commits are many-to-many.
- **REQ-LINK-002** A session is named by a session key `<provider>:<native id>` (for example `claude-code:5f0c…`). This is the same shape as GitRegister's `client_ref`.
- **REQ-LINK-003** A link can exist without a stored transcript (link-only), as in GitRegister.
- **REQ-LINK-004** Recording the same link twice is a no-op that succeeds. (GitRegister answers 409; for a command-line tool a repeat is not an error.)
- **REQ-LINK-005** While an agent session is active, new commits get a trailer `Agent-Session: <session key>` unless `register.trailer` is false. The trailer is added by the `prepare-commit-msg` hook, never by rewriting an existing commit.
- **REQ-LINK-006** Each link records why it exists (`kind`: `agent`, `assisted`, `rewritten`, `derived`, `manual`) and its evidence: the agent's environment marker, the number of files in the commit that the session edited, the trailer, or the commit it was copied from. GitRegister's links are "authenticated, not validated"; ours carry their evidence so a reader can judge them.
- **REQ-LINK-007** A commit made by a human in a repository where an agent session is merely open, and that touches no file the session edited, is not linked.

### Capture (CAPTURE)

- **REQ-CAPTURE-001** Claude Code sessions are captured automatically after `git register init`: at session end and before each push, with no user action.
- **REQ-CAPTURE-002** Codex CLI sessions are captured automatically in the same way.
- **REQ-CAPTURE-003** `git register import <file> --provider <name>` records any transcript file, so other agents can be supported without a release.
- **REQ-CAPTURE-004** Adapters for Gemini CLI, OpenCode and Cursor. (SHOULD; after the first two are solid.)
- **REQ-CAPTURE-005** Capture is incremental and idempotent: capturing a session again after it grew stores a new version; capturing it unchanged stores nothing.
- **REQ-CAPTURE-006** Each captured session also gets a normalized record with the fields of GitLab's AgentSession contract v1 (provider, model, client, times, metrics, and a transcript of `prompt`, `tool` and `response` entries), so viewers need only one format.
- **REQ-CAPTURE-007** `git register sync` finds sessions that hooks missed by scanning the agents' transcript folders for sessions whose working directory is this repository.
- **REQ-CAPTURE-008** Capture and hooks fail open: an error is reported on stderr and logged, and the user's commit, push or agent session continues. `register.strict` turns errors into failures for CI.

### Redaction (REDACT)

- **REQ-REDACT-001** Every transcript and normalized record is redacted before it is written to any Git object. There is no code path that stores unredacted bytes.
- **REQ-REDACT-002** Redaction replaces each detected secret with `[REDACTED:<kind>]`. Detected kinds, at least: GitHub tokens (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`), GitLab tokens (`glpat-`, `gldt-`, `glrt-`, `glcbt-`, `glptt-`, `glft-`, `glsoat-`), Anthropic and OpenAI keys (`sk-ant-`, `sk-proj-`, `sk-`), AWS access key IDs (`AKIA`, `ASIA`) and the secret key that follows one, Slack tokens (`xox?-`), Stripe live keys, Google API keys (`AIza`), PEM private key blocks, JSON Web Tokens, `Authorization:` header values, passwords in URLs (`scheme://user:pass@`), and values assigned to names that end in `TOKEN`, `SECRET`, `PASSWORD`, `PASSWD`, `API_KEY` or `PRIVATE_KEY`.
- **REQ-REDACT-003** Users can add literal strings and environment variable names whose values must be redacted (`register.redact.literal`, `register.redact.env`).
- **REQ-REDACT-004** Redaction is idempotent, never panics, runs in time linear in the input, and changes nothing outside the detected spans.
- **REQ-REDACT-005** `git register redact --check <file>` reports what would be redacted without storing anything, so users can test their patterns.

### Transport (SYNC)

- **REQ-SYNC-001** `git register init` configures the repository so that the ledger is fetched with ordinary `git fetch` and register refs are pushed when the user pushes (`pre-push` hook), to the same remote. `register.autoPush` and `register.autoFetch` turn this off.
- **REQ-SYNC-002** Transcripts can go to a different remote than the ledger (`register.transcriptRemote`), so a team can publish links widely and keep transcripts in a repository with tighter access. They can also stay local only (`register.transcriptRemote = none`).
- **REQ-SYNC-003** Transcripts are fetched on demand, one session at a time, when a command needs one.
- **REQ-SYNC-004** A rejected ledger push is resolved by fetch, merge (REQ-LEDGER-002) and retry, up to a bounded number of attempts, without user action.
- **REQ-SYNC-005** Works with GitHub, GitLab and plain Git remotes (file, ssh, https) using only the Git protocol for data. Forge APIs are used only for the features under FORGE.

### Query (QUERY)

- **REQ-QUERY-001** `git register show <rev>…` lists the sessions linked to each commit with provider, model, title, time, link kind and evidence, and the first user prompt.
- **REQ-QUERY-002** `git register log [<range>]` is `git log` with a sessions column, and `--agent-only` / `--no-agent` filters.
- **REQ-QUERY-003** `git register blame <file>` shows, per line, the commit and its sessions.
- **REQ-QUERY-004** `git register why <file>:<line>` shows the session, the prompt in force and the tool call that wrote that line, when the transcript contains it.
- **REQ-QUERY-005** `git register sessions` lists sessions; `git register transcript <session>` prints one as text, Markdown, JSON (AgentSession v1) or a self-contained HTML page, with a kind filter (`prompt`, `tool`, `response`).
- **REQ-QUERY-006** Every query command has `--json` with a documented, stable shape, for agents and scripts.
- **REQ-QUERY-007** `git register export --format agent-trace` writes Agent Trace records (agent-trace.dev) for a commit range.
- **REQ-QUERY-008** `git register stats [<range>]` reports the share of commits and changed lines linked to agent sessions, by author and by provider.

### Lineage (LINEAGE)

Commits get new names when they are amended, rebased, cherry-picked or squashed. GitRegister needs server-side work for this. We resolve it on the client.

- **REQ-LINEAGE-001** Amend and rebase done locally copy links to the new commits (`post-rewrite` hook), marked `rewritten` with the old commit as origin.
- **REQ-LINEAGE-002** When a commit has no direct link, queries fall back to the `Agent-Session` trailers in its message (which survive cherry-pick, server-side rebase and most squashes), marked as trailer evidence.
- **REQ-LINEAGE-003** Queries also fall back to patch equivalence (`git patch-id --stable`) against linked commits, for rebases and cherry-picks done without hooks or trailers.
- **REQ-LINEAGE-004** `git register forge sync` asks the forge which commits a merged pull/merge request contained and links its squash or merge commit to their sessions, marked `derived`.
- **REQ-LINEAGE-005** Fallback results are never written to the ledger silently; `git register resolve --write` records them.

### Forge integration (FORGE)

- **REQ-FORGE-001** GitHub: `git register forge comment` creates or updates one pull request comment that lists, per commit, the linked sessions and how to open them. Uses `gh` when present, otherwise the REST API with `GITHUB_TOKEN`.
- **REQ-FORGE-002** GitLab: the same for merge requests, with `glab` or `GITLAB_TOKEN`/`CI_JOB_TOKEN`.
- **REQ-FORGE-003** `git register check --policy <name> <range>` enforces a policy and exits non-zero when it fails. Policies: `linked` (every commit that carries an agent marker has a link with a session in the ledger), `transcripts` (those sessions' transcripts are retrievable), `signed` (ledger commits are signed).
- **REQ-FORGE-004** Ready-to-copy CI definitions for GitHub Actions and GitLab CI that run `verify`, `check` and `forge comment`.
- **REQ-FORGE-005** The forge is detected from the remote URL and can be set with `register.forge`. Self-managed GitLab and GitHub Enterprise hosts work.

### Viewer and API (SERVE)

- **REQ-SERVE-001** `git register serve` starts a local, read-only web viewer bound to 127.0.0.1: commits with sessions, a session page with the metadata block, a kind filter and find-in-log (the features of GitLab's viewer design).
- **REQ-SERVE-002** The same server answers GitRegister's public read API so existing clients work: `POST /commits/sessions/lookup` (up to 500 SHAs), `GET /commits/<sha>`, `GET /agent_sessions/<id>`, plus `/-/liveness` and `/-/readiness`. `POST /commits/<sha>/sessions` with `link_only` is accepted only with `--allow-write`, and answers 204 or 409 `already_linked` as GitRegister does.
- **REQ-SERVE-003** The server refuses requests whose `Host` or `Origin` is not local unless told otherwise, and has request size and time limits.

### Privacy and deletion (PRIV)

- **REQ-PRIV-001** Nothing leaves the machine except by `git push` to remotes the user configured.
- **REQ-PRIV-002** `git register purge <session>` deletes the session's transcript ref locally and on the remotes, and adds a tombstone so no clone uploads it again and queries show it as purged. The links stay.
- **REQ-PRIV-003** `git register init` states plainly where transcripts will be pushed and who can read them there, before the first push.
- **REQ-PRIV-004** A path or session can be excluded from capture (`register.exclude`, and `git register pause` / `resume`).

### Installation and health (INST)

- **REQ-INST-001** `git register init` installs Git hooks (`prepare-commit-msg`, `post-commit`, `post-rewrite`, `pre-push`) without losing existing hooks: it chains to them, respects `core.hooksPath`, and is safe to run twice.
- **REQ-INST-002** `git register init` installs the agent hooks for the agents it finds (Claude Code `settings.json`, Codex configuration), after showing what it will change. `--agent <name>` and `--no-agents` select.
- **REQ-INST-003** `git register doctor` checks the installation and prints one line per check with a fix for each failure.
- **REQ-INST-004** `git register uninstall` removes hooks and configuration and leaves the recorded data.
- **REQ-INST-005** The binary works as `gitregister …` and as `git register …`. `--help` on every command; errors say what to do next.

### Non-functional (NFR)

- **REQ-NFR-001** No third-party crates. The only runtime dependency is `git` (2.30 or later); `gh`, `glab` and `curl` are optional helpers.
- **REQ-NFR-002** `#![forbid(unsafe_code)]` in every crate that rustc builds.
- **REQ-NFR-003** macOS and Linux, x86-64 and arm64. Windows is not a v1 target but nothing may assume a Unix path separator in stored data.
- **REQ-NFR-004** Hook overhead: `post-commit` under 50 ms and `prepare-commit-msg` under 20 ms on a warm cache, with no network. Capturing a 30 MiB transcript takes under 2 s.
- **REQ-NFR-005** A ledger with 100,000 links answers `show` for one commit in under 100 ms and `verify` in under 30 s.
- **REQ-NFR-006** No command prints a secret, a token or an unredacted transcript to logs.
- **REQ-NFR-007** Stored formats carry a version and old versions stay readable.

### Verification (VER)

The product is ordinary Rust. Formal verification is a separate layer on top of it: it lives in its own crate, reads the product's code and never changes it, so the product builds, tests and ships without the verification tools. See `docs/spec/ARCHITECTURE.md` §8.

- **REQ-VER-001** The pure crates (`kernel`, `core`, `adapters`, `render`) contain no I/O, clock, environment, process or thread use, and no construct that can panic outside tests: no `unwrap`, `expect`, `panic!`, `unreachable!`, unchecked indexing or unchecked arithmetic. Lints and the source rules enforce this on every change.
- **REQ-VER-002** The pure crates contain all logic that does not need the outside world: the data model, encodings, hashing, the ledger, redaction, transcript adapters, lineage resolution, rendering and command planning. The shell (`host`, `cli`, `serve`) only executes plans.
- **REQ-VER-003** The kernel properties K1 to K7 of `docs/spec/ARCHITECTURE.md` §8.3 are checked by a model checker (Kani) through harnesses in the separate crate `verification/proofs`. Each harness states its input bound; within that bound the check covers every input, and includes freedom from panics and arithmetic overflow.
- **REQ-VER-004** Mutation testing of `kernel` and `core` leaves no surviving mutant, apart from a reviewed list of equivalent mutants in `verification/mutants-accepted.txt`.
- **REQ-VER-005** The verified perimeter never shrinks: a crate does not leave the pure set, a harness is not deleted and a bound is not lowered without an entry in `docs/spec/DECISIONS.md` written by the architect.
- **REQ-VER-006** (Stretch) Unbounded proofs of the codec round-trip (K2) and the ledger merge laws (K3) with a deductive verifier, again in a separate crate.

### Tooling (TOOL)

- **REQ-TOOL-001** `nix develop` provides every tool the project uses (compiler, linters, test and verification tools, Git, shell utilities) at pinned versions from `flake.lock`. No script depends on a tool from the host.
- **REQ-TOOL-002** `nix build` produces the `gitregister` binary and `nix flake check` runs the fast quality gate in the Nix sandbox.
- **REQ-TOOL-003** The product itself needs none of this: `cargo build --release` with a stable Rust toolchain and no network is enough.

## 4. Non-goals for v1

- A hosted service, accounts, or permissions beyond what the Git host already enforces.
- Line-level authorship accounting of the git-ai kind (who typed which character). We link sessions to commits and find the tool call behind a line; we do not keep a per-character authorship log.
- Rewind/resume of agent sessions (Entire's feature).
- Encrypting transcripts at rest. The separate transcript remote is the access control.
- A client for GitLab's hosted GitRegister service. It is private, behind feature flags and staging-only; we stay wire-compatible on the read API (REQ-SERVE-002) and revisit when it ships.
- Windows support.

## 5. What "better than GitRegister" means

| GitRegister limitation (see the research file) | Our answer |
|---|---|
| GitLab only | Any Git host, and no host at all |
| Needs a server, Postgres and an object store | Git refs only |
| Humans only; bots refused | Any Git identity |
| Reading transcripts is all-or-nothing per project and Owner-only; developers cannot read back what they uploaded | Ledger and transcripts are separate refs and can live on different remotes; whoever can fetch a ref can read it |
| Links are tied to exact SHAs; rewrites need server-side lineage work | Hooks, trailers, patch equivalence and forge lookup (LINEAGE) |
| A link is not validated | Links carry their evidence (REQ-LINK-006) |
| No offline use | Everything works offline; sync when online |
| Deletion not shipped | `purge` with tombstones (REQ-PRIV-002) |
| Trust in the server | A proven core and a ledger anyone can verify (VER, REQ-LEDGER-003) |
