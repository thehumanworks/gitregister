# Prior art: tools and standards next to GitRegister

Compiled 2026-12-22. Each entry lists what the tool does, where it stores data, how it links a session to a commit, what happens when history is rewritten, how it captures sessions, and what this project takes from it or avoids.

How much each entry rests on:

| Entry | Read for this record | Confidence |
| --- | --- | --- |
| Entire CLI | README of [entireio/cli][entire] on 2026-12-22 | Medium: docs site not read |
| git-ai | README and [standard v3.0.0][gitai-spec] on 2026-12-22 | Medium: implementation not read |
| Agent Trace | The specification page [agent-trace.dev][at] | High for the format; no implementation read |
| glab minder | The generated docs in the `glab` repository ([minder docs][minder-src]) | High for documented behaviour |
| Duo-Session trailer | Two GitLab MRs, one closed and one an open draft | Medium: unmerged code |
| GitHub Agent-Logs-Url | One changelog post ([GitHub changelog][gh-changelog]) | Low: a single short post |
| IETF draft | Abstract, record, VCS, signing and privacy sections of [the -01 text][ietf-txt] | Medium: the rest was skimmed |

"(inferred)" marks our conclusion rather than a statement in the source. GitLab GitRegister itself is covered in [gitlab-gitregister.md](gitlab-gitregister.md).

## 1. Entire CLI

Sources: [entireio/cli][entire] (MIT), [docs.entire.com][entire-docs].

**What it does.** The README now presents Entire as "a Git forge built for agent–human collaboration", with this CLI as its terminal client. Session capture is one of three parts (hosting, "Trails" review, "continuous memory"). Capture "works in any Git repository, no account needed" ([entire]).

**Storage model.** Inside Git. "each commit that includes agent work gets a **checkpoint** — the prompts, transcript, and files touched"; "Entire never adds commits to your branch; by default, checkpoints are stored as their own Git refs (`refs/entire/checkpoints/…`) and pushed alongside your code" ([entire]). The README mentions "migrating from legacy branch storage"; earlier versions kept checkpoints on a branch named `entire/checkpoints/v1` (from an earlier search for this record, not re-verified). A separate private repository can hold checkpoints (`entire configure --local --checkpoint-remote ...`) ([entire]).

**Link to commits.** A commit message trailer: checkpoints are "linked to the commit by an `Entire-Checkpoint` trailer" ([entire]). The value is a short checkpoint id (12 hex digits per the earlier search, not re-verified).

**History rewrites.** Not described in the README. A trailer is part of the commit message, so it survives rebase, amend and cherry-pick and is lost when a squash merge writes a new message (inferred).

**Capture.** `entire enable` "connects your agents and installs Entire's git hooks, keeping any hooks you already have". Agents named: "Claude Code, Codex, Cursor, Copilot CLI, OpenCode, Antigravity, Factory AI Droid, Pi" and others through an integration protocol ([entire]). Requires Git 2.29 or later ([entire]).

**Privacy.** "Session transcripts are pushed to your Git remote — as checkpoint refs, not commits on your branch. If that repository is public, anyone can read them. Entire redacts detected secrets before writing a checkpoint, but redaction is best effort". `entire checkpoint list --outgoing` "shows what your next push will upload"; `--skip-push-sessions` stops uploads ([entire]).

**Strengths.**

- Works with no server and no account; data travels with ordinary `git push`.
- Refs outside `refs/heads` keep branches and history clean.
- A pre-push preview of what will be uploaded.
- Resume and explain commands make the stored session useful to the next agent (`entire session resume`, `entire checkpoint explain`) ([entire]).

**Weaknesses.**

- Anyone who can fetch the repository can read every transcript; access cannot be narrower than repository read access (inferred from the storage model).
- Deleting a transcript means rewriting or deleting refs on every clone; the README points to a docs page on "deleting checkpoints" that was not read.
- Custom refs are not fetched by a default clone and some hosts restrict pushes to non-standard ref namespaces (inferred).
- The product direction has moved toward its own forge, so the open CLI is a client of a hosted service for anything beyond capture ([entire]).

