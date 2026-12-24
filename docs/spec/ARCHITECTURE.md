# gitregister: architecture

Status: revision 2 (2026-12-22, after design review 1). Only the architect edits this file. Byte-level formats are in `docs/spec/FORMATS.md`; the reasons for the choices are in `docs/spec/DECISIONS.md`.

## 1. Principles

1. **Git is the database, and the code repository is not touched.** Local data lives in a private bare repository inside `.git` (the store). Shared data is Git objects under `refs/register/` on a remote. Transport is `git push` and `git fetch`.
2. **Private until shared.** Nothing is sent until the user enables a remote, and then only records about commits that remote already has.
3. **Functional core, thin shell.** All logic is pure code over bytes and values: it parses, decides and returns a plan. A small shell runs `git`, reads files and prints. The core never starts a process or opens a socket.
4. **Verification is a separate layer.** The product is ordinary Rust. Proof harnesses live in their own crate and check the product's code without changing it (§8, DECISIONS D8).
5. **No dependencies.** Rust `std` only. The supply chain stays empty, and everything the model checker has to reason about is our own small code.
6. **Grow-only shared state.** Ledger records are immutable and stored at the hash of their bytes, so merging is set union and cannot conflict or drop evidence.
7. **Every intermediate state is valid.** Hooks only queue events. Processing is idempotent, so recovery after a crash is to run it again.
8. **Fail open in hooks, fail closed in checks.** A hook never breaks a commit or a push. `verify` and `check` never pass when something is wrong or unknown.
9. **Redact before store.** The only function that produces transcript bytes for a Git object takes a redacted value as input (enforced by types, §6).

## 2. Workspace layout

```
Cargo.toml     workspace
flake.nix      every tool, pinned; `nix build`, `nix flake check`
crates/
  kernel/      pure   primitives with model-checked properties: hex, SHA-256, canonical codec, map union, span replacement, ref and path names, limits
  core/        pure   model and record validation, tolerant JSON reader, ledger and session trees, link decision, detectors, lineage, policies, planning
  adapters/    pure   transcript readers: claude-code, codex, generic, (gemini, opencode, cursor); AgentSession v1 view
  render/      pure   text, Markdown, HTML and JSON output; Agent Trace export
  host/        shell  process, filesystem, environment, clock; `git` plumbing; forge helpers
  cli/         shell  argument parsing, command dispatch, the `gitregister` / `git-register` binary
  serve/       shell  HTTP/1.1 server over std::net, viewer assets (parsing and routing live in core/render)
tests/         end-to-end scenarios that drive the built binary against real `git`
verification/  perimeter.toml, the `proofs` crate (Kani harnesses), the accepted-mutants list
```

`pure` and `shell` are the levels of §8. Dependencies point only downwards in this list: `cli → host, serve, render, adapters, core, kernel`; `core → kernel`; nothing in `kernel`, `core`, `adapters` or `render` depends on `host`, `cli` or `serve`.

## 3. Identifiers

| Name | Form | Notes |
|---|---|---|
| Commit ID | 40 or 64 lowercase hex | As Git prints it. Abbreviations are resolved by the shell before the core sees them. |
| Session key | `<provider>:<native id>` | Exact grammar in FORMATS §2: a lowercase provider of at most 32 characters, a native id of at most 128. Same shape as GitRegister's `client_ref`. |
| Session ID | 64 hex = SHA-256 of the session key bytes | Used in ref names and paths: fixed length, safe characters, uniform sharding. |
| Record ID | 64 hex = SHA-256 of a ledger record's canonical bytes | The last path component of the record. |
| Snapshot ID | 64 hex = SHA-256 of a snapshot manifest's canonical bytes | Names one captured version of a session's transcript. |
| Remote name | as in the code repository's configuration, restricted to the grammar of FORMATS §2 (letters, digits, `.`, `_`, `-`; at most 64; always a valid ref name component) | Other names are refused with a message. |

SHA-256 is used for all our own identifiers whatever object format the repository uses.

## 4. Storage

### 4.1 The store

```
<git common dir>/register/
  store.git/                  bare repository, same object format as the code repository
  events/<time>-<pid>-<n>     queued hook events (§5.1)
  lock                        locked by the one process that is changing the store (an advisory lock of the operating system on this file, DECISIONS D26)
  state/                      small local files (§4.5)
  log                         one line per failure (no transcript content, REQ-NFR-006)
```

The store is created by `git register init` or by the first command that needs it: one that writes (`import`, `link`, the drain). A command that only reads never creates it; without a store `status` and `doctor` say that nothing is recorded here, and a command that was asked for something a store would hold (`show`, `transcript`, `verify`) ends with status 2. Linked worktrees share it because they share the common directory. Nothing in it is reachable from the code repository, so `git log --all`, `git gc`, IDE ref lists, and ordinary fetches and pushes never see or send it (REQ-STORE-001, REQ-SYNC-006). What a mirror push does to records that are already on a remote is in §5.5.

### 4.2 Refs

In the store:

```
refs/register/ledger                                  the local ledger: everything this clone knows
refs/register/sessions/<ss>/<session id>              a session's snapshots held locally   (<ss> = first two hex of the session ID)
refs/register/remotes/<remote>/ledger                 the ledger last fetched from, or pushed to, that remote
refs/register/remotes/<remote>/sessions/<ss>/<id>     a session ref as last seen on that remote
```

On a remote, only `refs/register/ledger` and `refs/register/sessions/<ss>/<session id>`.

Only gitregister moves `refs/register/ledger` in the store, and only forwards. A fetch writes under `refs/register/remotes/` and nowhere else.

### 4.3 Ledger

A ledger is a chain of commits whose tree is a set of records (FORMATS §3):

```
format
links/<cc>/<commit id>/<record id>          Link         one observation that a session produced or contributed to a commit
voids/<cc>/<commit id>/<record id>          Void         withdraws the links between that commit and a session (FORMATS §3.2)
sessions/<ss>/<session id>/<record id>      SessionEntry describes one snapshot of a session, without any free text
tombstones/<ss>/<session id>/<record id>    Tombstone    a purged session, or one scrubbed snapshot
```

**Identity and observations.** A record's path ends in the hash of its bytes, so a path fixes its content. Two observations of the same link (same commit, session, kind and origin) with different evidence or time are two records; readers group them into one logical link and show the union of the evidence (REQ-LINK-004). Before it writes an observation, gitregister looks at the pair (FORMATS §3.2). An observation by a hook or a scan is not written when the pair has a Void, or when the ledger already has a record of the same logical link whose evidence includes all of the new evidence. A person's `link` is not written when the pair already has a `manual` link that counts; on a withdrawn pair it writes the `manual` links that answer the open Voids. So hooks, scans and repeated drains do not grow the ledger with repeats, and a correction is never mistaken for one.

**Merge.** A tree is a map from path to blob. The merge of two ledgers is the union of the maps. Two different blobs at one path cannot both be valid (at most one has that hash), so this case is an integrity error that stops the merge and is reported, not a conflict to resolve (kernel property K3). A merge commit has both heads as parents.

**Append-only rule.** For every ledger commit `C` and every parent `P`, each path of `P` is in `C` with the same blob. `verify` checks this over the history (§5.8).

**The three ledgers.** The local ledger holds everything. A remote's ledger holds what was published there. Publishing to a remote makes a new commit on top of the remote's ledger whose tree is the remote's records plus the local records that are eligible for that remote (§5.5). The local ledger then merges that commit, so it stays a superset of every remote ledger it has seen.

### 4.4 Sessions

A session ref points to a commit with no parents whose tree is a set of snapshots (FORMATS §4):

```
format
snapshots/<snapshot id>/manifest      what was captured: provider, times, counts, transcript size and hash, the snapshots it replaces, title
snapshots/<snapshot id>/transcript    the redacted transcript
```

The ledger, not the session tree, says which snapshots of a session are current (FORMATS §3.3): each snapshot has a SessionEntry, an entry's `replaces` names the snapshots it continues, and tombstones remove content. A session tree holds the current snapshots whose content its writer has. Merging two trees of a session is the union of their snapshots, kept only where the ledger has the entry and the snapshot is current. The result is the same in any merge order, because the entries that decide it are in the ledger, which only grows: a clone that still holds an old snapshot cannot bring it back, and a current snapshot whose content is missing is shown as unavailable. A reader takes the current snapshot with the most transcript bytes, then the smallest ID (one with conflicting entries after all others, FORMATS §3.3), and says "diverged" when more than one is current (REQ-CAPTURE-005).

Session refs are replaced, not appended to: each update is a new parentless commit, written with an expected old value. History of what was captured when is in the ledger, which is what `verify` compares content against. Replacing keeps a session's storage equal to its current snapshots and lets `purge` and `scrub` drop old content from the ref at once (DECISIONS D14).

The normalized AgentSession v1 record is not stored. It is computed from the stored transcript by the adapter when a command needs it (REQ-CAPTURE-006), so redaction has one input and there is no second copy to keep consistent.

### 4.5 Configuration and local state

Git configuration of the code repository:

| Key | Default | Meaning |
|---|---|---|
| `register.<remote>.share` | `none` | `none`, `ledger`, or `all` (ledger and transcripts): what `sync` may send to that remote (REQ-SYNC-001/002) |
| `register.<remote>.commits` | the remote itself | The remote whose branches and tags decide which commits count as published for this remote (§5.5). Set for a remote that holds records and no code |
| `register.<remote>.fetch` | `false`; set by `share` and `fetch` | Whether `sync` fetches the ledger from that remote |
| `register.<remote>.auto` | `false` | Run `sync` for that remote in the background after a push to it (REQ-SYNC-008) |
| `register.trailer` | `false` | REQ-LINK-005 |
| `register.maxTranscriptBytes` | `134217728`; from 1 to 267386880 (255 MiB: one answer of Git is read up to 256 MiB) | REQ-STORE-005 |
| `register.redact.literal`, `register.redact.env` | none (multi-valued) | REQ-REDACT-003 |
| `register.exclude` | none (multi-valued pathspecs) | REQ-PRIV-004 |
| `register.sign` | follows `commit.gpgsign` | REQ-LEDGER-004 |
| `register.strict` | `false` | REQ-CAPTURE-008 |
| `register.forge` | detected | `github`, `gitlab`, `none` |

`<git common dir>/register/state/` (all rebuildable or re-enterable; canonical JSON, each with a version):

```
sessions/<session id>       what the agent hooks told us: session key, transcript path, working directories, first and last event time
facts/<session id>          what the link decision needs of the transcript at its last capture: parent, times, edited paths, shell calls (a cache, §5.2; FORMATS §6)
tried                       how often the handling of an event failed (§5.1)
captured/<session id>       source path, size and modification time at the last capture, a name for the redaction rules used, the snapshot it produced, and whether that snapshot is the file byte for byte (a cache, §5.3)
sharing/<session id>        `never` (`private`) or `allow` (`allow`); absent means the default: shared, except a session of mixed scope
index/                      which commits each session is linked to, built from the ledger commit it names; rebuilt when the ledger moved
remotes/<remote>/trusted    the last ledger commit accepted from that remote (REQ-LEDGER-005)
remotes/<remote>/consent    the fetch and push URLs the remote name resolved to when the user enabled sharing (§5.5)
remotes/<remote>/pushed     present when a push to that remote was attempted and no sync has run since
remotes/<remote>/error      the last refusal, with its time (REQ-SYNC-005)
remotes/<remote>/sessions   session refs known to be on that remote, with the commit last pushed or fetched
purging/<session id>        remotes on which a purge or scrub is not finished
verified                    the ledger commit up to which history has been verified
paused                      present while capture is paused
since                       when `init` first made the register here: the default bound of `scan` (§5.10)
```

`<git common dir>/register/log` and `log.1` (at most 256 KiB each; a full `log` becomes `log.1`) hold one line for each failure: `<seconds since 1970> <operation> <kind> [<name>=<number>]… [<kind of ID>=<ID>]…`. The operation is a name in the source code, the kind is one of a closed set, and an ID is hex digits; the type of an entry has no place for text that was read from anywhere (REQ-NFR-006).

## 5. Flows

### 5.1 Events and the drain

Hooks do one thing: write an event file and start `gitregister drain` detached, with its standard streams closed (REQ-CAPTURE-009, REQ-NFR-004).

| Event | Written by | Content |
|---|---|---|
| `session` | agent hooks (start, stop, end) | provider, native session ID, transcript path, working directory, time |
| `commit` | `post-commit` | worktree, commit ID, time, the agent markers found in the hook's environment, each with the session it names if it names one (§5.2) |
| `rewrite` | `post-rewrite` | worktree, `amend` or `rebase`, the old→new pairs from standard input, time |
| `pushed` | `pre-push` | remote name, time. It says only that a push was attempted |

**Events are not synced** (DECISIONS D39). A hook writes its event file completely and under a name that nothing else has, but does not ask the disk to flush it, and the same holds for the message file that `prepare-commit-msg` replaces. A full flush costs about 5 ms on macOS for each file, a quarter of what a hook may take (REQ-NFR-004), and it would make the event more durable than the commit it tells of, which Git itself does not flush that way. After a power cut the newest events can be missing, empty or cut short: a damaged one is set aside in `events/failed/` like any damaged event, and `scan` finds the sessions and commits that no event told of. The state files that the drain writes (`session-state`, `captured/`, `facts/`, `tried`) are replaced in one step and not synced either: each is made again from the store and the transcripts when it is missing or damaged, and 1,000 sessions captured at once spent 22 of 25 seconds in these syncs. What the store holds is written by Git with Git's own care, and the files that a person's command writes (`paused`, `sharing/`, the configuration) are synced as before.

