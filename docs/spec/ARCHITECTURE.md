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
  lock                        held by the one process that is changing the store
  state/                      small local files (§4.5)
  log                         one line per failure (no transcript content, REQ-NFR-006)
```

The store is created by `git register init` or by the first command that needs it. Linked worktrees share it because they share the common directory. Nothing in it is reachable from the code repository, so `git log --all`, `git gc`, `git push --mirror`, IDE ref lists and ordinary fetches never see it (REQ-STORE-001, REQ-SYNC-006).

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
voids/<cc>/<commit id>/<record id>          Void         withdraws every link between that commit and a session
sessions/<ss>/<session id>/<record id>      SessionEntry describes one snapshot of a session, without any free text
tombstones/<ss>/<session id>/<record id>    Tombstone    a purged session, or one scrubbed snapshot
```

**Identity and observations.** A record's path ends in the hash of its bytes, so a path fixes its content. Two observations of the same link (same commit, session, kind and origin) with different evidence or time are two records; readers group them into one logical link and show the union of the evidence (REQ-LINK-004).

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

A capture that continues an earlier capture on the same machine lists the earlier snapshot IDs in `replaces`, and the tree drops them. Captures made on different machines do not replace each other: merging two session trees is the union of their snapshots minus those replaced by a snapshot present and minus those with a tombstone. A reader takes the snapshot with the most transcript bytes, then the smallest ID, and says "diverged" when more than one remains (REQ-CAPTURE-005).