**What we take.** Git-native storage in a dedicated ref namespace; a trailer as the durable pointer in the commit; preview before upload; an optional separate remote for transcripts; chaining to existing hooks; a resume path.

**What we avoid.** Making repository read access the only privacy boundary; relying on best-effort redaction as the single protection; tying non-capture features to a hosted service.

## 2. git-ai

Sources: [git-ai-project/git-ai][gitai] (Apache-2.0), [Git AI standard v3.0.0][gitai-spec], [usegitai.com docs][gitai-docs].

**What it does.** Line-level attribution: "every line of AI code is linked to the **agent, model, and prompts** that generated it". It provides `git ai blame` and `git ai stats` (AI share, accepted rate, per tool and model) ([gitai]).

**Storage model.** Git notes. "Authorship logs MUST be stored under the `refs/notes/ai` namespace"; "Each commit SHA MAY have at most one authorship log attached" ([gitai-spec]). A note has an attestation section (file paths and line ranges per session key), a `---` divider, and a JSON metadata section with `schema_version` `authorship/3.0.0` and `base_commit_sha` ([gitai-spec]). The divider exists so a reader can "quickly read just the Attestation Section without loading the metadata" ([gitai-spec]).

Transcripts are not in the note: "The `messages` array field was removed as of v1.3.4 and MUST NOT appear in new notes"; an optional `messages_url` is a "URL pointer to externally-stored conversation transcript" ([gitai-spec]). The README says sessions are "scanned and redacted, and saved outside of Git -- keeping repos lean, enabling fine-grained access control", and that the paid "teams version adds a secure prompt store", self-hosted or cloud ([gitai]).

**Link to commits.** The note is attached to the commit SHA. Session keys are deterministic: `"s_" + SHA256("<tool>:<conversation_id>")[0..14]`, with a random trace id per checkpoint, written `s_<14hex>::t_<14hex>` ([gitai-spec]). Known human authors get `h_<14hex>` keys ([gitai-spec]).

**History rewrites.** The strongest treatment of any tool here. The standard has normative rules for rebase (1:1, reorder, squash N to 1, split 1 to N, drop, edit, amend, conflict, abort), merge and others: "Implementations MUST preserve AI authorship attribution through all rebase scenarios" ([gitai-spec]). The README lists rebase, cherry-pick, stash, `merge --squash`, reset, amend, checkout and pull as handled, and states: "Git AI analyzes the final state of the code after the operation completes and copies/merges the attributions into a Git Note for any updated commits. The entire system is eventually consistent" ([gitai]). Not handled: `git mv` ("Renames are not yet tracked"), `git filter-branch` / `git filter-repo`, and `git replace` ([gitai]). Server-side squash and rebase merges need "CI Actions" to preserve attribution ([gitai]).

**Capture.** "Coding Agents call `git-ai checkpoint` whenever they write code or modify files with bash scripts"; "Git AI manages the agent hooks and checks/updates them daily". It "does not rely on Git Hooks ... and it does not wrap the Git binary"; the linked code is a background daemon ([gitai]). "Git AI does not use AI or heuristics to 'detect' AI code — the Agents report exactly which lines they wrote" ([gitai]). Notes are synced on push and fetch ([gitai]).

**Strengths.**

- A written, versioned, testable format that others can implement.
- Rewrite handling specified case by case, including squash and split.
- Line-level answers (`blame`) without loading transcripts.
- Local first: "Works offline, no login required" ([gitai]).

**Weaknesses.**

- Full transcripts need a separate store; the open CLI's note holds attribution and a pointer, so the "why" depends on a service (inferred from [gitai-spec] and [gitai]).
- One notes ref for the whole repository: concurrent pushes to `refs/notes/ai` can conflict (reported in an earlier search for this record, not re-verified).
- Notes are not fetched by default and most forge UIs do not show them (inferred).
- A daemon and daily self-updating agent hooks are a large local footprint (inferred).
- Server-side merges lose notes unless a CI job copies them ([gitai]).