**Drain.** Take `lock` (wait a bounded time; if it stays busy, exit: the holder or the next drain will take the events). Read the `session`, `commit` and `rewrite` events (FORMATS §6 gives the order). Turn them into one plan: link records, session captures, state updates. Then write, in three steps:

1. **Objects.** One `git fast-import` run creates every blob, tree and commit of the plan. Its commits go to refs under `refs/register/tmp/`, which nothing reads; `fast-import` does not move a real ref. Such a ref is named `refs/register/tmp/<nanoseconds>-<process>-<number>/<session ID or "ledger">`: when the attempt started, in nanoseconds since 1970, the ID of the process, and which attempt of the process it was, each a decimal number without a leading zero.
2. **Refs.** One `git update-ref --stdin` transaction moves `refs/register/ledger` and each session ref to its new commit, each with the old value the plan was computed from, and deletes the temporary refs. Git takes all of the locks before it changes any ref, so a transaction that cannot go through changes nothing. The one exception is a Git that is killed while it carries the transaction out: it moves the refs one after another, so some can be at their new value while others are still at their old one. Each value is valid by itself, and the next writer finishes the work (below; DECISIONS D29).
3. **State and events.** State files are replaced atomically. A state file of a newer version is never replaced (FORMATS §6): the drain and `import` work as if they had no cache, and write none for that session. An event is deleted only when what it asked for is true of the store: its links are in the ledger (or need not be written, §4.3), and its capture has both its SessionEntry in the ledger and its snapshot in the session tree, or is no longer current. A `commit` event also stays, for one day at most, while a session that is open in its worktree (a `session` event and no `end` after it) has a transcript that stops before the commit: its links are decided again when that transcript has grown (§5.2).

What the drain does with what it cannot handle: an event file that cannot be read or is no event is set aside in `events/failed/` at once (it is kept there, and `status` counts it); a `tried` file that cannot be read is treated like one of a newer version, so nothing is counted and nothing is overwritten; a session whose tree in the store is of a newer format (FORMATS §4) is not captured and its event is settled like one for a transcript that was refused, with one line in the log, because trying again cannot help until the program is updated. A ledger of a newer format (FORMATS §3.0) stops the drain before any event is tried: every event waits, no try is counted and nothing is set aside, because nothing is wrong with the events, and the log gets one line. While capture is paused the round keeps every `session` event and captures nothing; that is decided in `core` like every other fate of an event.

A drain asks Git a fixed number of questions however many sessions it looks at: whether the snapshots of unchanged transcripts are still current is one read of the ledger for all of them, and whether they are here is one Git process for all of them. A session with a hundred sub-agents is looked at after every answer of the agent, and most of its files have not changed.

A crash anywhere leaves events in the queue, and the next drain works from the store as it is: it adds what is missing, whichever half that is. A SessionEntry without its snapshot, or a snapshot without its entry, is completed and not taken as done; temporary refs left behind are deleted; and the operating system releases `lock` when its holder ends, however it ends, so there is no stale lock to find or take over (REQ-STORE-007, DECISIONS D26). `repair` does the same on request.