Session refs are replaced, not appended to: each update is a new parentless commit pushed with an expected old value. History of what was captured when is in the ledger (each snapshot has a SessionEntry with the transcript's size and hash), which is what `verify` compares content against. Replacing keeps a session's storage equal to its current snapshots and makes `purge` and `scrub` drop old content at once (DECISIONS D14).

The normalized AgentSession v1 record is not stored. It is computed from the stored transcript by the adapter when a command needs it (REQ-CAPTURE-006), so redaction has one input and there is no second copy to keep consistent.

### 4.5 Configuration and local state

Git configuration of the code repository:

| Key | Default | Meaning |
|---|---|---|
| `register.<remote>.share` | `none` | `none`, `ledger`, `transcripts` or `all`: what `sync` may send to that remote (REQ-SYNC-001/002) |
| `register.<remote>.fetch` | `false`; set by `share` and `fetch` | Whether `sync` fetches the ledger from that remote |
| `register.<remote>.auto` | `false` | Publish in the background after a successful push to that remote (REQ-SYNC-008) |
| `register.trailer` | `false` | REQ-LINK-005 |
| `register.maxTranscriptBytes` | `33554432` | REQ-STORE-005 |
| `register.redact.literal`, `register.redact.env` | none (multi-valued) | REQ-REDACT-003 |
| `register.exclude` | none (multi-valued pathspecs) | REQ-PRIV-004 |
| `register.sign` | follows `commit.gpgsign` | REQ-LEDGER-004 |
| `register.strict` | `false` | REQ-CAPTURE-008 |
| `register.forge` | detected | `github`, `gitlab`, `none` |

`<git common dir>/register/state/` (all rebuildable or re-enterable; canonical JSON, each with a version):

```
sessions/<session id>       what the agent hooks told us: session key, transcript path, working directories, first and last event time
captured/<session id>       source size and SHA-256 at the last capture, and the snapshot IDs this clone captured (makes capture incremental)
sharing/<session id>        `never` (private or mixed scope) or `allow`; absent means the default for its scope
remotes/<remote>/trusted    the last ledger commit accepted from that remote (REQ-LEDGER-005)
remotes/<remote>/error      the last refusal, with its time (REQ-SYNC-005)
remotes/<remote>/sessions   session refs known to be on that remote, with the commit last pushed or fetched
purging/<session id>        remotes on which a purge or scrub is not finished
verified                    the ledger commit up to which history has been verified
paused                      present while capture is paused
```

## 5. Flows

### 5.1 Events and the drain

Hooks do one thing: write an event file and start `gitregister drain` detached, with its standard streams closed (REQ-CAPTURE-009, REQ-NFR-004).

| Event | Written by | Content |
|---|---|---|
| `session` | agent hooks (start, stop, end) | provider, native session ID, transcript path, working directory, time |
| `commit` | `post-commit` | worktree, commit ID, time, the agent markers found in the hook's environment |
| `rewrite` | `post-rewrite` | worktree, `amend` or `rebase`, the old→new pairs from standard input, time |
| `pushed` | `pre-push` | remote name, the (local commit, remote ref) pairs from standard input, the Git process ID, time |

**Drain.** Take `lock` (wait a bounded time; if it stays busy, exit: the holder or the next drain will take the events). Read the events in name order. Turn them into one plan: link records, session captures, state updates. Write the plan to the store with one `git fast-import` run. Update state files. Delete the events. Every step repeats safely: a link that exists is not written again (§4.3), a capture of an unchanged transcript produces the same snapshot ID and writes nothing, and state files are replaced atomically. A crash anywhere leaves events in the queue and the next drain repeats them (REQ-STORE-007).

Every command that reads or publishes drains first, waiting for the lock, so its answer is current.

Events of a worktree that is in the middle of a rebase, cherry-pick sequence or `git am` wait until it ends. When a `commit` event is processed and its commit is no longer reachable from `HEAD` or any ref, the event is dropped: this is what an aborted rebase leaves (REQ-LINEAGE-001).

A failed event (unreadable transcript, a Git error) is logged, kept for a bounded number of retries, then moved to `events/failed/` where `status` shows it and `repair` retries it.

### 5.2 Link decision

One pure function in `core`, used by the drain, by session end and by `scan` (REQ-LINK-008). Input:

- the commit: ID, time, worktree, changed paths (against its first parent), and for each changed path the time of the previous commit that changed it;
- the agent markers in the committing process (empty for `scan`);
- for each session known to have worked in that worktree: its provider, the times and absolute paths of its file edits, and the start and end times of its shell tool calls, all taken from its transcript by the adapter.

| Evidence | Holds when |
|---|---|
| `env:<provider>` | The committing process carried that provider's marker (for example `CLAUDECODE=1`), and the session is of that provider, and either `tool-commit` holds or it is the only session of that provider working in the worktree at that time |
| `tool-commit` | The commit was made while one of the session's shell tool calls was running in this worktree: call start ≤ commit time ≤ call end |
| `files:<n>` | `n` ≥ 1 changed paths were edited by the session in this worktree, after the previous commit that changed the path and not after this commit |

| Result | Condition |
|---|---|
| `agent` | `env:<provider>` or `tool-commit` holds |
| `assisted` | Neither holds, and `files:<n>` holds |
| no link | Otherwise (REQ-LINK-007) |

`scan` adds the evidence `scan` and uses the committer time, so its results say that they were found afterwards. Each row and each boundary (equal times, the same relative path in two worktrees, two sessions at once, a path edited before an intervening commit) has a table-driven test.

`prepare-commit-msg` adds the trailer (when `register.trailer` is true) only if the marker is present and `state/sessions` shows exactly one session of that provider active in the worktree. It reads small state files and nothing else.

### 5.3 Capture

Triggered by `session` events with phase stop or end, by a commit that links to the session, and by `scan` and `sync`.

1. Read the transcript file up to the size limit. Larger: refuse whole (REQ-STORE-005).
2. Parse it with the adapter's tolerant reader. Collect facts: provider and model, times, counts, edits and tool calls, title, and whether any entry worked outside this repository's worktrees (scope `mixed`).
3. Redact (§6). The result is the only value the blob writer accepts.
4. Build the manifest; its hash is the snapshot ID. If the session tree already has that snapshot, stop.
5. Plan: the new session tree (existing snapshots, minus those this capture replaces, plus the new one), a parentless commit for the session ref, and a SessionEntry in the ledger. One `fast-import` run writes both refs.
6. Update `captured/<session id>`.

Sessions matching `register.exclude`, and all sessions while `paused` exists, are skipped at step 2.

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

For each remote with `fetch` or `share` enabled:

1. **Fetch.** Ask the remote for `refs/register/ledger` (`ls-remote`). If it exists, fetch it to `refs/register/remotes/<remote>/ledger`.
2. **Validate.** The fetched ledger must descend from `remotes/<remote>/trusted` (REQ-LEDGER-005). Its new commits must only add records, and each new record must be canonical, valid for its type and at the path of its hash, within the limits of §7.2. Otherwise nothing is merged, the error is recorded, and `sync` goes on to the next remote.
3. **Merge.** Union the fetched tree into the local ledger (a commit with both parents). Move `trusted`. Apply tombstones: delete local snapshots that were purged or scrubbed elsewhere.
4. **Select.** The records in the local ledger that the remote lacks and that are eligible for it:
   - a Link or Void whose commit is reachable from that remote's branches or tags as the code repository last saw them (REQ-SYNC-004);
   - a SessionEntry whose session is named by a link that is on the remote or selected, whose sharing state is not `never`, and that has no tombstone;
   - a Tombstone whose session has any record on the remote.
   With `share` = `none` or `transcripts`, nothing is selected. `sync --dry-run` prints the selection and stops (REQ-SYNC-003).
5. **Publish.** If the selection is not empty: make a commit whose parent is the remote's ledger and whose tree is the remote's records plus the selection, signed when required (REQ-LEDGER-004). Push it to `refs/register/ledger`. If the remote moved, go back to step 1, at most five times. If the remote refuses for another reason, record it in `remotes/<remote>/error` and stop for this remote (REQ-SYNC-005). On success, merge the pushed commit into the local ledger.
6. **Transcripts.** For each remote with `share` = `transcripts` or `all`: the sessions whose SessionEntry is eligible by the rules of step 4 (against the ledger remote's content) and whose local session ref differs from `remotes/<remote>/sessions`. Ask the remote for those refs, fetch any that changed, union the snapshot sets, and push each ref with its expected old value. A tombstoned session is never pushed.

`git register fetch` is steps 1 to 3. A transcript that a command needs and that is not local is fetched from the first remote that has its ref (step 6's fetch for one session), checked against its SessionEntry, and kept.

**Auto.** A `pushed` event makes the drain wait until that Git process has ended, then compare each pushed (commit, ref) pair with the remote-tracking ref in the code repository. Only if they match (the push succeeded and was not a dry run) and `register.<remote>.auto` is true does it run steps 1 to 6 for that remote.

**Transport.** Fetch and push run in the store with the code repository's configuration included (`-c include.path=<code repository config>`), so remote URLs, `insteadOf` rewrites, credential helpers, SSH commands and HTTP headers behave as they do for the user's own pushes (REQ-SYNC-009). Hooks are disabled for these commands.

### 5.6 Purge and scrub

**Purge** (REQ-PRIV-002): write a Tombstone for the session to the local ledger; delete the local session ref, its remote-tracking copies and its state, and prune the store; then for each remote: publish the tombstone (it is eligible wherever the session has a record) and delete the session ref. Each remote ends as done, refused or unreachable; unfinished ones stay in `purging/` and are retried by `purge` and `sync`.

**Scrub** (REQ-PRIV-003): capture the session again with the current rules, from the source file if it still exists and otherwise from the stored transcript; write Tombstones for the snapshots that the new one replaces; replace the session ref locally and on each remote that had it. Clones that sync afterwards drop the tombstoned snapshots.

What conforming clients guarantee after seeing a tombstone: they hide the content, delete their local copy at the next sync, and never upload it. What nobody can guarantee: that copies on other machines, forge storage or backups are gone. The documentation says so, with the steps to take after a real leak (rotate the secret first).

### 5.7 Query

Drain; read the local ledger tree for the commits asked about (direct path lookups, no enumeration); group observations into logical links; drop voided links; attach the current SessionEntry of each session and its availability (local, on a remote, never captured, purged). For a commit with no link, apply the fallbacks of REQ-LINEAGE-002/003 and mark their results. Read a transcript only when the output needs its content, fetching it only if the command was asked to.

### 5.8 Verify

| Result | Checked | Fails when |
|---|---|---|
| structure | Every record in the ledger tree | A record is not canonical, not valid for its type and version, or not at the path of its hash; a path of unknown shape; an object of the wrong type or mode |
| history | Every ledger commit since `verified` (all with `--full`); each remote's ledger against its `trusted` commit | A commit removes or changes a path of a parent; a remote's ledger does not descend from the trusted one |
| signatures | Published ledger commits, when `register.sign` or `--require-signed` | A commit has no signature, a bad one, or one from a signer Git does not accept. *Not checked* when signing is not required |
| content | Each snapshot present locally | The transcript's size or hash differs from its manifest, the manifest's hash differs from its ID, or no SessionEntry names it. *Not checked* for sessions with no local transcript, listed by count |

A record with a newer version than the reader knows passes structure if it is canonical and at the path of its hash; it is reported as "newer format" (REQ-NFR-007).

## 6. Redaction

```rust
pub struct Redacted { bytes: Vec<u8>, count: u32 }   // fields private to kernel::redact
```

`Redacted` can only be built inside `kernel::redact`. The functions that produce blob contents for transcripts take `&Redacted`. There is no constructor, `From` impl or `pub` field that bypasses it, and a QA check greps for attempts. The type proves that bytes passed through redaction. It does not prove that every secret was found.

Redaction has two parts with different kinds of assurance:

**Detection** (`core`, tested). A detector is a hand-written scanner (no regular expression engine): given a text it returns spans `(start, end, kind)`. Each has a written grammar with a maximum length (`docs/spec/DETECTORS.md`), and fixtures of strings that must and must not match. Detectors run over *text units*: for a JSON Lines transcript, each string value and key of each line after JSON decoding; for a line that is not valid JSON, and for plain text, the line itself. So a secret is found whether or not JSON escaped part of it, and a marker can never break the JSON.

**Replacement** (`kernel`, model-checked, K4). Given a text and spans in any order, it sorts them, merges spans that overlap or touch into one (keeping the kind of the earliest, then longest), and writes the text with each merged span replaced by `[REDACTED:<kind>]`. Bytes outside spans are copied unchanged. A span that is empty, reversed, out of range or that splits a UTF-8 character is an error: nothing is produced, the capture fails, and the transcript stays where it was.

**Assembly** (`kernel`). The output transcript is built by `kernel::redact::Assembler`, which accepts only three things: redacted text, redacted text to be written as a JSON string, and structural bytes from a fixed alphabet (JSON punctuation, digits and the letters of `true`, `false`, `null`, plus newline). Its result is the `Redacted` value that is stored. So no string from a transcript can reach a Git object without having passed through replacement. JSON numbers pass as structure and are not scanned; this is a stated limit.

A redacted JSON line is written back with the same values, key order and structure, in compact form, with strings escaped as in FORMATS §1 (and U+0000, which transcripts may contain, as `\u0000`). A line that was not valid JSON is written back as redacted text.

Applying redaction twice gives the same result (REQ-REDACT-004): no built-in detector matches inside a marker, a value that is exactly a marker is not a secret for the assignment detector, and user literals that occur inside any marker are refused when configuration is read. This is a property test over the detectors, not a kernel property.

The grammars, the rules that make detection bounded and stable, and the exceptions are in `docs/spec/DETECTORS.md`. Besides text, an object member whose key names a secret (`"password": "…"`) has its string value redacted whole, because key and value are separate text units.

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
    fn create_exclusive(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError>;          // the lock
    fn remove_file(&mut self, path: &str) -> Result<(), HostError>;
    fn list_dir(&mut self, path: &str) -> Result<Vec<DirEntry>, HostError>;
    fn env(&self, name: &str) -> Option<String>;
    fn now(&self) -> u64;
}
```

Core functions return plans (values that describe the Git objects to write, refs to move, files to write and commands to run); the shell executes them. The same plan types are what tests assert on.

Rules for running Git:

- Plumbing only, never porcelain output parsing: `rev-parse`, `cat-file --batch`, `fast-import`, `commit-tree`, `update-ref --stdin`, `ls-tree -z`, `for-each-ref`, `rev-list`, `diff-tree -z`, `patch-id --stable`, `config`, `ls-remote`, `fetch`, `push`, `verify-commit`.
- Every call names its repository (`--git-dir`). The environment variables that Git sets inside hooks (`GIT_DIR`, `GIT_INDEX_FILE`, `GIT_WORK_TREE`, `GIT_OBJECT_DIRECTORY` and the like) are removed first, so a call from a hook cannot write to the wrong repository or index.
- Arguments are an argument vector, never a shell string. Values from records or remotes are validated by the kernel (K6) and never used as options.
- `GIT_NO_REPLACE_OBJECTS=1` always. `GIT_NO_LAZY_FETCH=1` and `GIT_TERMINAL_PROMPT=0` in hooks and the drain. Hooks disabled in store commands.
- Writes to the store go through one `fast-import` run, or `update-ref --stdin` with expected old values, while holding `lock`.

### 7.2 Untrusted input

| Source | Controls |
|---|---|
| Fetched Git objects (ledger and session trees) | Fetched into the store, never into the code repository. Before use: object type and mode (regular blobs and trees only), path shape (exactly the patterns of §4.3 and §4.4), record size, canonical form, schema, hash = path. Counts and total bytes bounded per fetch |
| Transcripts (local files, and fetched ones) | Size limit before reading; tolerant parser with nesting, line length and entry count limits; read only from the agent's known transcript folders or a file the user named; symbolic links are not followed out of those folders; a file that changes while read is read again or skipped |
| Remote names, ref names, commit IDs from input | Kernel validators (K6); never an option; always after `--` where Git allows |
| Text shown to people | Escaped for the medium: terminal control characters removed, Markdown and HTML escaped, JSON encoded. A transcript marked redacted is still untrusted text |
| HTTP requests to `serve` | Local `Host` and `Origin` only, method and path allow-list, size and time limits, no write endpoints |
| Forge responses | Parsed with the tolerant reader under the same limits; only IDs and numbers are used |

### 7.3 Incomplete repositories

| State | Behaviour |
|---|---|
| Shallow clone, or commits missing from a partial clone | Direct lookups work. Lineage fallbacks, `check` and reachability-based selection report what they could not read; `check` exits 2 |
| Ledger history missing or not fetched | Queries answer from what is local and say so; `verify` reports history as not checked or failed, never passed |
| Transcript not local | Metadata from the ledger is shown with the availability; content commands say where it can be fetched |
| Partial clone during a hook or drain | No operation that could make Git fetch. With Git older than 2.45 (no `GIT_NO_LAZY_FETCH`), the drain skips steps that read code objects in a partial clone and leaves the events queued for the next command the user runs |
| Bare repository | Everything except hooks and capture |

### 7.4 Outbound operations

| Operation | When | What is sent |
|---|---|---|
| `git ls-remote`, `git fetch` of `refs/register/*` | `fetch`, `sync`, on-demand transcript fetch, auto-sync | Nothing but the request |
| `git push` of `refs/register/ledger` | `sync`, auto-sync, `purge`, to a remote with `share` = `ledger` or `all` | Selected ledger records (§5.5): IDs, kinds, evidence tags, counts, times, provider and model names. No free text |
| `git push` of `refs/register/sessions/*` | The same, to a remote with `share` = `transcripts` or `all` | Redacted transcripts and manifests of selected sessions |
| `gh`, `glab` or `curl` to the forge API | `forge comment`, `forge sync`, only when the user runs them | Comment text made of commit IDs, session keys, providers and times; pull/merge request lookups |

There is no other network use (REQ-PRIV-001).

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

Kani compiles the same MIR rustc does and checks every input within the bound: the assertions, and also that no panic, overflow or out-of-bounds access is reachable in the code under test. Each harness documents its bound and why it is enough. Under plain cargo the crate compiles to nothing, so the product never needs Kani.

Because the harnesses see only public API, the kernel keeps its checked functions small and free of hidden state, and takes sizes as parameters so that a harness can use small ones.

Mutation testing (`cargo-mutants`) runs over `kernel` and `core`: every mutant must be killed by a test or a harness, or be listed with a reason in `verification/mutants-accepted.txt` (REQ-VER-004).

Kani is not in nixpkgs. The first verification packet packages a pinned Kani release for the dev shell; until it lands, the gate's verification step reports SKIP.

### 8.3 Kernel properties

| ID | Function group | Checked property |
|---|---|---|
| K1 | hex encode/decode | never panics; `decode(encode(b)) = b`; decode accepts exactly lowercase hex of even length |
| K2 | canonical encode/decode (FORMATS §1) | never panics on any byte input; `decode(encode(v)) = v`; if `decode(b) = v` then `encode(v) = b` (the decoder accepts only canonical input) |
| K3 | map union (§4.3) | never panics; inputs are slices of (key, value) strictly sorted by key, anything else is an error; reports a conflict exactly when a key has different values in the two inputs; otherwise commutative, associative and idempotent, every input entry is in the output and the output has no other entry |
| K4 | span replacement (§6) | never panics; the number of steps is linear in text length plus span count; with no spans the output equals the input; bytes outside the merged spans appear unchanged and in order; each merged span becomes exactly one marker; the output is valid UTF-8; a span that is empty, reversed, out of range, or not on character boundaries is an error and nothing is produced; the assembler refuses a structural byte outside its alphabet |
| K5 | SHA-256 | never panics; agreement with FIPS 180-4 test vectors by test; padding and length arithmetic checked for all lengths up to two blocks |
| K6 | ref and path builders, name validators | never panics; a builder returns a name only for valid parts; a built name is its fixed prefix followed by characters from `[0-9a-f/]` (and, for remote-tracking refs, one remote name), has no `..`, no empty component and no component starting with `-`; parsing a built ledger path gives back its parts; a validator accepts exactly its grammar of §3 |
| K7 | limits | size and count checks cannot overflow; an accepted length is at most the limit |

Every property is also a property test under cargo, so it is exercised on each `cargo test` with larger random inputs than the model checker's bound.

### 8.4 What the verification does not cover

Stated in the README and in `git register --version --verbose`: model checking is bounded, with the bounds listed in `verification/proofs`; secret detection is tested, not proven; the shell (`host`, `cli`, `serve`) is ordinary tested Rust; Kani, CBMC, rustc and `git` are trusted.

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
| Transport | file, ssh-like (`ext::`) and http(s) remotes where the Nix shell can serve them; a URL rewrite and a credential setting in the code repository's local configuration are honoured |
| Deletion | `purge` and `scrub` across two clones and a remote, including a clone that was offline and syncs afterwards |
| Hooks | Existing hooks of the common managers (plain scripts, a `core.hooksPath` directory) still run with their arguments, standard input and exit status; binary missing; `uninstall` restores the original files |