**What we take.** A normative specification for every rewrite case; deterministic session ids derived from tool and conversation id; a compact index that answers "which sessions touched this commit" without reading transcripts; `base_commit_sha` style self-description; agents reporting what they did rather than detection.

**What we avoid.** A single shared ref that every writer must update; a background daemon as a requirement; keeping the transcript only in a hosted store.

## 3. Agent Trace

Sources: [agent-trace.dev][at] (specification, CC BY 4.0); the page links [cursor/agent-trace][at-repo], which answered 404 through the GitHub API on 2026-12-22.

**What it does.** "Agent Trace is an open specification for tracking AI-generated code. It provides a vendor-neutral format for recording AI contributions alongside human authorship in version-controlled codebases." Version 0.1.0, status RFC, dated January 2026 ([at]). "Agent Trace is a data specification, not a product."

**Storage model.** None defined: "Storage mechanisms are implementation-defined. The spec is unopinionated about where traces live." The FAQ suggests "local files, git notes, a database, or anything else" ([at]).

**Format.** A JSON "Trace Record", schema id `https://agent-trace.dev/schemas/v1/trace-record.json`, MIME type `application/vnd.agent-trace.record+json` ([at]).

| Field | Content |
| --- | --- |
| `version`, `id`, `timestamp` | Required; `id` is a UUID, `timestamp` RFC 3339 |
| `vcs` | `{type, revision}`; `type` is `git`, `jj`, `hg` or `svn` |
| `tool` | `{name, version}` |
| `files[]` | Required; `{path, conversations[]}` |
| `conversations[]` | `{url, contributor, ranges[], related[]}` |
| `contributor` | `{type, model_id}`; `type` is `human`, `ai`, `mixed` or `unknown`; `model_id` follows the models.dev `provider/model-name` convention |
| `ranges[]` | `{start_line, end_line, content_hash, contributor}`, 1-indexed |
| `metadata` | Vendor data, keys in reverse-domain notation |

**Link to commits.** `vcs.revision`: for Git, a "40-character hex commit SHA"; for Jujutsu, a change id that is "stable across amend/rebase operations" ([at]). The transcript is referenced by `conversations[].url`, not embedded.

**History rewrites.** Left open: "How should I handle rebases or merge commits? We expect to see different implementations in open source." Range `content_hash` allows "tracking even when code moves within or between files" ([at]).

**Capture.** Not specified. A reference implementation with `trace-store.ts` and `trace-hook.ts` is described for Cursor and Claude Code ([at]).

**Strengths.** Small, readable schema; multi-VCS; partners listed include Amp, Cline, Cloudflare, Cognition, git-ai, Jules, OpenCode and Vercel ([at]), so it is the likeliest interchange format (inferred).

**Weaknesses.** No storage, transport, access control, deletion or integrity; the conversation is only a URL, so the record is useless without whatever serves that URL; rewrite behaviour undefined; the 40-hex SHA rule does not cover SHA-256 repositories (inferred from the text).

**What we take.** Export and import of trace records for interchange; the contributor vocabulary (`human`, `ai`, `mixed`, `unknown`); the models.dev model id convention; content hashes on ranges.

**What we avoid.** Treating a URL as the transcript; leaving rewrites undefined.

## 4. glab minder (GitLab AI Governance capture)

Sources: generated docs in the GitLab CLI repository ([minder docs][minder-src]), [externally connected agents][minder-docs]. Experimental: "This feature is an experiment and is not ready for production use." A different system from GitRegister.

**What it does.** "Read new entries from the local agent transcript since the last sync and POST them to GitLab as audit events" ([minder-src]).

**Storage model.** GitLab audit events and sessions, per project. Limits: "the GitLab limit of 32 KiB per event"; tool arguments are "replaced with a marker when over 8 KiB"; "A tool output or response text over 16 KiB keeps only its first and last 8 KiB"; nothing older than 89 days is accepted ([minder-src]). "The agent's thinking is not sent." ([minder-src])

**Link to commits.** None. A session is tied to "the project of the Git repository the agent runs in", not to commits ([minder-src]).

**History rewrites.** Not applicable.

**Capture.**