**The lock covers Git** (DECISIONS D31). Every Git process that writes to the store (`fast-import`, `update-ref`, `gc`, and the transport's writers in M4) is given the open lock itself, so the operating system keeps the lock until that Git has ended, also when the gitregister that started it was killed first. Whoever holds `lock` therefore knows that no earlier writer of any kind is still at work.

**Leftovers.** A writer that holds `lock` first removes what a killed writer left in the store, whatever its own plan is about: temporary refs, every `*.lock` file under `refs/register/`, `packed-refs.lock` and `packed-refs.new`, unfinished packs and objects (`tmp_*`, and `.keep` files that `fast-import` wrote, known by their content; a `.keep` file of anybody else stays), the files of a `git gc` that was killed (`.tmp-*` beside the packs, `gc.pid` and `gc.pid.lock`, which would make every later `gc` refuse), and the crash reports of `fast-import`, which hold parts of its input and are removed unread. On a file system without locks nobody can know that a writer has ended (DECISIONS D35). Two drains at once would also fold the same session state from different views of the queue, and the later write would undo the earlier one after its events are gone; Git's own check of a ref's old value protects the store, not these files. So a drain there announces itself first (DECISIONS D41): it creates a file with a name of its own in `state/drains/`, lists the directory, and ends without touching anything when it sees a file of another drain that is younger than one hour. Its own file goes when it ends, and one that a killed drain left goes by age, like every other leftover with a name of its own. Two drains that start in the same instant both give way; the events wait for the next hook or the next reader, which is the ordinary case of a busy lock. There, what has a name of its own that no later writer takes again (temporary refs, unfinished packs and objects, `fast-import`'s `.keep` files and crash reports) is removed when it is older than one hour. The `.tmp-*` files of a `gc` have names of their own and go by age with them. What has a fixed name (`*.lock` under `refs/register/`, `packed-refs.lock`, `packed-refs.new`, `gc.pid`, `gc.pid.lock`) is never removed by a writer there: between looking at such a file's age and removing it, another writer can have removed the old file and made its own at the same name, and no age protects that one. Only `repair --nothing-running` removes them: with that option the person says that no other gitregister or Git command is at work in the repository. Until then a write that meets a stale Git lock fails with a message that names that command, and `status` and `doctor` show it; nothing is lost, because the events stay in the queue. Git itself never removes a stale lock either.

Every ref under `refs/register/tmp/` is the register's, but a writer removes only those whose name is one that this version gives a temporary ref. One with any other name (`refs/register/tmp/other`, a name that is no text) may be a newer version's: no writer removes it, `doctor` and `repair` count and mention it, and `repair --nothing-running` removes it, with or without locks.

"Without locks" is what the operating system says when it is asked for the lock and answers that the operation is not supported. Any other failure to take the lock (no memory for it, an interrupted call, an error of the disk) is a failure of the write, which is tried again like every failed write: a writer never goes on without the lock because of an error that another writer on the same file system might not get.

**Packing** (DECISIONS D30). Git's automatic maintenance is off in the store (§7.1), so that no Git starts a background process inside somebody's commit, and each write adds a few loose objects (six for one link). The detached drain packs (the one a hook starts; a drain that a command runs before it reads does not): after it has written, and while it holds `lock`, it runs `git gc --auto` in the store, in its own foreground, with Git's own thresholds given on the command line (about 6,700 loose objects, 50 packs) and unreachable objects kept for two weeks. `repair` does the same without the thresholds. No command that a person waits for packs, and `purge` and `scrub` prune on their own (§5.6).

A command that a person runs waits up to 10 seconds for `lock` and then ends with status 2 and "another gitregister command is running; try again": nothing was written, and running it again is always safe. A command that finds nothing to write takes no lock, so it also cleans nothing: what a killed writer left stays until the next write or `repair`.

The drain never uses the network. The commands that answer from the store (`show`, `sessions`, `transcript`, and the queries of M5) drain first, waiting for the lock and without packing, so the answer has what the hooks queued a moment ago; only `sync`, `fetch`, `purge` and `scrub` contact a remote. A queue with nothing to do is learned from the file system alone, with no Git process and no lock. When that drain cannot come to its end (the lock stays busy, a failure of the host, a ledger of a newer format or one whose format could not be read, an unusable setting), or ends with an event whose handling failed and will be tried again, the command still answers from the store as it is, says in one line on standard error that events wait and are not in the answer, and sets `queueNotRead` in its document (FORMATS §8): a query never gives part of an answer as the whole (§7.5). Events that a drain keeps on purpose (a commit that waits for a transcript, a worktree in the middle of a rebase, events kept while capture is paused) are not unread. `status` and `doctor` do not drain: they show the queue. `link` and `unlink` do not either: they are given their commit and their session.

Events of a worktree that is in the middle of a rebase, cherry-pick sequence or `git am` wait until it ends. When a `commit` event is processed and its commit is no longer reachable from `HEAD` or any ref, the event is dropped: this is what an aborted rebase leaves (REQ-LINEAGE-001).

A failed event (unreadable transcript, a Git error) is logged, tried again by the next two drains (`state/tried` counts), then moved to `events/failed/` where `status` shows it and `repair` retries it.

### 5.2 Link decision

One pure function in `core`, used by the drain, by session end and by `scan` (REQ-LINK-008). Input:

- the commit: ID, time, worktree, changed paths (against its first parent), and for each changed path the time of the previous commit that changed it;
- the agent markers in the committing process, each with the native ID of the session it names, if it names one (empty for `scan`);
- for each session known to have worked in that worktree: its provider, the session that started it if there is one (FORMATS §3.3), the times and absolute paths of its file edits, and the start and end times of its shell tool calls, all taken from its transcript by the adapter. The time of an edit is the start of its tool call (the end when the transcript has no start): with the end, an edit and a commit made by one call would put the edit after the commit.

| Evidence | Holds when |
|---|---|
| `tool-commit` | One of the session's shell tool calls ran in this worktree with call start ≤ commit time ≤ call end, and either the call's command has the word `git` followed, anywhere later, by one of the words `commit`, `merge`, `cherry-pick`, `revert`, `rebase`, `am`, `pull` or `stash` (words are split at whitespace and at `;`, `&`, `|`, `(`, `)`, quotes and backticks), or the call's output contains the first 7 or more characters of the commit ID. This is a heuristic and is named as one: a command that only mentions those words qualifies, which is why the tag alone never makes a link when two sessions qualify. If this holds for more than one session, it holds only for those whose output has the commit ID; if that is still more than one, it holds for none |
| `env:<provider>` | The committing process carried that provider's marker (for example `CLAUDECODE=1`), the session is of that provider, and either `tool-commit` holds for it, or `tool-commit` holds for no session of its family and it is the root of the only family of that provider working in the worktree at that time. A family is a session with the sessions it started, and those they started (REQ-CAPTURE-010); a session works in the worktree at a time that lies between its first and its last entry there, ends included |
| `files:<n>` | `n` ≥ 1 changed paths were edited by the session in this worktree, after the previous commit that changed the path and not after this commit |

| Result | Condition |
|---|---|
| `agent` | `env:<provider>` or `tool-commit` holds |
| `assisted` | Neither holds, and `files:<n>` holds |
| no link | Otherwise (REQ-LINK-007) |

What the evidence does and does not establish is part of the contract. `env` and `tool-commit` say that the commit came out of a command the session ran: a marker in the committing process, or a Git command of the session at that moment. An agent that merely had a long command running (a test run, a build) while a person committed in the same worktree gets neither, because that command does not name `git` and the person's shell has no marker. `files` is weaker and says only what it counts: the session edited those files since they were last committed. A person may have changed them again before committing, so `assisted` reads as "this session worked on these files", not "wrote this commit", and every output shows the evidence next to the kind (REQ-LINK-006).

A sub-session is a session like any other here: `tool-commit` and `files` hold for the session whose own transcript has the call or the edit, so a commit that a sub-agent made is linked to the sub-agent's session, and outputs name the session that started it beside it. Only the marker, which says which program committed and not which of its sessions, goes to the root of the family.

**A marker that names its session** (DECISIONS D33). Some programs put the ID of the session into the environment of every command it runs, beside the marker (Claude Code: `CLAUDECODE` with `CLAUDE_CODE_SESSION_ID`; Codex: `CODEX_THREAD_ID`, which is marker and name in one). The hook records that ID when it is a valid native session ID, and nothing otherwise. When a marker names a session and that session is among the sessions given, `env:<provider>` holds for that session and for no other session of the provider, whatever `tool-commit` says. When the marker names none, or names a session that is not among those given, the row of the table decides as it does for a marker without a name. One table in `core` says, for each provider, which variable marks and which names; nothing else reads the environment for this.

**A named session that is not here yet** (DECISIONS D42). When the marker names a session of which the register has neither a snapshot nor an event, the drain looks for its transcript by that ID in every folder where the agent keeps transcripts (§7.2), not only the one of the commit's worktree: a session that was started in another directory and committed here has its file there. What it finds is captured like any session. If it finds none, the commit waits as it does for a transcript that is behind (below, decided again), until a session with that ID is captured or the commit's day is over. The marker says that a session exists, and a decision without it would lose the link for good.

What the table leaves open is settled as follows.

- **Place.** A path belongs to the innermost worktree of the repository that contains it, so a call or an edit in a worktree that lies inside this one (for example under `.claude/worktrees/`) is not in this one; the caller gives the other worktrees. A path that is relative or has a `..` component is no evidence.
- **What is read.** The link decision reads a transcript as it is stored, after redaction: what the hook, a later drain, `scan` and `verify` decide from is the same bytes, and nothing that was redacted can come back through a file of local state. A redacted path or commit ID is evidence for nothing.
- **Output.** Of a call's output the link decision gets only what it looks at: the words of 7 to 64 hexadecimal digits, at most 4,096 for a call (more make the session's facts incomplete). No other text of a transcript is kept beside the stored transcript itself.
- **Files of a shell call.** A program that reports which files a shell call changed can say that it cannot tell them from the changes of others (Claude Code: `bashEditDiff` with `shared: true`, which is written when sub-agents work in the same directory at that time, or with `unavailable: true`). Such a report names no file for the link decision, and neither does one whose list was cut short; the session's edit calls still do.
- **Time.** A call that has no end in the transcript counts as running until the session's last time. The adapter gives a call without a result the time of the next prompt after it as its end, when there is one: a new prompt means that every earlier call is over, so a call that was interrupted in the morning does not claim the commits of the afternoon. A call with only one of its two times counts at that time. An edit without a time counts for nothing. The commit ID is looked for only in the output of a call that was running at the commit's time: a later `git log` does not claim the commit.
- **At work.** A session works in the worktree between its first and its last edit or shell call there; other entries have no place.
- **Decided again.** A decision made right after the commit often reads a transcript in which the committing call is still open, without end and without output, or which stops before the commit. `tool-commit` may then not hold yet. The drain therefore decides a commit again whenever a later capture of a session that was open in the worktree made a new snapshot, until the transcripts of those sessions reach past the commit or one day has passed (§5.1). When the day has passed the commit is decided one last time, and in that decision nobody is waited for: evidence that was held back is recorded as the table gives it, also when a session that never ended (one that crashed counts as open) still stops before the commit. So a capture that a rebase or a failure kept from counting is made up for, and a session that committed does not lose its evidence to one that will never say more. Between two decisions a waiting commit costs nothing: the drain reads no transcript and asks Git nothing for it until there is news (a new snapshot of a session that is open in the worktree, the end of such a session, a decision that failed, the day's end), and `state/tried` says which waiting commits were decided (FORMATS §6). Evidence that is found later adds a link record and never takes one away. For that reason the drain does not yet record a `tool-commit` that rests on the words of a command alone (the output does not have the commit ID) while another session that is open in the worktree has a transcript that stops before the commit: that session may be the one that committed, and its output would take the evidence from the first.
- **Not without its session.** A commit is not decided in a round in which a session that can have made it could not be read (its file was unreadable, or Git failed) and is tried again for an event of its own, or in which the state file of a session that has an event could not be read. The handling of the commit fails with it and is tried again (§5.1): nobody decides again about a commit whose event is gone, so deciding without that session would lose its link for good. A session that is still open is waited for by the rule above until the commit's day is over, and then counts here too. A session without an event of its own holds no commit up, because it may never be readable again.

`scan` adds the evidence `scan` and uses the committer time, so its results say that they were found afterwards. Each row and each boundary (equal times, the same relative path in two worktrees, two sessions at once, two overlapping shell calls, a long-running command without `git` during a person's commit, a path edited before an intervening commit, more than 99,999 paths) has a table-driven test.

`prepare-commit-msg` adds the trailer (when `register.trailer` is true) only if the marker names a session, which is then the session of the trailer, and only to a message that was given on the command line and that no editor will open (the hook's source argument is `message`, from `-m` or `-F`, and Git has set `GIT_EDITOR` to `:` for the hook, which it does when it will start no editor; `git commit -m x -e` has the source `message` too), which is how an agent commits. A message that an editor will open, a merge, a squash and an amend that keeps or reuses a message (`--amend` alone, `--no-edit`, `-C`) get none: their files hold comment lines or an earlier trailer, and the hook edits no such text. `git commit --amend -m` reaches the hook exactly as a new commit does and gets the trailer: the agent wrote that message and made that commit. While `MERGE_MSG` exists in the Git directory no trailer is added, whatever the source: a cherry-pick, a revert and each step of a rebase call the hook with the source `message` too, and the commit they make is somebody else's work that an agent only moved; the commit that concludes a merge or a stopped pick goes without the trailer for the same reason (its link is decided from the `commit` event like any other). The message file is replaced in one step and keeps its mode. A marker without a name adds no trailer, because nothing then says which session committed. The hook reads the environment and one configuration value, and nothing else; a message that already has this trailer is left as it is.

### 5.3 Capture

Triggered by `session` events with phase stop or end, by a commit that links to the session, and by `scan` and `sync`.

**A session that only a marker names** (DECISIONS D33). When a `commit` event's marker names a session for which `state/sessions` has no transcript path, the drain looks for the file where the adapter says such a session lies: a pure function of the provider, the native ID, the worktree and the agents' directories, which gives at most 16 paths or directories with a name pattern (Claude Code: `<session ID>.jsonl` in the directory of `projects/` that is named after the worktree; Codex: `rollout-*-<thread ID>.jsonl`, or the same name with `.zst` after it, in the directories of the day that the thread ID itself states, the day before and the day after; a thread ID that states no time is looked for by name alone; the later files of a thread, `rollout-*-<thread ID>_*.jsonl`, are looked for in every day directory from the day before the thread's own to the day after today, at most 1,000 days, which is beyond the 16 places and is the one exception to them). A file that is found is treated as if a `session` event had named it; the adapter still decides from the file's content whether it is that session. So a commit that an agent made is captured where the agent's own hooks are missing or were never trusted. Nothing else is looked for at commit time; `scan` finds the rest.

**Sub-sessions** (REQ-CAPTURE-010). An adapter says, as a pure function of a transcript's path and its first lines, where the transcripts of the sessions it started lie (Claude Code: the files `agent-*.jsonl` in `subagents/`, and in each directory `subagents/workflows/<name>/`, of the directory named after the session, beside the session's file; Codex: rollout files whose first line names this session as the one that started them). Whatever captures a session captures those too, each by the steps below as a session of its own, with at most 1,000 per session and 16 levels; more are counted and reported, not captured. `import` captures the one file it is given.

1. If the ledger has a purge tombstone for the session, stop: a purged session is never captured again.
2. Read the transcript file up to the size limit. Larger: refuse whole (REQ-STORE-005).
3. Parse it with the adapter's tolerant reader. Collect facts: provider and model, times, counts, edits and tool calls, title, and whether any entry worked outside this repository's worktrees (scope `mixed`). An entry works where its directory is and where the files lie that it wrote; each place is compared by its resolved name and by the name as written. A transcript that names no directory at all is `mixed` too: nothing shows that it stayed inside, and so is one whose reader left edits out. Two kinds of place say nothing about the scope, neither way (DECISIONS D37): the agent's own directory, as the adapter names it (Claude Code: its configuration directory, where it keeps plans, memory and task lists; Codex: its home directory), and the temporary directories of the system (`/tmp`, `/var/tmp`, the directory that `TMPDIR` names, each also by its resolved name). A place inside a worktree is inside, wherever the worktree lies, and a place is judged by where it really leads: a file under such a directory that is reached through a link to another project is work there. In the agent's own directory, `worktrees/` is a place like any other, because agents keep checkouts of projects there. An agent's directory that is the person's home directory or lies above it, or that a worktree of this repository lies under anywhere but in its `worktrees/`, is not one for this rule (a variable can name any directory as the agent's; a worktree in `worktrees/` is where the agent itself puts one, and takes nothing from the rest of the directory). A temporary directory that a worktree of this repository lies under is not one for this rule either: there it is where the work is, not scratch space, and a second repository beside the first makes a session `mixed` as anywhere else. At least one directory of the session must still lie inside a worktree.
4. Redact (§6). The result is the only value the blob writer accepts. If it breaks a limit of FORMATS §5, refuse whole.
5. **Nothing new?** Stop without a new snapshot in two cases. (a) A current snapshot of the session has this transcript's size and SHA-256: the ledger alone answers this, so the answer survives the loss of local state. If the store lacks that snapshot's content (an interrupted write, §5.1, or a clone that never fetched it), write the content now; no record is added. (b) The store has a current snapshot's transcript and this transcript is a prefix of it: the source went back to an earlier state of itself, and the longer capture already holds every byte.
6. **What it replaces.** The new snapshot replaces each current snapshot that it continues, at most 16, smallest IDs first:
   - by content: the first `bytes` bytes of the new transcript have the SHA-256 that the snapshot's entry states (the old transcript is a prefix of the new one). One pass over the new transcript checks all candidates;
   - by local knowledge: `captured/<session id>` says this clone made that snapshot from the same source file and stored the file byte for byte (nothing was redacted then), and the first bytes of the file now have that snapshot's SHA-256. This covers a capture after the redaction rules changed, where the stored bytes are no longer a prefix of what is stored now.
   A source file that was rewritten, so that neither transcript is a prefix of the other, continues nothing: its capture stands beside the earlier one and the session is shown as diverged, so the earlier transcript is not lost.
7. Build the manifest; its hash is the snapshot ID. If the ledger already has an entry for that ID, stop: this exact capture was made before, whether it is current, replaced or scrubbed, and a snapshot ID is never used for a second capture.
8. Plan: the new session tree (the current snapshots after this capture whose content is local, plus the new one), a parentless commit for the session ref, and a SessionEntry in the ledger. The drain writes both refs in one transaction (§5.1).
9. Update `captured/<session id>`.

`captured/` only saves work and supplies the second rule of step 6. A source file with the path, size and modification time of the last capture, under the same rules, whose snapshot is still current and here, is not read again; the time is not recorded when the capture ran within two seconds of it, as Git treats its index. No digest of bytes before redaction is written anywhere: beside the stored transcript it would let somebody who reads `.git` test guesses of a short secret. For the same reason the rules have a name only when the user named no secrets. So a session in which something was redacted is shown as diverged after a change of redaction rules, as it is when `captured/` is lost; `scrub` settles that.

Sessions matching `register.exclude`, and all sessions while `paused` exists, are skipped at step 2. An excluded session is no candidate of the link decision either: no link names it, also when a marker does, because a link is a record that is shared. A changed file is compared by its name as the transcript has it and by its resolved name at the time of the capture (symbolic links followed, also ones whose target is gone, at most 40). Two things this cannot see, and the documentation says so: a link that was changed after the session wrote through it, and a second hard link to an excluded file under a name that is not excluded.

### 5.4 Rewrites

| Workflow | What Git gives us | Behaviour |
|---|---|---|
| `commit --amend` | `post-rewrite amend`: old → new | Each link of the old commit is copied to the new one as `rewritten`, origin = old |
| `rebase`, including reorder, reword, autosquash | `post-rewrite rebase`: each old → new | Same |
| Squash or fixup inside a rebase | Several old commits map to one new commit | The new commit gets the links of all of them |
| Split inside a rebase | The old commit maps to the last new commit; the other new commits arrive as `commit` events | Events wait until the rebase ends; then the link decision runs for each new commit, and the old commit's links go where Git says. `resolve` lists the rest as candidates |
| Aborted rebase or cherry-pick | No `post-rewrite`; the temporary commits become unreachable | Their events are dropped (§5.1). Nothing is published for them in any case (§5.5) |
| `cherry-pick`, `revert` | A `commit` event for the new commit | The link decision applies (an agent that ran the cherry-pick gets `agent`). Otherwise the fallbacks: trailer, then patch-equivalence candidates |
| `merge --squash` | Nothing | `git register resolve <commit> --from <range> --write` records `derived` links from the commits of the range |
| Squash or rebase merge on the forge | Nothing locally; the source commits may be gone | Trailer fallback when the forge kept the messages; `forge sync` records `derived` links and reports source commits it cannot find |
| History rewriting tools (`filter-repo`) | Usually nothing | `resolve --from`, or patch-equivalence candidates |

Patch equivalence maps a patch ID to a set of commits, never to one. Git's stable patch ID ignores whitespace, so two different changes can share an ID; results are shown as candidates and never satisfy a policy (REQ-LINEAGE-003).

### 5.5 Sync

**What a remote may receive.** `register.<remote>.share` is `none`, `ledger`, or `all` (ledger and transcripts). A transcript goes only to a remote that has its SessionEntry, so the ledger on a remote always describes the transcripts on it, and that ledger is what authorizes, replaces and tombstones them. A team that wants links beside the code and transcripts behind tighter access uses two remotes: the code remote with `ledger`, and a second repository with `all` whose `register.<remote>.commits` names the code remote (REQ-SYNC-002).

**Consent is for a destination.** `git register share <remote>` shows the fetch and push URLs that the name resolves to in the code repository (after `insteadOf` and `pushurl`, all of them) and stores them in `remotes/<remote>/consent`. `sync` resolves them again; if they differ it sends nothing to that remote and says that `share` must be run again (REQ-SYNC-001). The consent also records the level and the `commits` remote that were shown: a level that is later raised in the configuration, or another `commits` remote, needs `share` again; a level that is lowered there applies at once. A remote configured as a mirror is refused. Two more are refused, by `share` and again by every `sync`, which then publishes nothing there and names the setting (DECISIONS D45): a remote one of whose fetch refspecs maps a name under `refs/register/` (after a push Git writes the ref that such a refspec asks for into the code repository; it would name a commit that only the store has, and `git gc` and `git log --all` there then fail; `push` has no option against it, while fetching is safe and goes on), and a remote one of whose URLs uses the `ext::` or `fd::` transport (Git hands the program the object-directory variables, and a push then reports success while the remote lacks the objects).

**Published commits.** A commit is *published for R* when it is an ancestor of, or equal to, a branch or tag head that R's `commits` remote advertises now (one `ls-remote`) and that the code repository has. Heads that are not in the code repository are skipped and counted. Remote-tracking refs are not used: they can be stale in both directions.

**Eligible for R** (REQ-SYNC-004, REQ-PRIV-004):

| Record | Eligible when |
|---|---|
| Link, Void | Its commit is published for R, its session's sharing state is not `never` (a session of mixed scope is `never` until `allow`, its links included), and its session has no purge tombstone |
| SessionEntry | Its session's sharing state is not `never` (the default for a session of mixed scope is `never` until the user runs `allow`); the session has no purge tombstone; some link of the session that is not void is on R or eligible; and the session has no pending work, unless its state is `allow` |
| Tombstone | Its session has any record on R, or one that goes in this run: an entry never arrives without the tombstone of its snapshot. A tombstone asks for a deletion and shares nothing that R does not have, so it goes whatever the sharing state is, `never` included: `private` followed by `scrub` or `purge` still removes what was published before |
| Record of unknown format | FORMATS §3.0 |

A session has *pending work* for R when one of its links that is not void names a commit that the code repository has, that is reachable from a local branch or from `HEAD` of any worktree (a detached `HEAD` included), and that is not published for R. Its transcript describes that work too, so its new snapshots wait until the work is pushed (or dropped, unlinked or explicitly allowed). Snapshots that were published earlier stay. `private <session>` therefore keeps everything about a session local: its links as well as its transcript.

A session is of mixed scope when any of its entries that this version can read says so, not only the current one: a later or a false entry can make a session more private, never less. The entry of a scrubbed snapshot is a record like any other (it holds no text and still counts for replacement); its content is never sent.

A sub-session (FORMATS §3.3) goes with its root. For the rules of this table and for pending work, the links of its root and of every session between count as its own, so the transcript of a sub-agent that only read and reported is shared when the session that started it is; and where the user set no sharing state for it, the state of the nearest session above it that has one applies, so `private` on a session covers what it started. A sub-session under a session of mixed scope waits with it. Where entries disagree about the parent of a session (only a false entry does that), sharing takes the most private answer over every parent that any entry states, and a parent without an entry in the ledger still passes its `private` on: whoever may push to a remote cannot free a session from a `private` one above it by adding an entry. What a purged session started is held back.

For each remote with `fetch` or `share` enabled:

1. **Look.** `ls-remote` the remote for `refs/register/ledger` and, when its `commits` remote is itself, its branch and tag heads (otherwise a second `ls-remote` of the `commits` remote). The answer is read by whole ref names: a pattern of `ls-remote` also matches the end of a longer name (a branch called `refs/register/ledger` is listed as `refs/heads/refs/register/ledger`), and its exit status says nothing about the ledger.
2. **Fetch.** If the ledger moved, fetch it. The objects go to the store and no ref is written (see Transport). The store must then hold the fetched ledger by itself, and Git does not see to that: what the code repository already has is left out (a record with the same bytes as a file of the project; a ledger that somebody fetched into the code repository by hand). So before it validates, gitregister checks that the fetched commit is whole in the store alone and, where it is not, copies the missing objects from the code repository into the store, within the limits of §7.2.
3. **Validate.** The fetched ledger must descend from `remotes/<remote>/trusted` (REQ-LEDGER-005). Its new commits must only add records, and each new record must be valid or of unknown format (FORMATS §3.0), at the path of its hash, and within the limits of §7.2. Otherwise nothing is merged, no ref is written, the error is recorded, and `sync` goes on to the next remote. A remote whose ledger is gone although one was trusted is reported as *missing*, not treated as empty; `sync --restore <remote>` publishes the last trusted ledger and the session refs again, and `sync --accept <remote>` accepts a replaced or missing history as the new start.
4. **Merge.** Write `refs/register/remotes/<remote>/ledger`. Union the fetched tree into the local ledger (a commit with both parents). Move `trusted`. Apply tombstones: delete local snapshots that were purged or scrubbed elsewhere, and say how many voids and tombstones arrived from this remote. A second, different entry for a snapshot does not stop the merge (the union never fails, REQ-LEDGER-002); it is reported here and by `verify`, and FORMATS §3.3 says how readers contain it.
5. **Select** the eligible records that the remote lacks, and the snapshots to send: with `share` = `all`, each current snapshot whose SessionEntry is on the remote or selected, whose session may be shared now (the SessionEntry row above, checked again: an entry that was published before the user ran `private` does not carry later content with it), whose content is local and that the remote's session ref does not hold. `sync --dry-run` stops here and prints all of it: each record, each session with its snapshot, size and redaction count, what is held back and why, and the destination URLs (REQ-SYNC-003). So that the dry run announces nothing that step 7 then refuses, the state of each session ref on the remote is known before the selection: no ref, a tree that can be read (with the snapshots it holds), a tree of a newer version, or an invalid tree. A newer tree holds the session's content back here already, with that reason; an invalid tree does not, because the push replaces it. A ref that step 7 will rewrite or delete with nothing to send is listed as an item of its own. Records of unknown format count from both ledgers, the remote's and the local one merged with it: one that only this clone has is not sent, and still nothing is decided over its session. When work is pending, the reason gives its count over at most 64 sessions.
6. **Publish the ledger.** If records are selected: make a commit whose parent is the remote's ledger and whose tree is the remote's records plus the selection, signed when required (REQ-LEDGER-004). Push it to `refs/register/ledger` with the fetched commit as the expected old value. If the remote moved (see Transport for how that is told), go back to step 1, at most five times. If the remote refuses for another reason, record it in `remotes/<remote>/error` and stop for this remote (REQ-SYNC-005). On success, merge the pushed commit into the local ledger.
7. **Publish transcripts**, only after step 6 succeeded or had nothing to do, so an entry is on the remote before its transcript. For each session with a snapshot to send, and each session whose ref on the remote holds a snapshot that the remote's ledger no longer calls current (replaced, scrubbed or purged), also when nothing is selected: fetch the remote's session ref if it differs from what was last seen, build the tree of the snapshots that are current by the remote's ledger and present on either side, and push it with the remote's value as the expected old value. A session with a purge tombstone is never pushed, and a ref with nothing left to hold is deleted. Removing is not sharing: the ref of a session that is now `never` is still rewritten or deleted when it holds what is no longer current, and nothing is added to it.

   Four cases where step 7 holds back (FORMATS §3.0, §3.3, §4):
   - *The remote's tree holds a snapshot that the ledger, as fetched in this run, has no entry for at all.* An entry is on a remote before its transcript, so the ledger has moved since step 1: go back to step 1 (this counts as one of the five tries). Only when the remote's ledger has not moved is such a snapshot described by nothing, and dropped at this write.
   - *The session has a record of unknown format among its entries or tombstones.* Its ref on the remote is not written, replaced or deleted, and none of its content is sent (the entries that this version can read are records and go by the table). A newer client may have purged or replaced what this one would upload. A purge Tombstone that this version can read still deletes the ref.
   - *The remote's tree is of a newer format.* It is left alone, unless the ledger has a readable purge Tombstone for the session: then the ref is deleted whole.
   - *A snapshot has conflicting entries.* It is not sent to a remote that does not hold it; where it is held and current, it stays.

   A tree on the remote that is invalid and not newer is reported, and replaced when this run has a tree to write for that session.

`git register fetch` is steps 1 to 4. A transcript that a command needs and that is not local is fetched from the first remote whose ledger has its entry, checked against that entry, and kept (REQ-SYNC-007).

**Auto.** `pre-push` writes a `pushed` event and, when `register.<remote>.auto` is true, starts `gitregister sync --after-push <remote>` detached. That process waits until the pushing Git process is gone (it is given the process ID; if it cannot observe the process it waits a fixed time), then runs the steps above. It needs no proof that the push succeeded: eligibility comes from what the remote advertises in step 1, so a rejected or dry-run push publishes nothing new (REQ-SYNC-008). No other command publishes: queries and the drain never do, and a `pushed` marker that nothing handled is shown by `status` and cleared by the next `sync`.

**Mirror pushes.** `git push --mirror` from the code repository deletes every ref on the remote that the code repository does not have, and that includes `refs/register/*`. gitregister cannot prevent this on a plain Git remote. `pre-push` is not told: the deletions of a mirror push are not in its input (tried with Git 2.56.1; those of `git push <remote> :<ref>` and of `--prune` are). It prints a warning that names `sync --restore` when the remote is configured as a mirror (`remote.<name>.mirror`). A mirror push that was asked for on the command line is noticed at the next look at that remote (`sync`, `fetch`, or the automatic sync after the push), which reports the ledger as missing (step 3) and names `sync --restore`. The local store still has everything that was published, so nothing is lost for good (REQ-SYNC-006, DECISIONS D45).

**Transport** (REQ-SYNC-009, DECISIONS D18). `ls-remote`, `fetch` and `push` run in the code repository, in the worktree the command was started from, under the remote's name. Git therefore uses the user's own configuration exactly as for their own pushes: URL rewrites, push URLs, credential helpers, SSH commands, conditional includes, per-worktree settings, proxies. Objects are kept out of the code repository with two environment variables:

- fetch: `GIT_OBJECT_DIRECTORY` is the store's object directory and `GIT_ALTERNATE_OBJECT_DIRECTORIES` the code repository's. With `--no-write-fetch-head --no-tags --no-recurse-submodules --refmap= --no-filter` and an explicit source ref, the fetch writes objects to the store and changes nothing in the code repository. `--no-filter` is for a partial clone, whose filter would otherwise leave the records out, with status 0; `-c fetch.unpackLimit=1` keeps the pack as it came, so that an object the code repository also has is in the store too, and the remote is told only what the store has, not what the code repository has: `-c core.alternateRefsCommand=true` (a command that names no refs) with `--negotiation-tip=<the last ledger commit of this remote that the store holds whole>`, or `-c fetch.negotiationAlgorithm=noop` when there is none yet, which downloads the whole ledger once. Without that, in a shallow clone or with a register commit under a ref of the code repository, the remote leaves out what it thinks is here. What is still missing afterwards (the code repository has the very commit that was asked for) is packed from the code repository's objects into the store by gitregister (`pack-objects` to `index-pack`), which needs no option newer than Git 2.34; `-c fetch.writeCommitGraph=false` keeps a commit-graph that covers the code repository's commits out of the store. The store never has `extensions.partialClone`. The ref in the store is written afterwards, by gitregister, and only for content that passed validation;
- push: `GIT_ALTERNATE_OBJECT_DIRECTORIES` is the store's object directory, and the refspec names the commit by its ID. Session refs use `--force-with-lease=<ref>:<expected>`, which is a compare-and-swap on the server and also covers creation (expected empty) and deletion; `receive.denyNonFastForwards` and `receive.denyDeletes` of a remote are about branches and do not stop it. An expected value takes the place of Git's fast-forward check, so the ledger commit that is pushed with one always has that value as its parent. The push runs with `--porcelain --no-recurse-submodules` and with the user's push options cleared (`-c push.pushOption=`: they are written for the user's branches, a merge request or a pipeline, not for these refs); whether a push is signed stays as the user configured it.

**What a push did** is read from the line of its ref in the `--porcelain` output, never from the exit status alone (with `push.recurseSubmodules=only` a push does nothing and ends with 0) and never from Git's words for a refusal, which differ with the version and the moment (`fetch first`, `non-fast-forward`, `stale info`, and from the server `incorrect old value provided`, `reference already exists`, `reference does not exist`, beside a hook's `pre-receive hook declined`). A push is taken when its line has a flag that says so. After any other outcome gitregister looks again (`ls-remote`): a ref that differs from the expected value means *moved*, and the run goes back to step 1; the same value means *refused*, and the remote's words go into `remotes/<remote>/error`. A remote with several push URLs gets the push at each; the result is read for each URL (one `To` block each), the remote is done only when every URL took it, and since gitregister looks only at the fetch URL, a push URL that keeps refusing is reported by its URL and is the user's to put right.

These commands run with hooks off, automatic maintenance off (not for speed alone: a maintenance run that a fetch starts repacks the store with the code repository as its alternate and drops from the store what the code repository also has), `GIT_TERMINAL_PROMPT=0` when in the background, and no other option taken from configuration than the ones named here. Hooks off means two things since Git 2.54: `core.hooksPath` set to an empty directory, which turns off hook files, and each hook that the configuration defines turned off by its name on the command line (`-c hook.<name>.enabled=false`; the names come from one read of the configuration; an empty hooks path does not stop them, and a Git that knows no such hooks takes the option without a word). gitregister's own hook commands also end at once under a Git that gitregister started: the host sets `GITREGISTER_OWN_GIT=1` on every Git process it starts, so its own `pre-push` cannot queue an event or start a sync for its own push. The hooks of the remote run as for any push. Everything else gitregister does in the store names the store with `--git-dir`.

### 5.6 Purge and scrub

**Purge** (REQ-PRIV-002): write a purge Tombstone for the session to the local ledger; delete the local session ref and its state, and prune the store; then for each remote that has a record of the session: publish the tombstone, then delete the session ref with its last seen value as the expected old value. Each remote ends as done, refused or unreachable; unfinished ones stay in `purging/` and are retried by `purge` and `sync`. From then on the session is never captured, shown or published again by this or any conforming clone (FORMATS §3.4), also when its source file is found again by a scan.

**Scrub** (REQ-PRIV-003): redact every current snapshot of the session again with the current rules, from the source file when this clone has it and it still continues that snapshot, and otherwise from the stored transcript, fetching it first if needed. A snapshot whose result differs gets a new snapshot that replaces it, and a Tombstone for the old one. A snapshot whose result is the same bytes is left alone and reported as unchanged. A current snapshot whose content cannot be obtained is tombstoned without a replacement, and the command says so. Then the session ref is replaced locally and on each remote that had it, tombstones first.

Why a later sync cannot undo either: a client pushes a session ref only in step 7 of §5.5, after it has fetched and merged that remote's ledger in the same run, and it sends only snapshots that are current by that ledger. A tombstone is published before the ref is deleted or replaced. So a clone that was offline learns of the tombstone before it can push. The window that remains is a clone that fetched the ledger just before the tombstone arrived and pushes just after the ref was deleted; its next sync, and the purger's, delete the ref again.

**Authority.** Whoever may push to a remote that a clone fetches from can add records there: voids and tombstones, and so withdraw links and remove shared session copies in that clone, as they could delete a branch; `manual` links, and so answer a void and link a pair again; and a false SessionEntry, which can hide a snapshot (FORMATS §3.3) and is reported by `verify`. A record states what was claimed, not who claimed it or in what order. They cannot remove the source transcript on its author's machine, and `sync` reports what arrived. Signed ledger commits (REQ-LEDGER-004) identify who published a commit, not who made each observation in it.

What conforming clients guarantee after seeing a tombstone: they hide the content, delete their local copy at the next sync, and never upload it. What nobody can guarantee: that copies on other machines, forge storage, Git packs not yet pruned, or backups are gone. The documentation says so, with the steps to take after a real leak (rotate the secret first).

### 5.7 Query

Drain; read the local ledger tree for the commits asked about (direct path lookups, no enumeration); decide per pair which links count (FORMATS §3.2); group those into logical links; attach the current SessionEntry of each session and its availability (local, on a remote, never captured, purged). For a commit with no link, apply the fallbacks of REQ-LINEAGE-002/003 and mark their results; a fallback never proposes a pair that is withdrawn. Read a transcript only when the output needs its content, fetching it only if the command was asked to.

### 5.8 Verify

| Result | Checked | Fails when |
|---|---|---|
| structure | Every record that the ledger gained since `verified` (every record with `--full`) | A record is not canonical, not valid for its type and version, or not at the path of its hash; a path of unknown shape; an object of the wrong type or mode; two different entries for one snapshot |
| history | Every ledger commit since `verified` (all with `--full`); each remote's ledger against its `trusted` commit | A commit removes or changes a path of a parent; a remote's ledger does not descend from the trusted one |
| signatures | Published ledger commits, when `register.sign` or `--require-signed` | A commit has no signature, a bad one, or one from a signer Git does not accept. *Not checked* when signing is not required |
| content | Each snapshot present locally that a SessionEntry added since `verified` names (each snapshot present locally with `--full`) | The transcript's size or hash differs from its manifest, the manifest's hash differs from its ID, no SessionEntry names it, or its SessionEntry is not the manifest's projection. *Not checked* for sessions with no local transcript, listed by count |

**What a check without `--full` covers.** `verify` looks at what the ledger gained since the commit in `verified`: the commits (history), the records they added (structure) and the snapshots that the added SessionEntries name (content). Everything older was checked when it was new and cannot have changed without a change of its name, because Git names every object by its content; what can still happen to it is damage to the stored bytes, a session ref that was moved by hand, and a snapshot whose entry never arrived, and those are what `--full` (and `git fsck` in the store) finds and `repair` completes. Each result line says what it covered ("since the last check" or "all of it", with the reason), so a pass is never read as more than it is. The first check, a `verified` that names no commit of the ledger, and one that is not an ancestor of the ledger's head are full checks, and say why. `verified` moves when structure, history and content have no failure: content that was not checked because no transcript is here, or because nothing is new, does not hold it back, or a clone that has only the ledger would check everything every time. A full check that fails removes `verified`, so that the next plain check is full again and cannot pass over the damage it found. A transcript that arrives after its entry was checked is checked against that entry by whatever brings it (§5.5), and again by `--full`. This is what makes a check after every fetch affordable (REQ-NFR-005: 100 new commits in under a second on a ledger of 100,000 links, where reading every record again took over two).

A record of unknown format (a newer version, or a type the reader does not know) passes structure if it meets the envelope rules of FORMATS §3.0; it is counted and reported as "newer format" (REQ-NFR-007).

### 5.9 Installation

**Git hooks** (REQ-INST-001, DECISIONS D34). Four hooks call `gitregister hook <name>` with the hook's arguments: `post-commit`, `post-rewrite`, `pre-push`, `prepare-commit-msg`. There are three ways to install them, and `init` takes the first that applies, for all four together:

1. **Own files.** `core.hooksPath` is not set in any scope, and in `<git common dir>/hooks` none of the four names exists, or each that exists is a file that only `init` wrote. `init` writes four files. Every Git runs them.
2. **Configuration.** Git runs hooks that the configuration defines (found by asking it: `git hook list` with a probe hook given on the command line, not by its version). `init` sets, in the repository's own configuration, `hook.gitregister-<name>.event` and `hook.gitregister-<name>.command` for each of the four. Git runs them before the hook file, each with its own copy of standard input, and the hook file still runs and still decides. No file of anybody is touched, whatever `core.hooksPath` says. A Git client older than 2.54 does not run them; `init` and `doctor` say so. An event key without its command key stops every commit (tried with Git 2.56.1), as does a command whose program is missing, so `init` sets the command before the event, and `uninstall` removes each hook's section in one step. For the same reason `init` and `uninstall` change the hooks while they hold `lock` (`uninstall` when the register's directory is there): an `uninstall` between the two writes of an `init` would leave exactly that event without a command. A section `hook.gitregister-<name>` is ours when its command is one that a version of `init` writes; keys that somebody added to it stay (then the two keys are unset and the section is not removed), and a section of that name with another command is somebody's: `init` says so and takes another way or stops, and `uninstall` leaves it. `doctor` names an event key without its command and the one Git command that removes it.
3. **Lines in the hooks that are there.** Neither applies (an older Git, and somebody's hooks). In the repository's own hooks directory `init` writes its files where no hook is, and adds its lines to a hook that is an executable shell script (a first line `#!` that names `sh`, `bash`, `dash`, `zsh` or `ksh`, directly or through `env`), right after that line. A hook that is anything else (a program, a script of another language, a symbolic link, a file that is not executable) is not changed: `init` prints the one line to add to it by hand, installs the others, and ends with status 1. With `core.hooksPath` set, the directory is somebody else's (other repositories, tracked files of the project, or a hook manager that writes it again), and `init` refuses unless `--shared-hooks` is given. `uninstall` is as careful (DECISIONS D44): lines in a hooks directory that is not the repository's own are removed only with `uninstall --shared-hooks`, because another repository that uses the directory may rely on them; without it `uninstall` says where they are and leaves them, and what it removed from this repository is still removed. `init` follows the same rule when it would move away from such lines to another way: without `--shared-hooks` it leaves the lines and keeps them as this repository's way for that hook (it never installs a second way beside one that is in effect, which would queue every event twice), and says so. The rule holds for each hook by itself: a hook that the directory lacks, or holds in a file that Git does not run, gets the other way, so no event is missed and none is noted twice. Lines that are damaged, or that run a program that is not there, are not in effect: `init` says that this hook is not possible, names the command that writes the lines again, and ends with status 1; a hook that this repository's configuration already holds stays there. A call that a person added to a hook, in the repository's own hooks directory or in another, is that hook's way: `init` puts nothing beside it and does not take it away, with or without `--shared-hooks`. A call is a command of the script that runs `gitregister hook <name>` (the program by its name or by a path); a comment is no call, and in a shell script neither are the words that an `echo` or a `printf` command prints, so `doctor` does not count them as an installed hook. In a script of another language the words of a printed text are taken for a call (a known limit).

`--hooks files` and `--hooks config` choose a way; `init` never leaves both in place, and running it again moves from one to the other. `--hooks config` with a Git that does not run such hooks is refused.

Whatever the way, the lines are the same shell text: they run the binary at the path where `init` found it, or else `gitregister` on `PATH`, or else nothing; they print nothing and their status is always 0 (in a configuration hook a program that is missing would otherwise stop the commit). In a hook file they stand between two marker lines; they give `gitregister` an empty standard input, except in `post-rewrite`, where they read the input, pass it on, and give the rest of the script the same bytes again. Names they define begin with `gitregister_`. The marker lines are `# >>> gitregister >>>` and `# <<< gitregister <<<`, each a whole line, and a third line right after the first says whether `init` wrote the whole file or added to somebody's (without it, `uninstall` would delete a user's file that held nothing but `#!/bin/sh`); these three lines and the first line `#!/bin/sh` of an own file stay recognisable in every later version. A script is a shell script when the last part of the path after `#!` is one of the five names, or `env` (alone or with `-S`) followed by one of them; a first line that ends in a carriage return, a file without a line end after its first line, and markers that do not pair are refused with the reason. In `post-rewrite` the input is copied through a file that `mktemp` makes, because a shell variable loses zero bytes and the last line end; when no such file can be made the lines read nothing and run nothing, and the script has its input. When the file cannot be written to its end (a full disk), `gitregister` is not run for that rewrite, and the script still gets its whole input, from a copy that the shell kept, through a named pipe, which needs no room on the disk. That holds in `sh`, `bash`, `dash` and `zsh`. It does not hold in `ksh`, which keeps such a copy in a file of its own, nor when the program that copies is killed, nor when no named pipe can be made beside the file: then the script gets the beginning of its input only. The tests of this text run it in all five shells with a time limit, because a hook that waits is worse than one that does nothing.

`uninstall` removes the marker lines and what is between them, deletes a file of which then only the first line is left, and unsets the configuration keys. A hook file that existed before `init` is the same bytes afterwards as before; what the user added around the markers stays.

**Agent hooks** (REQ-INST-002). The agents read hooks from files of the user: Claude Code from `settings.json` in `CLAUDE_CONFIG_DIR` or `~/.claude`, Codex from `hooks.json` in `CODEX_HOME` or `~/.codex` (`docs/research/agent-hooks.md`). A settings file that lies inside a worktree of this repository by its resolved name (an agent's directory that a variable points into the project) is never written or changed (REQ-STORE-004): `init` and `uninstall` say what to add or remove by hand. A file inside the working tree would be a change of the working tree and would be missing in every other worktree, so `init` uses the user's files. An agent is found when its directory exists. For each of `SessionStart`, `Stop`, `SubagentStop` and `SessionEnd` `init` adds one group with one handler, a command of the same shape as above that runs `gitregister hook agent <provider>`. In a repository without a store that command does nothing.

- The file is changed as text: `init` finds the place by reading the JSON and inserts bytes there; every other byte stays, key order and spacing included. A file that does not exist is created with only these hooks. Running `init` again changes nothing.
- A file that is not JSON of the expected shape (no object at the top, `hooks` not an object, an event that is not an array, a key twice), a symbolic link, and a file that cannot be written are left alone; `init` prints what to add by hand and goes on, because a commit finds its session without these hooks (§5.3).
- The new text is written beside the file and renamed over it, after the file was read once more and found unchanged.
- A handler is ours when its whole command is what a version of `init` writes for the path that stands in it; `init` with another path replaces the command in place. An event or a `hooks` object that was there and empty before `init` is marked when it is filled (one space after its opening bracket), so that removal gives the file back byte for byte; a program that rewrites the file loses the mark, and then the empty container goes too. A file that `init` created is `{}` after removal and is not deleted. A file that is empty or starts with a byte order mark is not JSON here.
- `uninstall --agents` removes the handlers that are ours, then a group, an event and a `hooks` object that are empty because of that, and nothing else. Without `--agents`, `uninstall` leaves the agents' files and says so: they serve every repository of the user.
- Codex runs a hook only after the user has reviewed it in the program (`/hooks`). `init` says so when it writes Codex hooks, and `doctor` says that it cannot see whether that was done.

`init --dry-run` prints every change of both kinds, with the paths, and makes none. `doctor` has a check for each: the way the Git hooks are installed and whether each of the four is still in effect (the keys or the lines are there, the file is executable, `core.hooksPath` did not change under the own files, the binary is where the lines look for it), and for each agent found whether its hooks are there.

**Pause, private, allow** (REQ-PRIV-004). `pause` creates `state/paused` and `resume` removes it; while it is there the hooks write no event and the drain captures nothing, and events already queued wait. `pause` returns when that is true: after it has created the file it waits for `lock` as a person's command does, so a drain that was in the middle of a capture has ended, and a drain looks for the file again before each capture. A `commit` event whose decision needs a capture that the pause holds back waits with it, and is decided after `resume`. `private <session>` and `allow <session>` write `never` and `allow` to `state/sharing/<session id>`; they change nothing in the store, and `sync` reads them (§5.5).

### 5.10 Scan

`git register scan [--since <when>] [--dry-run]` finds what the hooks did not tell of (REQ-CAPTURE-007, DECISIONS D43): sessions whose agent had no hooks, sessions from before `init`, commits whose event was lost. It is a person's command: it drains first, holds `lock` for what it writes, and no hook ever starts it.

**The bound.** A session is taken when its first entry is at or after the bound, and a commit when the entry of the reflog that names it is. Without `--since` the bound is the time at which `init` first made the register here, which `init` writes to `state/since` once and never changes; without that file `scan` asks for `--since`. `--since` takes a day (`2026-12-01`: from 00:00 UTC of it), a time as RFC 3339 writes it, or `all`. A transcript file that was last changed before the bound is not opened.

**Where it looks.** An adapter says, as a pure function of the worktrees and of the agent's directories, where the sessions that worked in this repository can lie: for Claude Code the directories of `projects/` that are named after a worktree or after a directory inside one (the worktree's path as Claude Code writes it, alone or followed by `-`), every `*.jsonl` in them; for Codex every rollout file of the day directories from the day before the bound on. Sub-sessions are found as §5.3 says. A compressed file is unpacked as DECISIONS D36 says. The rules of §7.2 for a file of the agent's hold: nothing is followed out of those directories.

**Which sessions are this repository's.** The name of a folder decides nothing; the transcript does. `scan` reads each file with the adapter, in memory, and takes a session when some entry of it worked inside a worktree of this repository (the places of §5.3, step 3): then it is captured as §5.3 says, as `mixed` when it also worked outside, with its sub-sessions, under `register.exclude`, the limits and the purge tombstones. A session that worked only elsewhere, or that names no directory, is not this repository's: nothing of it is written, logged or printed, and it is counted. While capture is paused `scan` captures nothing and says so.

**Which commits.** The `HEAD` reflog of a worktree is the local record of the commits that were made in it. `scan` reads it for every worktree and takes the entries from the bound on whose message begins with `commit`, `cherry-pick` or `revert`: the new commit of such an entry was made in that worktree. Each one that is still reachable from `HEAD` or a ref is decided by the function of §5.2 with the sessions of the store, as observed by a scan: no markers, the commit's committer time, and the evidence `scan` on what it adds. A commit that was fetched, pulled or merged without a commit of its own was not made here and is not looked at, so a session is never linked to somebody else's commit because it edited the same file. An entry `commit (amend)` also names the commit it replaced: its pair is handled as a `rewrite` event with `amend` is (§5.4), which completes what a lost `post-rewrite` event left. A link that the ledger already has is not written again. Reflogs end (Git keeps them for 90 days unless told otherwise, and a clone starts without any): for older commits there is `link`, and `resolve` (M5).

**What it prints.** One line for each session it captured, as `sessions` prints it, and the numbers: files looked at, sessions captured, grown and unchanged, sessions of elsewhere, files refused and why (too large, excluded, compressed with no `zstd`, unreadable, of a newer format), commits looked at, links added. With more than 1,000 files to open it says so in one line on standard error before it starts. `--dry-run` reads and decides the same and writes nothing. `--json` gives the document of FORMATS §8. The status is 0 when it ran; with `register.strict` it is 2 when any file was refused for a reason other than its size, `register.exclude` or another repository (REQ-CAPTURE-008).

## 6. Redaction

```rust
pub struct Redacted { bytes: Vec<u8>, count: u32 }   // fields private to kernel::redact
```

`Redacted` can only be built inside `kernel::redact`. The functions that produce blob contents for transcripts take `&Redacted`. There is no constructor, `From` impl or `pub` field that bypasses it, and a QA check greps for attempts. The type proves one thing: every byte of a stored transcript went through the kernel's replacement and assembly functions. It does not prove that detection ran on every text unit, or that every secret was found. Those are properties of `core`, shown by tests: a planted secret is found in every position a JSON value can take (key, string value at any depth, array element, a line that is not JSON).

Redaction has two parts with different kinds of assurance:

**Detection** (`core`, tested). A detector is a hand-written scanner (no regular expression engine): given a text it returns spans `(start, end, kind)`. Each has a written grammar (`docs/spec/DETECTORS.md`), and fixtures of strings that must and must not match. Detectors run over *text units*: for a JSON Lines transcript, each string value and key of each line after JSON decoding, whole (a string with line breaks in it is one unit, so a PEM block inside a string is seen as a block); for a line that is not valid JSON, the line; for plain text given to `redact --check` or `redact_text`, the whole text. So a secret is found whether or not JSON escaped part of it, and a marker can never break the JSON. A secret that an agent wrote across two transcript lines is not seen as one; this is a stated limit.

**Replacement** (`kernel`, model-checked, K4). Given a text and spans in any order, it sorts them, merges spans that overlap or touch into one (keeping the kind of the earliest, then longest), and writes the text with each merged span replaced by `[REDACTED:<kind>]`. Bytes of the text unit outside spans are copied unchanged. A span that is empty, reversed, out of range or that splits a UTF-8 character is an error: nothing is produced, the capture fails, and the transcript stays where it was.

**Assembly** (`kernel`). The output transcript is built by `kernel::redact::Assembler`, which accepts only three things: redacted text, redacted text to be written as a JSON string, and structural bytes from a fixed alphabet (JSON punctuation, digits and the letters of `true`, `false`, `null`, plus newline). Its result is the `Redacted` value that is stored. So no string from a transcript can reach a Git object without having passed through replacement. JSON numbers pass as structure and are not scanned; this is a stated limit.

A redacted JSON line is written back in the stored form of FORMATS §5: the same values, key order and structure, in compact form. What is preserved is therefore the decoded content of every string outside the detected spans, and every number and literal; the bytes of a JSON line are not preserved (spacing and the spelling of escapes are normalized). A line that was not valid JSON is written back as redacted text, where the bytes outside the spans are unchanged.

Applying redaction twice gives the same result (REQ-REDACT-004): a marker is never part of a finding; a token or a user literal that would share a byte with one is not a finding; a marker ends a value the way the end of the text does, so a value that was replaced is empty the second time; the place after a marker is never where a token or a name starts; and user literals that occur inside any marker are refused when configuration is read (DETECTORS §1, "Stable"). This is a property test over the detectors, not a kernel property.

The grammars, the rules that make detection bounded and stable, and the exceptions are in `docs/spec/DETECTORS.md`. Besides text, an object member whose key names a secret (`"password": "…"`) has its string value redacted whole, and one whose key is `authorization` has its credential redacted, because key and value are separate text units.

## 7. The shell

### 7.1 Host

`host` exposes a small trait so that everything above it is testable with a fake:

```rust
pub trait Host {
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;      // Repo::Code or Repo::Store
    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;   // gh, glab, curl, ps
    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError>;                         // this binary, streams closed
    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError>;
    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    fn create_exclusive(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError>;          // an event file: whole or not at all; false when the name is taken
    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError>;                              // Held, Busy, or Unsupported by this filesystem (only when the system says "not supported"; every other failure is an error, §5.1)
    fn unlock(&mut self, path: &str) -> Result<(), HostError>;
    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError>;                       // the log: one write at the end
    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError>;                          // log rotation, an event to events/failed/
    fn remove_file(&mut self, path: &str) -> Result<(), HostError>;
    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError>;                             // entries with UTF-8 names, and a count of the others
    fn env(&self, name: &str) -> Option<String>;
    fn now(&self) -> u64;                                                                         // nanoseconds since 1970; records take whole seconds
}
```

The methods that write create missing directories for their owner only (mode 0700; files 0600). Finding the repository and creating the store are functions of the real host, not of the trait: callers above get the result (`Layout`) as a value, and tests with the fake build one.

Core functions return plans (values that describe the Git objects to write, refs to move, files to write and commands to run); the shell executes them. The same plan types are what tests assert on.

Rules for running Git:

- Plumbing only, never porcelain output parsing: `rev-parse`, `cat-file --batch`, `fast-import`, `commit-tree`, `update-ref --stdin`, `ls-tree -z`, `for-each-ref`, `rev-list`, `diff-tree -z`, `patch-id --stable`, `config`, `ls-remote`, `fetch`, `push`, `verify-commit`.
- Every call names its repository (`--git-dir`). The environment variables that Git sets inside hooks (`GIT_DIR`, `GIT_INDEX_FILE`, `GIT_WORK_TREE`, `GIT_OBJECT_DIRECTORY` and the like: the list of `git rev-parse --local-env-vars`, which a test compares with the Git in use) are removed first, so a call from a hook cannot write to the wrong repository or index. A command on the code repository must be one of a closed list of subcommands that read (`rev-parse`, `cat-file`, `rev-list`, `diff-tree`, `for-each-ref`, `ls-tree`, `patch-id`, `config` for reading, `merge-base`) or one of the transport commands of §5.5, or one of the three that `init` and `uninstall` need for hooks in the configuration (§5.9): `hook list` with the probe hook, `config --local hook.gitregister-<name>.command` or `.event` with a value, and `config --local --remove-section hook.gitregister-<name>`, or `config --local --unset-all` of the key `command`, `event` or `enabled` of such a section where the section holds keys of somebody and must stay. These are the only writes to the configuration of the code repository, the user asked for them by name, and `uninstall` takes them back. The host refuses any other before it starts Git, so that REQ-STORE-004 does not rest on each caller. The transport commands of §5.5 are the one place that sets the object-directory variables, to fixed values.
- Arguments are an argument vector, never a shell string. Values from records or remotes are validated by the kernel (K6) and never used as options.
- `GIT_NO_REPLACE_OBJECTS=1` always. `GIT_NO_LAZY_FETCH=1` in every command except the transport commands of §5.5, so that no hook, drain or query makes Git fetch (REQ-PRIV-001). `GIT_TERMINAL_PROMPT=0` in hooks, the drain and background sync. Hooks disabled in store commands.
- Git 2.34 or newer. An older Git is refused by every command with one line that says so; the hooks stay silent (REQ-CAPTURE-008).
- Every Git process that the host starts has `GITREGISTER_OWN_GIT=1`, and `gitregister hook <name>` ends at once, with status 0 and no event, when it finds the variable: a hook that such a Git runs is gitregister's own doing (§5.5).
- Commands on the store read no system and no user configuration (`GIT_CONFIG_NOSYSTEM=1`, `GIT_CONFIG_GLOBAL` set to the null device), so an alias, a hooks path, a signing or fsync setting or a `transfer.fsckObjects` of the user cannot change what the store does. They also lose every other `GIT_*` variable except `GIT_EXEC_PATH` (so that `GIT_DEFAULT_REF_FORMAT`, `GIT_QUARANTINE_PATH` and the like cannot steer them; the cost is that `GIT_TRACE` shows nothing of the store). They run with automatic maintenance off and a hooks path that holds no hooks. Because Git reads `safe.directory` only from the configuration that these commands leave out, they name the store as safe on the command line; the store is inside a Git directory that Git accepted when the repository was found. Commands on the code repository keep the user's configuration (DECISIONS D27).
- Finding the repository is the one call that keeps the environment as it is, because inside a hook `GIT_DIR` is how Git names the repository. Every later call names its repository explicitly. A background process that this binary starts is given the `GIT_DIR` and `GIT_WORK_TREE` of the repository that was found, so that it finds the same one.
- `git` and every other program are looked up on `PATH` by the host, which skips entries that are not absolute: a relative entry would run a program out of the repository the command was started in.
- A program's standard output is refused past 256 MiB; of its standard error the first 64 KiB are kept and never logged.
- Writes to the store are objects through `fast-import` (or the transport fetch) and then refs through one `update-ref --stdin` transaction with expected old values, while holding `lock` (§5.1).

### 7.2 Untrusted input

| Source | Controls |
|---|---|
| Fetched Git objects (ledger and session trees) | Fetched into the store's object directory, never into the code repository, and with no ref until they pass (objects that fail stay unreachable and are pruned). Before use: object type and mode (regular blobs and trees only), path shape (exactly the patterns of §4.3 and §4.4), record size, canonical form, schema, hash = path. Counts and total bytes bounded per fetch. One read of a ledger accepts at most 1,000,000 files and 512 MiB of records, and a session tree at most 1,023 files (511 snapshots: two files each, and `format`); a larger tree is refused before its content is asked for, and the message names the limit. Git says the type and the size of every object first (`cat-file --batch-check`, `ls-tree -l`), and content is asked for only after that |
| Transcripts (local files, and fetched ones) | Size limit before reading; tolerant parser with nesting, line length and entry count limits; read only from the agent's known transcript folders or a file the user named; symbolic links are not followed out of those folders; a file that changes while read is read again or skipped |
| The register's own directories and files | `register/`, `store.git`, `state/` and its directories, `events/`, `lock` and `log` are never reached through a symbolic link: a command that finds a link where one of them belongs stops with status 2 and names the path, before it creates, writes or removes anything (a repository can arrive as an archive, with a `.git` that someone else prepared). A check that only looks, such as `doctor`'s look at the lock, never creates the file it looks for |
| Remote names, ref names, commit IDs from input | Kernel validators (K6); never an option; always after `--` where Git allows |
| Ref names that Git lists in the store | Read as bytes, name by name. A name that is not one of the register's (Git allows bytes that are not UTF-8, and anybody with access to `.git` can make such a ref) is skipped and counted; it never makes the listing fail, so it cannot stop writes or `status`. A ref that a command asks for by name is still checked strictly |
| Text shown to people | Escaped for the medium: terminal control characters removed, Markdown and HTML escaped, JSON encoded. A transcript marked redacted is still untrusted text |
| HTTP requests to `serve` | Local `Host` and `Origin` only, method and path allow-list, size and time limits, no write endpoints |
| Forge responses | Parsed with the tolerant reader under the same limits; only IDs and numbers are used |

### 7.3 Incomplete repositories

| State | Behaviour |
|---|---|
| Shallow clone, or commits missing from a partial clone | Direct lookups work. Lineage fallbacks, `check` and reachability-based selection report what they could not read; `check` exits 2 |
| Ledger history missing or not fetched | Queries answer from what is local and say so; `verify` reports history as not checked or failed, never passed |
| Transcript not local | Metadata from the ledger is shown with the availability; content commands say where it can be fetched |
| Partial clone, in any hook, drain or query | No operation that could make Git fetch. With Git older than 2.45 (no `GIT_NO_LAZY_FETCH`), steps that read code objects in a partial clone are skipped: the drain leaves its events queued, and a query says what it did not check |
| Bare repository | Everything except hooks and capture |

### 7.4 Outbound operations

| Operation | When | What is sent |
|---|---|---|
| `git ls-remote` (register refs, branch and tag heads), `git fetch` of `refs/register/*` | `fetch`, `sync`, on-demand transcript fetch, auto-sync | Nothing but the request |
| `git push` of `refs/register/ledger` | `sync`, auto-sync, `purge`, to a remote with `share` = `ledger` or `all` | Selected ledger records (§5.5): IDs, kinds, evidence tags, counts, times, provider and model names. No free text |
| `git push` of `refs/register/sessions/*` | The same, to a remote with `share` = `all` | Redacted transcripts and manifests of selected sessions |
| `gh`, `glab` or `curl` to the forge API | `forge comment`, `forge sync`, only when the user runs them | Comment text made of commit IDs, session keys, providers and times; pull/merge request lookups |

There is no other network use (REQ-PRIV-001).

### 7.5 Commands, output and exit status

The binary is `gitregister`; `git-register` is the same file under a second name, so that `git register …` finds it. Both names take the same arguments and behave alike, and `--help` shows the name it was called by.

| Exit | Meaning |
|---|---|
| 0 | The command did what was asked, or the answer is yes |
| 1 | The command ran and the answer is no: `verify`, `doctor`, `check` or `redact --check` found a failure |
| 2 | The command could not do it, or not all of it (`repair` when an event that it put back failed again: something is left for a person to do): wrong arguments, not a Git repository, no store, Git missing or too old, something it needed is missing (§7.3), an I/O error |

Results go to standard output; messages about a failure go to standard error and end with what to do next (REQ-INST-005). An error names the operation and a path or ref, never content (REQ-NFR-006). Every text that did not come from this program (a path, a ref, a remote name, a title, a provider name, Git's own words) is escaped for the terminal before it is printed: control characters, including escape, line feed, tab and the C1 range, and every other character that §7.6 lists as invisible or as changing its neighbours, are shown as `\u{…}` (REQ-NFR-008). The one exception is the body of an entry that `transcript` prints in its text form (a prompt, a response, the arguments and the result of a tool call), which the program lays out over many lines itself: there a line feed ends a line and a tab stays a tab, as in the page forms (§7.6), because code is indented with them and neither can move the cursor back or hide text. There is one list of these characters in `render`, and the terminal form and the two page forms use it; in a JSON document they are JSON escapes, so that a program reads the same value. Colour is used only when standard output is a terminal, `NO_COLOR` is unset and `TERM` is not `dumb`; no meaning depends on it. With `--json` a command prints one JSON document and nothing else on standard output, and the exit status is unchanged. With status 2 the document has an `error` member that says what could not be done and what to do next; with status 1 the document is the answer (the checks or the findings) and has none. `--json` counts when it stands anywhere among the arguments as an option, before a `--` and not as the value of another option, so an error about a later or earlier argument is JSON too. `--help` prints the help as text whatever else is given, and `--version --json` prints `{"version": …}`; no command prints an empty document.

`doctor` answers with its checks whenever it can print: Git missing or too old, or no repository, is a failed check with its fix, and the status is 1. Its status is 2 only for wrong arguments or output that cannot be written. `status` in a repository without a store says so and exits 0, because nothing recorded is a true answer; with a store it cannot read, the numbers it cannot know are absent (not zero), the message says what is damaged, and the status is 2.

An argument that a message repeats (an unknown command or option, an unexpected word) is escaped like any other text and cut to 64 characters.

`status` stays fast on a large ledger. Up to 10,000 records it opens them all and its numbers are exact: sessions, linked pairs of a commit and a session, withdrawn pairs. Above that it opens none and prints what the names of the records say, under the words "counted by name": how many sessions are named, how many link records there are and on how many commits, how many void records, how many tombstones. A name cannot say whether two links join the same pair, whether a record is of a newer format, or which snapshot is current, so in this mode `status` makes no statement about pairs or current snapshots, and `--json` has `countedByName: true` and the same numbers under their own names. The counting is a pure function in `core`. There is no derived index for this (with 100,000 links: 0.3 s against 1.4 s for a whole read).

`transcript` prints a whole transcript or nothing. When the session has no transcript that it can print (not here, never captured, purged, scrubbed, of a newer format, damaged), standard output stays empty, standard error names the state and what to do, and the status is 2; with `--json` the document has `error`, `session` and `transcript` with the state, so that a program can tell the cases apart. What the ledger knows about such a session is what `show` and `sessions` print. A filter by kind changes which entries are printed and nothing else: the numbers of the session (steps, times, tokens) are those of the whole session in every form.

`show` finds the sessions of a commit by the commit's path in the ledger and reads nothing else of it. `sessions` and `transcript` (for the line of linked commits) read every link, because a link is filed under its commit: about 1.3 s with 100,000 links, measured in packet M2-5b, and a few milliseconds for a ledger of ordinary size. There is no index by session; the ledger would have to hold every link twice.

**How a command names a session, a commit and a range.** When the ledger is too large to be read whole, nobody can tell that the start of an ID names one session only, because a session that is known from a link alone is found only by reading the links. A session is then named by its key, or by the full ID of one that was captured or purged; shorter digits are refused with status 2 and a message that says so, by every command. A session is named by its key (`<provider>:<native id>`) or by at least 8 leading digits of its session ID. A key needs no lookup, which is why a session can be linked before it is captured. Digits are looked up among every session that the ledger knows, also one that it knows only from a link or a withdrawal: whatever `sessions` lists can be named by the ID that `sessions --json` gives. Digits that fit more than one session name none, and the message lists the keys that fit; a session that is captured has no precedence over one that is only linked. When the ledger is over its limits and the links cannot be read, digits that fit no captured or purged session are refused with the advice to use the key, never answered as if no such session existed. A command that writes looks the digits up in the ledger that its plan is made for, again on every retry. A commit is named by anything Git resolves to a commit; a name that resolves to another kind of object is refused. A range is refused in the same way when one of its ends is not a commit, whether or not Git would list commits for it (`HEAD:file..HEAD` lists the whole history). A Git call whose exit status says failure is a failure of the command (status 2), whatever it printed: an empty output is an answer only from a call that succeeded.

`show --all` also shows the history of a pair: each withdrawal with its time, and whether a person linked the pair again afterwards (DECISIONS D28). The words for evidence say what was observed and no more: for `tool-commit`, that a shell command of the session ran when the commit was made, and names a Git command that commits or printed the commit's ID (§5.2: a heuristic, and named as one in those words), not that the command ran Git and not that the session made the commit.

A query never gives a part of an answer as the whole. Records of a newer format that touch what was asked (a link or a withdrawal of a newer version on a commit of the range, or of the session) set `mayBeIncomplete` on the session, the commit and the document, in `sessions` and in the links of `transcript` as in `show`. Links that could not be read are said to be unread (FORMATS §8), never shown as none.

A closed pipe on standard output ends a command quietly with status 0 (`git register sessions | head`). Unknown commands and options are refused with status 2 and the nearest known name; nothing is guessed. A hook entry point (M3) never uses status 1 or 2 towards Git: it exits 0 whatever happened, unless `register.strict` says otherwise for the commands it covers (REQ-CAPTURE-008).

### 7.6 Markdown and HTML

`render` writes a session as Markdown and as an HTML page (REQ-QUERY-005). Both are functions of the same values as the AgentSession view (FORMATS §5.2): the manifest, the commits the session is linked to, and the entries of the stored transcript, or none when the content is not local, which gives a summary. They show the same facts as the view and compute nothing of their own (active time comes from the same function). Output is written piece by piece, so a transcript of 32 MiB is never held twice.

Every string that comes from a transcript, a record or Git is untrusted here too, although it was redacted (§7.2). The two formats share one rule for characters that a reader cannot see or that change how neighbours are shown: C0 controls other than line feed and tab, U+007F, the C1 controls, U+2028, U+2029, the direction controls U+061C, U+200E, U+200F, U+202A to U+202E and U+2066 to U+2069, and the characters that show nothing and can hide text, U+00AD, U+180E, U+200B, U+2060 to U+2064, U+FEFF, U+FFF9 to U+FFFB and the tag characters U+E0000 to U+E007F, are written as `\u{…}` with their hex number; CR LF and a lone CR become a line feed. Joiners (U+200C, U+200D) and variation selectors stay, because scripts and emoji need them; the three flag emoji that are spelled with tag characters lose their shape.

**Markdown** is read by GitHub and GitLab as well as by people, and both forges change text after CommonMark has done its part: `@name` notifies a person, `#12` and `!12` become references, bare addresses become links, raw HTML is kept in part. Escaping character by character does not stop all of that. So an untrusted string stands only inside code: a code span for one line (line breaks and tabs become spaces; delimited by more backticks than its longest run of them; padded with a space where CommonMark needs it), or a fenced block (fence of backticks, longer than the longest run of backticks in the content and at least three; info string `text`, or `json` for the arguments of a tool call; in a `json` block the characters of the list above stand as JSON escapes inside their strings, with surrogate pairs above U+FFFF, so that the block is JSON and reads to the same value). "Longer than the longest run" has an end in the readers: `cmark-gfm` takes no span delimiter of more than 80 backticks, and a line of 255 backticks closes every longer fence. So a run in the content is written as it is up to 79 backticks, and each backtick after the 79th as `\u{60}`; no delimiter is then longer than 80. The working directory of an entry is on neither page. Headings, labels and lists are ours. No table cell, link, image or heading holds an untrusted string outside a code span, and no table holds one at all, because a `|` in a cell ends it even inside code. An empty string is shown by a word of ours, not by an empty span. A caller can give a size per block; a longer string is cut at a character boundary and a line of ours says how many bytes were left out (forge comments have size limits, M6).

**HTML** is one self-contained document: UTF-8, no script, no external resource, styles in one `style` element, and a `Content-Security-Policy` in a `meta` element (`default-src 'none'; style-src 'unsafe-inline'`), so that a mistake in escaping still cannot run code or load anything. Untrusted strings appear only as text content, with `&`, `<` and `>` as entities, or in no attribute at all: element names, attribute names, `id`, `class`, `style` and `href` are never made from them (entry anchors are numbers). Nothing in a transcript becomes a link. U+0000 is written as its `\u{0}` form. The page reads without its styles (headings, a definition list for the facts, `pre` for texts), prints, follows the light or dark setting of the reader, opens from a file, shows tool arguments and results folded (`details`), and filters prompts, tool calls and responses with three checkboxes and style rules alone.

The kind filter of `transcript` (`prompt`, `tool`, `response`) leaves entries out of both formats; the facts at the top stay those of the whole session, and a line says that a filter is on.

Tests compare with programs that share no code with `render`: the Markdown is given to `cmark-gfm` (with its extensions and raw HTML allowed) and the HTML to the parser of Python's standard library, and what they find must be our structure with each untrusted string exactly once as text, whatever the string is.

## 8. Verification

### 8.1 Levels

| Level | Meaning | Applies to |
|---|---|---|
| shell | Tests, lints, `forbid(unsafe_code)`, review | `host`, `cli`, `serve` |
| pure | Also: no I/O, no clock, no environment; no panicking construct outside tests (lints `unwrap_used`, `expect_used`, `panic`, `unreachable`, `indexing_slicing`, `arithmetic_side_effects` denied); mutation tested | `kernel`, `core`, `adapters`, `render` |
| pure + checked | Also: the properties of §8.3 model-checked by Kani | `kernel` |

`verification/perimeter.toml` lists each crate with its level. A QA check fails if a crate is missing or a level goes down (REQ-VER-005).

### 8.2 The verification layer

The product crates are plain Rust with no annotation, attribute, feature or dependency that exists for a verifier. Verification is the crate `verification/proofs` (package `register-proofs`, not published, not a dependency of anything): it depends on the pure crates and contains one harness per property, written against their public API.

```rust
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(10)]                    // the bound: inputs of up to 8 bytes
fn k1_hex_round_trip() {
    let bytes: [u8; 8] = kani::any();
    let len: usize = kani::any_where(|n| *n <= 8);
    let input = &bytes[..len];
    assert_eq!(register_kernel::hex::decode(&register_kernel::hex::encode(input)).as_deref(), Some(input));
}
```

Kani compiles the kernel's source with its own pinned Rust toolchain (newer than the one that builds the product, §8.4) and checks every input within the bound: the assertions, and also that no panic, overflow or out-of-bounds access is reachable in the code under test. Each harness documents its bound and why it is enough. Under plain cargo the crate compiles to nothing, so the product never needs Kani.

Because the harnesses see only public API, the kernel keeps its checked functions small and free of hidden state, and takes sizes as parameters so that a harness can use small ones.

Mutation testing (`cargo-mutants`) runs over `kernel` and `core`: every mutant must be killed by a test or a harness, or be listed with a reason in `verification/mutants-accepted.txt` (REQ-VER-004).

Kani is not in nixpkgs. A pinned Kani release and its Rust toolchain are packaged for the dev shell (`nix/kani.nix`); `scripts/qa/kani.sh` runs every harness and compares the result with `verification/harnesses.txt`.

A harness may replace a function of std by a stand-in (`#[kani::stub]`) when the solver cannot get through the original. It never replaces a function of the product, and it assumes nothing about its inputs unless its comment says what and why. A stand-in is one of four kinds, and the comment where it stands says which (DECISIONS D38):

- **Equal within a bound.** A harness of its own compares it with the original for every input up to a stated bound (texts of 8 bytes, longer where a harness needs it; vectors of 3 elements). Beyond the bound its equality is by inspection, and §8.4 says so.
- **Any answer.** It answers without looking, with every answer the original could give among its answers (any truth value; any pieces of a text). What a harness shows with it holds for the original too. The original then has a harness of its own, and an argument, not the solver, joins the two.
- **Known beforehand.** It gives back a value that the harness made the input from (the text whose bytes are asked about), and fails the harness for any other input.
- **No `Drop`.** The `Drop` of a std collection may be replaced by one that does nothing, as long as no type of the product in it has a `Drop` of its own. This can hide a panic in std's code that frees memory and cannot hide a wrong answer.

### 8.3 Kernel properties

| ID | Function group | Checked property |
|---|---|---|
| K1 | hex encode/decode | never panics; `decode(encode(b)) = b`; decode accepts exactly lowercase hex of even length |
| K2 | canonical encode/decode (FORMATS §1) | never panics on any byte input; recursion is bounded by a fixed ceiling whatever limits the caller passes; `decode(encode(v)) = v`; if `decode(b) = v` then `encode(v) = b` (the decoder accepts only canonical input) |
| K3 | map union (§4.3) | never panics; inputs are slices of (key, value) strictly sorted by key, anything else is an error; reports a conflict exactly when a key has different values in the two inputs; otherwise (the inputs are compatible) commutative, associative and idempotent, every input entry is in the output and the output has no other entry. Values are compared with `Eq` |
| K4 | span replacement (§6) | never panics; one pass over the text after sorting the spans (steps bounded by text length plus `s log s` for `s` spans); with no spans the output equals the input; bytes outside the merged spans appear unchanged and in order; each merged span becomes exactly one marker; the output is valid UTF-8; a span that is empty, reversed, out of range, or not on character boundaries is an error and nothing is produced; the assembler refuses a structural byte outside its alphabet |
| K5 | SHA-256 | never panics; agreement with FIPS 180-4 test vectors by test; padding and length arithmetic checked for all lengths up to two blocks. Defined for messages shorter than 2^61 bytes |
| K6 | ref and path builders, name validators | never panics; a builder returns a name only for valid parts; a built name matches the grammar of its builder in FORMATS §2 to §4 (fixed words, hex IDs, and for remote-tracking refs one remote name), has no `..`, no empty component and no component starting with `-`; parsing a built name gives back its parts, and a parser accepts only what its builder can build; a validator accepts exactly its grammar of FORMATS §2 |
| K7 | limits | size and count checks cannot overflow; an accepted length is at most the limit |

Every property is also a property test under cargo, so it is exercised on each `cargo test` with larger random inputs than the model checker's bound.

### 8.4 What the verification does not cover

Stated in the README and in `git register --version --verbose`: model checking is bounded, with the bounds listed in `verification/proofs`; secret detection is tested, not proven; the shell (`host`, `cli`, `serve`) is ordinary tested Rust; Kani, CBMC, rustc and `git` are trusted.

What the harnesses show, and what they leave to tests (the comment above each harness is the authority):

- **K1 (hex).** The round trip holds for every byte string of 0 to 8 bytes and of exactly 32 bytes. `decode` accepts exactly lowercase hex of even length for every text of 0 to 6 bytes. `is_lower_hex` is right for every text of 0 to 6 bytes and every ASCII text of 40 and of 64 bytes. Other lengths are covered by property tests only.
- **K2 (canonical codec).** The thinnest of the seven. A text *comes back* when `decode` does not panic, accepts it exactly if it is canonical (by a second reading of FORMATS §1 in the harness), gives the value it stands for, and `encode` gives the same bytes for that value. That holds for every text of 0 to 8 bytes that starts with none of a digit, `"`, `[`, `{`; every text of 1 to 5 bytes that starts with a digit; every text of 1 to 6 bytes that starts with `"`; every ASCII text of 1 to 4 characters that starts with `[` and of 1 to 5 that starts with `{`. Every byte string of 1 to 8 bytes that is not UTF-8 is refused with the right offset. Every text of 16 digits is read right and every one of 17 refused. `[x,y]` and `{"":d}` are read for every ASCII `x`, `y`, `d` and written for digits. The reader stops at 64 levels for 66 times `[` and 66 times `{"":` with the largest limits. No harness shows: the order of keys, the refusal of a repeated key, an object with two entries, an array with more than two items, the escape of a control character, a character outside ASCII inside an array or object, what a size limit does to a string, array or object, what `encode` refuses, integers of 6 to 15 digits, or that the writer stops at 64 levels. No harness starts from a value: `decode(encode(v)) = v` is shown only for the values that the checked texts stand for. 14 of the 19 harnesses run without std's `Drop`. What the solver does not reach is covered by an exhaustive test of the kernel over a small alphabet (every sequence of up to 9 tokens of `{ } , : "a" "b" 0`, of up to 8 tokens of `[ ] { } , : "a" 0`, and every string body of up to 7 characters of an alphabet with escapes and control characters), compared with a grammar written separately, and by the reference vectors and property tests.
- **K3 (map union).** With bytes as keys and values: everything but associativity for every two inputs of 0 to 4 entries, sorted or not; associativity for every three inputs of 0 to 2 entries, where the two groupings may name different keys of a conflict and the harness does not compare them. A key or value type whose comparison or `Clone` panics, or whose comparisons contradict each other, is not covered.
- **K4 (span replacement).** One span and two spans with any bounds on every text of 0 to 6 bytes; no spans on every text of 0 to 8 bytes; every kind of 0 to 6 bytes and every ASCII kind of 24 and of 25 characters. Three or more spans, kinds of 7 to 23 characters, `Assembler::json_string` and more than one structural piece are left to tests. "One pass after sorting" is by inspection, and no harness measures steps. The assembler is checked for a redacted text of 2 bytes followed by every piece of 0 to 4 bytes under every size limit.
- **K6 (names).** Validators accept exactly their grammar for every text of 0 to 6 bytes and for ASCII up to one character beyond the longest valid text (`is_remote_name` completely up to 8 characters; from 9 to 65 without the check for `..`). `is_class` accepts every word of 1 to 16 lower-case letters but `format` (FORMATS §3.0), `is_record_type` accepts `format` too, and `parse_record_path` refuses a path that is right but for the class `format`. Builders run with IDs of 40 and 64 characters that are open in their first two and last two places; that they refuse another length rests on the validator they call and on tests. Parsers are checked in two steps that an argument joins: `str::split_once` cuts every ASCII text of up to 176 characters at the first delimiter, and a parser is right about whatever pieces it gets. The name of a temporary ref (§5.1) is built right for every value of its three numbers, with whatever digits std gives for them. It is read right for every ASCII text of up to 21 characters as the nanoseconds and of up to 11 as the process and as the number, all three at once: every number that fits, and the first ones that do not. No harness shows that std writes a number of more than 8 digits right (the nanoseconds of a real name have 19; the property tests of the kernel build such names and read them back): the solver does not get through the divisions, and the kernel does not write digits itself for the sake of its checks (DECISIONS D8). None reads three free numbers together with a session ID: the numbers are read before `ledger`, and the last part after three fixed numbers. No builder or parser is given text outside ASCII, and `session_id` has no harness.
- **K5 (SHA-256).** No panic, overflow or access out of bounds for any content of 0 to 128 bytes fed byte by byte, and in one piece at the lengths around the padding edges. The digest does not depend on how a message is cut, for any content of 6 bytes (every two cuts) and of 194 bytes (two ways around a block edge). No harness compares a digest with FIPS 180-4: a padding that is wrong in the same way every time would pass them. That the digests are the right ones is shown by the reference vectors (`docs/spec/vectors/sha256.txt`: every length from 0 to 200 bytes, and longer ones), which come from another implementation.
- **K7 (limits).** `bounded_add` is right for every value of its three numbers. Limits that compare numbers directly (canonical codec, names, JSON reader) are covered by tests, not by a harness.
- **All.** `usize` has 64 bits; allocation is assumed to succeed; the harnesses ran on macOS (Apple silicon) only. Kani builds the kernel with its own Rust toolchain and std, which are newer than the ones that build the product; a difference between the two is not covered. Where a harness runs with a stand-in for a std function, that Kani puts it in the right place is trusted, and so is the stand-in beyond the bound to which it was compared (§8.2). The whole run of the 82 harnesses takes one to two hours on the first machine, depending on what else it does (63 minutes for 72 harnesses, 114 minutes for 82 beside four agents at work), and is part of the milestone gate only. A harness has ten minutes; one of K5 came within 15 seconds of that under load and takes 205 seconds on a quiet machine.

## 9. Testing strategy

| Layer | What | Where |
|---|---|---|
| Unit | Each pure function, table-driven | next to the code, `#[cfg(test)]`, or `crates/*/tests/` |
| Golden vectors | The byte vectors of `docs/spec/vectors/` (canonical encoding, hashes, record paths), produced independently of the Rust code | `crates/kernel/tests/`, `crates/core/tests/` |
| Property | Round-trips, union laws, replacement laws, redaction applied twice, with a small hand-written generator and shrinking by halving | `crates/*/tests/prop_*.rs` |
| Fixtures | Transcript fixtures per agent and version → expected facts, AgentSession view and rendered output; secret fixtures per detector | `crates/adapters/tests/fixtures/`, `crates/core/tests/fixtures/` |
| End-to-end | The scenario matrix of §9.1, with real `git` | `tests/e2e/` |
| Forge | A fake `gh`/`glab` on `PATH` that replays recorded responses; live tests only when the owner provides a token | `tests/forge/` |
| Model checking | Kani harnesses for K1 to K7, bounded, all inputs within the bound | `verification/proofs/` |
| Mutation | `cargo-mutants` on `kernel` and `core`; survivors fail the milestone gate | `verification/mutants-accepted.txt` |
| Fuzz-style | Decoders, readers and detectors on random and mutated inputs for a fixed time budget; must not panic | `crates/*/tests/fuzz_*.rs` |
| Performance | The budgets of REQ-NFR-004/005 on a described fixture, reported, not asserted on shared machines | `tests/perf/` |

Every test names the requirement it covers. A requirement with no test is reported by `scripts/qa/req-trace.sh`, and a milestone cannot close while one of its MUST requirements is uncovered.

### 9.1 End-to-end scenario matrix

Each row is at least one test against real Git, written before the feature it covers is accepted.

| Area | Scenarios |
|---|---|
| Footprint | After every command: the code repository's refs, index, working tree and config (apart from `register.*` and hooks) are unchanged; `git log --all`, `git fetch`, `git pull`, `git push --mirror` never show or send register data |
| Repositories | SHA-1 and SHA-256; linked worktrees sharing one store; bare repository; shallow clone; partial clone; detached `HEAD`; the first commit of a repository |
| Concurrency and crashes | Two hooks at once; a drain killed after each write step, then run again; two clones publishing at once; a remote that moves between fetch and push |
| Attribution | Agent commit; human commit while a session is open; human commit of a file the session edited; the same relative path in two worktrees; two sessions at once; partial commit (`git add -p`) |
| Rewrites | Every row of §5.4 |
| Sharing | Nothing sent before `share`; selection by reachability (an unpushed branch stays local); `--dry-run` equals what is then sent; ledger and transcripts on different remotes; permission refused; missing remote ledger; replaced remote history |
| Transport | file, ssh and http(s) remotes where the Nix shell can serve them (ssh through a stand-in for the `ssh` program that starts the remote's command with a clean environment, as a real one does; not `ext::`, to which Git passes the object-directory variables); a partial clone, a shallow clone, a second push URL, a fetch refspec over `refs/register/`, an `ext::` remote, hooks of the configuration; a URL rewrite and a credential setting in the code repository's local configuration are honoured |
| Deletion | `purge` and `scrub` across two clones and a remote, including a clone that was offline and syncs afterwards |
| Hooks | Existing hooks of the common managers (plain scripts, a `core.hooksPath` directory) still run with their arguments, standard input and exit status; binary missing; `uninstall` restores the original files |