| Agent | Mechanism |
| --- | --- |
| Claude Code | A Stop hook in `~/.claude/settings.json` "which syncs the session after every agent turn, and a SessionEnd hook, which syncs the session and marks it completed" |
| OpenCode 1.4+ | A plugin that "syncs the session every time it goes idle" |
| Codex, Cursor | No hook by default; "The fallback periodic sync finds their sessions by scanning their transcripts in `~/.codex/sessions` and `~/.cursor/projects`" |
| All | A launchd agent or systemd user timer running `glab minder audit sync --all` every 30 minutes |

All from [minder-src]. Other documented behaviour ([minder-src]):

- Consent: "Setup and uninstall are for a person to confirm. When glab detects that a coding agent runs glab, setup and uninstall refuse to run".
- History: by default "glab uploads only what each agent does after you first set it up"; `--include-history` adds 89 days.
- Redaction before sending: "glab replaces common secret formats with a marker such as `[REDACTED:gitlab_token]`", and "This is best effort".
- Multi-repository sessions: "A session that works in several GitLab projects becomes one GitLab session in each of them, and each holds only the activity from its project." Activity is limited to the first project's host and top-level group, so "a session does not upload to another organization's project because the agent worked in a clone of it".
- Per-agent gaps are stated plainly, for example Cursor "records no tool results, token usage, models, timestamps, or version".
- `glab minder doctor` verifies authentication, hooks, the plugin, connectivity and the last periodic run.
- Hook output is silent, "because the agent reads a hook's output as a reason to continue".

**Strengths.** The most carefully specified capture behaviour of anything read here: per-agent mechanisms, a fallback sync, consent rules, attribution of activity to the right repository, a doctor command, documented truncation.

**Weaknesses.** GitLab only; server required; lossy by design (truncation, no thinking, 89 days); no commit link; no local store that a reader can query; not available on Windows for hooks ([minder-src]).

**What we take.** Hook per agent turn plus a periodic fallback; refusing to install when an agent, not a person, runs the installer; no history upload without opt-in; routing each entry to the repository of its working directory and refusing to cross organisations; a `doctor` command; silent hooks; stating per-agent capture gaps in documentation.

**What we avoid.** Silent truncation of content as the size strategy; a design with no link to commits.

## 5. GitLab Duo-Session trailer and `commit_agent_sessions`

Sources: [GitLab MR 282894][mr-282894] (open draft, "Not for merge"), [GitLab MR 257646][mr-257646] (closed).

**What it does.** GitLab Duo's agent sessions mark their commits with a trailer, and GitLab resolves the trailer to a session it already stores.

**Storage model.** Sessions are Duo workflows in the GitLab database; the commit carries only the trailer ([mr-282894]).

**Link to commits.** A `commit-msg` hook in the agent sandbox runs `git interpret-trailers --if-exists addIfDifferent` to add `Co-authored-by: GitLab Duo <duo@gitlab.com>` and `Duo-Session: <value>`; the value was the session URL and becomes the bare workflow id in the POC ([mr-282894]). An `Agent-Session:` trailer with a UUID was read the same way for externally captured sessions, and GraphQL exposed `agentSessionId` ([mr-257646]). Reading is gated by the `commit_agent_sessions` flag ([mr-282894]).

**History rewrites.** The trailer travels with the message through rebase and cherry-pick but not through a squash that rewrites the message (inferred). This is the stated reason the POC moves the link out of the message into GitRegister and keeps the trailer "as a human-readable marker only" ([mr-282894]).

**Capture.** Not a capture mechanism; Duo sessions are recorded by GitLab itself.

**Strengths.** One line of text; works in any Git tool; visible in every UI; idempotent with `addIfDifferent`.

**Weaknesses.** Anyone can write the trailer, so it proves nothing; lost on squash; a URL value points at one host; a commit cannot be annotated after it is made.

**What we take.** A trailer as a human-visible, forge-independent hint, added idempotently and chained after any existing `commit-msg` hook ([mr-282894]).

**What we avoid.** Using the trailer as the only link, or as proof.

## 6. GitHub: Agent-Logs-Url trailer for Copilot coding agent

Source: [GitHub changelog, 2026-03-20][gh-changelog]. Only this post was read.

**What it does.** "Every commit from Copilot coding agent, our cloud-based background agent, is authored by Copilot, with the human who gave Copilot the task marked as the co-author." "Now, the agent's commits link back to the agent session logs by including an `Agent-Logs-Url` trailer in the commit message."

**Storage model.** Session logs stay on GitHub; the commit holds a URL (inferred from "permanent link ... back to the full session logs").

**Link to commits.** The `Agent-Logs-Url` trailer.

**History rewrites.** Not discussed. Same properties as any trailer (inferred).

**Capture.** Only GitHub's own cloud agent; no capture of local or third-party agents is described.

**Strengths.** Zero setup for users of that agent; authorship convention (agent as author, human as co-author) is clear.

**Weaknesses.** One vendor's agent; the log is reachable only through GitHub and under GitHub's access rules; no export format described.

**What we take.** The trailer name as one to recognise on import, and the author/co-author convention as input to how authorship is displayed.

**What we avoid.** A link that only resolves on one host.

## 7. IETF draft: Verifiable Agent Conversation Records

Sources: [datatracker page][ietf], [draft-birkholz-verifiable-agent-conversations-01][ietf-txt], dated 31 August 2026, expires 4 March 2027, authors H. Birkholz, T. Heldt and O. Steele. An individual Internet-Draft: "work in progress".

**What it does.** "This document defines a data format for verifiable agent conversation records using CDDL, with representations in both JSON and CBOR. The format captures session metadata, message exchanges, tool invocations, reasoning traces, and system events" ([ietf-txt]).

**Storage model.** None; it is a format. It targets registration in "SCITT Transparency Services" and use as RATS Evidence (RFC 9334) ([ietf-txt]).

**Format.** Top level `verifiable-agent-record = { version, id, session, ? created, ? file-attribution, ? vcs, ? recording-agent }`. It "unifies two complementary perspectives: the session trace captures how code was produced (the full conversation replay), while file attribution captures what code was produced" ([ietf-txt]). Entry types: "user, assistant, tool-call, tool-result, reasoning, system-event" ([ietf-txt]).

**Link to commits.** `vcs-context = { type, ? revision, ? branch, ? repository }`, where `revision` is "The commit SHA or change identifier at session time" ([ietf-txt]). That is the state the session started from, not the commits it produced (inferred).

**History rewrites.** Not addressed.

**Integrity.** `signed-agent-record` "is a COSE_Sign1 envelope (CBOR Tag 18)"; "Signing provides data provenance and tamper evidence". An unprotected `trace-metadata` header carries `session-id`, `agent-vendor`, `trace-format`, timestamps and a `content-hash`, a "SHA-256 hex digest of the payload bytes, enabling integrity checking independent of the COSE signature" ([ietf-txt]).

**Privacy.** "Implementations MUST treat user-provided content as potentially containing personally identifiable information"; it notes that "VCS context discloses repository names and commit timing" ([ietf-txt]).

**Capture.** Not specified; the draft says the format "accommodates translation from multiple existing agent implementations" ([ietf-txt]).

**Strengths.** The only entry with a signature envelope and a route to transparency logs; maps fields to compliance requirements (EU AI Act, PCI DSS and others).

**Weaknesses.** Early individual draft; heavy (CBOR, COSE, SCITT); says nothing about storage, deletion or produced commits; signing by the recording tool proves who signed, not that the record is complete (inferred).

**What we take.** A content hash over the exact stored bytes; an optional detached signature over that hash; the entry-type vocabulary as an export target; the privacy considerations as a checklist.

**What we avoid.** Requiring COSE or a transparency service for basic use.

## 8. Comparison

| Tool | Storage | Needs server | Forges supported | Rewrite handling | Transcript privacy model | Deletion | Integrity |
| --- | --- | --- | --- | --- | --- | --- | --- |
| GitLab GitRegister | Postgres ledger + object store | Yes: server, database, object store, and a GitLab instance for tokens | GitLab only | Links name exact SHAs; copying to rewritten commits is a Rails-side POC | GitLab-issued 5-minute tokens; read is whole-project and Owner/auditor/security manager only | Not available (token action closed unmerged) | None visible (inferred) |
| Entire CLI | Git refs `refs/entire/checkpoints/…` + `Entire-Checkpoint` trailer | No for capture; its forge for other features | Any Git remote; GitHub mirrors and its own hosting | Not documented in README; trailer follows the message (inferred) | Same as repository read access; best-effort secret redaction; optional separate remote | Docs page exists, not read | Git object hashes only (inferred) |
| git-ai | Git notes `refs/notes/ai` for attribution; transcripts outside Git | No for attribution; prompt store for transcripts | Any Git remote; CI actions for server-side merges | Specified per operation; not `git mv`, filter-repo, replace | Notes readable by anyone with the repo; transcripts in a separate store with its own access control | Not described in what was read | None described |
| Agent Trace | Undefined (format only) | Undefined | VCS-neutral: git, jj, hg, svn | Undefined; content hashes on ranges | Undefined; transcript is a URL | Undefined | Range `content_hash` only |
| glab minder | GitLab audit events | Yes: GitLab with AI Governance | GitLab only | Not applicable: no commit link | GitLab roles; best-effort redaction; truncation; a group can turn content off | Not described | None described |
| Duo-Session trailer | Commit message + GitLab database | Yes: GitLab | GitLab only | Follows the message; lost on squash (inferred) | GitLab `read_duo_workflow` | Not described | None; anyone can write a trailer |
| GitHub Agent-Logs-Url | Commit message + GitHub-hosted logs | Yes: GitHub | GitHub only | Follows the message (inferred) | GitHub access rules (inferred) | Not described | None described |
| IETF VACR draft | Undefined (format only) | No; optional transparency service | Neutral | Not addressed | Guidance only | Not addressed | COSE_Sign1 signature + SHA-256 content hash |

Sources for the rows: [gitlab-gitregister.md](gitlab-gitregister.md), [entire], [gitai], [gitai-spec], [at], [minder-src], [mr-282894], [gh-changelog], [ietf-txt].

## 9. Observations across the set

1. Nobody combines all three of: storage that needs no server, access control narrower than repository read, and defined behaviour under history rewrites. GitRegister has access control but needs a server; Entire and git-ai are serverless but expose whatever is in Git to every reader; only git-ai specifies rewrites (inferred from the table).
2. Every commit-linking design uses one of three pointers: a trailer in the message (Entire, Duo, GitHub), a note or record keyed by SHA (git-ai, Agent Trace, GitRegister links), or both.
3. Trailers survive what notes do not (default clones, forge UIs) and notes survive what trailers do not (no message change needed, can be added later) (inferred).
4. Redaction is "best effort" in every tool that mentions it ([entire], [minder-src]); none offers a tested guarantee.
5. Deletion is the least documented property everywhere.
6. Integrity is addressed only by the IETF draft.
7. Capture quality differs by agent, and only glab minder documents the gaps per agent ([minder-src]).

<!-- Sources -->

[entire]: https://github.com/entireio/cli
[entire-docs]: https://docs.entire.com
[gitai]: https://github.com/git-ai-project/git-ai
[gitai-spec]: https://github.com/git-ai-project/git-ai/blob/main/specs/git_ai_standard_v3.0.0.md
[gitai-docs]: https://usegitai.com/docs/cli/how-git-ai-works
[at]: https://agent-trace.dev/
[at-repo]: https://github.com/cursor/agent-trace
[minder-src]: https://gitlab.com/gitlab-org/cli/-/tree/main/docs/source/minder
[minder-docs]: https://docs.gitlab.com/user/ai-governance/externally-connected-agents
[mr-282894]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/282894
[mr-257646]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/257646
[gh-changelog]: https://github.blog/changelog/2026-03-20-trace-any-copilot-coding-agent-commit-to-its-session-logs/
[ietf]: https://datatracker.ietf.org/doc/draft-birkholz-verifiable-agent-conversations/
[ietf-txt]: https://www.ietf.org/archive/id/draft-birkholz-verifiable-agent-conversations-01.txt
