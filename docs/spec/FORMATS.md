# gitregister: formats

Status: format version 1. Only the architect edits this file. It is normative: where code and this file disagree, one of them has a bug and the architect decides which.

Reference vectors for everything below are in `docs/spec/vectors/`. They are produced by `scripts/dev/gen-vectors.py`, a small program that shares no code with the product. Tests read them. A vector that disagrees with the implementation is reported, never regenerated to match.

## 1. Canonical encoding

Ledger records, snapshot manifests and local state files are JSON values in a canonical form, so that a value has exactly one byte representation.

- UTF-8, no byte order mark, no whitespace outside strings, no trailing newline.
- Values: objects, arrays, strings, `true`, `false`, and unsigned integers from 0 to 2^53 − 1 written without sign, leading zeros, fraction or exponent. No `null` (an absent key is omitted), no floats.
- Object keys are unique and sorted by their UTF-8 bytes.
- A string escapes `"` as `\"`, `\` as `\\`, and each byte from 0x01 to 0x1F as `\u00XX` with lowercase hex. Everything else is literal, including `/`, 0x7F and all non-ASCII characters. A string is valid UTF-8 (no surrogates, no overlong forms) and does not contain U+0000.

The decoder is strict: it accepts exactly the byte strings the encoder can produce, within these limits:

| Limit | Value |
|---|---|
| Total bytes | 65,536 |
| Nesting depth (the top value is depth 1) | 8 |

So `decode(encode(v)) = v`, and when `decode(b) = v` then `encode(v) = b` (kernel property K2). Vectors: `canonical.txt`, `canonical.json`.

Transcripts are not canonical JSON. They are whatever the agent wrote, read by a separate tolerant reader (§5).

## 2. Identifiers

| Name | Grammar |
|---|---|
| Commit ID | `[0-9a-f]{40}` or `[0-9a-f]{64}` |
| Provider | `[a-z0-9]([a-z0-9-]{0,30}[a-z0-9])?` |
| Native session ID | `[A-Za-z0-9._-]{1,128}` |
| Session key | `<provider>:<native session id>` |
| Session ID | lowercase hex SHA-256 of the session key's bytes |
| Record ID, snapshot ID | lowercase hex SHA-256 of the canonical bytes of the record or manifest |
| Remote name | `[A-Za-z0-9_][A-Za-z0-9._-]{0,63}`, without `..`, and not ending in `.` or `.lock` (so that it is always a valid ref name component) |
| Time | integer seconds since 1970-01-01 UTC, 0 to 99,999,999,999 |

Ref names (`<ss>` is the first two characters of the session ID):

```
refs/register/ledger
refs/register/sessions/<ss>/<session id>
refs/register/remotes/<remote>/ledger
refs/register/remotes/<remote>/sessions/<ss>/<session id>
```

Vectors: `ids.txt`, `ids.json`.

## 3. Ledger

The tree of a ledger commit (`<cc>` is the first two characters of the commit ID, `<ss>` of the session ID):

```
format                                         the bytes "gitregister-ledger 1\n"
links/<cc>/<commit id>/<record id>             Link
voids/<cc>/<commit id>/<record id>             Void
sessions/<ss>/<session id>/<record id>         SessionEntry
tombstones/<ss>/<session id>/<record id>       Tombstone
```

Every entry is a regular file (mode 100644) or a directory (mode 40000). A record's path is derived from its fields and its hash; a record at any other path is invalid. Records hold no free text (REQ-PRIV-005).

**The commit.** A ledger commit holds no free text and no person either: `author` and `committer` are both `gitregister <gitregister@localhost>` with the writer's clock and time zone `+0000`, and the message is one word from a closed list and a line feed: `records` (a drain, a `link`, an `unlink`, an import), `merge` (two parents: the union of two ledgers), `publish` (the commit pushed to a remote; two parents when `sync --restore` joins two histories: the remote's ledger, then the one that was accepted last), `purge`, `scrub`. A reader does not interpret the message and accepts any commit whose tree is valid; who published a commit is what its signature says, when signing is on (REQ-LEDGER-004). Unlike a session commit, a ledger commit is not the same on two machines, and need not be: ledgers meet by merging trees.

### 3.0 The envelope, and records a reader does not know

Every record of every version is a canonical object with a type `t` (a string, `[a-z]{1,16}`) and a version `v` (an integer, 1 or more), stored at `<class>/<kk>/<key>/<record id>`, where `<record id>` is the SHA-256 of the blob, `<key>` is a commit ID or a session ID and `<kk>` its first two characters. Future versions of the four types above keep their class, and keep the key field (`commit` for links and voids, `session` for session entries and tombstones) with the meaning it has here. A future type gets a class directory of its own, named `[a-z]{1,16}` and not `format`: that name is the file at the top of the tree, and a tree cannot hold a file and a directory of one name. A path under `format/` is invalid.

A reader checks a blob in this order, and stops at the first rule that decides:

1. Not canonical, not an object, `t` or `v` missing or of the wrong type or shape: **invalid**.
2. A type the reader knows, in a class that is not the type's own: **invalid**. A type the reader does not know, in one of the four classes above: **invalid**.
3. A type the reader does not know, or `v` greater than the reader knows: **unknown format**. Only the envelope is checked: the path shape, the record ID, and for the four known types that the key field matches `<key>`. Unknown keys are not an error here.
4. Otherwise the schema of the type and version, strictly: an unknown key or a missing required key is **invalid**.

What a reader does with a record of unknown format (REQ-NFR-007):

| Operation | Rule |
|---|---|
| Keep and merge | Always, byte for byte. It is never dropped, rewritten or interpreted |
| Publish | Never to a remote that does not already have it. A reader that cannot read a record cannot apply the sharing rules to it (a newer Link may not even say which session it is about), so the record stays on the remotes it came from, where a later push by this reader keeps it |
| Session content | A session with a record of unknown format in `sessions/` or `tombstones/` (the path names the session) may have been replaced, scrubbed or purged in a way this reader cannot see. The reader publishes none of that session's content and does not write, replace or delete its ref on any remote, until it can read the record. Locally it keeps capturing and shows what it has, with the notice below |
| Queries, `check`, `verify` | The record is counted and reported as "newer format". A result that such a record could change (a link shown, a session shown or shared, a policy that passed) says that it may be incomplete; `check` does not pass on it silently |

### 3.1 Link

One observation that a session produced or contributed to a commit.

| Key | Value | Required |
|---|---|---|
| `t` | `"link"` | yes |
| `v` | `1` | yes |
| `commit` | commit ID | yes |
| `session` | session key | yes |
| `kind` | `agent`, `assisted`, `rewritten`, `derived` or `manual` | yes |
| `evidence` | array of evidence tags, sorted by bytes, no repeats | yes |
| `origin` | commit ID, different from `commit` and of the same length | see below |
| `after` | array of record IDs, sorted, no repeats, 1 to 16: the Voids this link answers (§3.2). An ID that is not a Void of the same commit and session is valid and has no effect | only on `manual`, optional |
| `at` | time of the observation | yes |

Evidence tags. A number is ASCII digits matching `[1-9][0-9]*`: no sign, no leading zero, no other digits:

| Tag | States that |
|---|---|
| `env:<provider>` | The committing process carried that provider's marker. The provider equals the session key's provider |
| `tool-commit` | A shell tool call of the session, in the commit's worktree, was running when the commit was made, and either its command names a Git command that makes commits or its output contains the commit's ID (ARCHITECTURE §5.2: a heuristic) |
| `files:<n>` | `n` paths of the commit were edited by the session since the previous commit that changed them; `n` from 1 to 99999, where 99999 also stands for more. The record says how many, not which |
| `scan` | The observation was made by `scan` after the fact, not by a hook |
| `trailer` | The commit message has an `Agent-Session` trailer naming this session |
| `rewrite:amend`, `rewrite:rebase` | Copied from `origin` by the `post-rewrite` hook |
| `forge:github:<n>`, `forge:gitlab:<n>` | Copied from `origin` through pull or merge request `n` (1 to 2^53 − 1) |
| `patch-id` | Copied from `origin` by `resolve --write`, after the user confirmed a patch-equivalence candidate |
| `range` | Copied from `origin` by `resolve --from … --write` |

Rules per kind. The evidence of a record is exactly one of the listed sets; anything else is invalid:

| Kind | Evidence | `origin` | `after` |
|---|---|---|---|
| `agent` | `env:<provider>`, or `tool-commit`, or both; then optionally one `files:<n>`. Or, from a scan: `scan` and `tool-commit`, then optionally one `files:<n>` (a scan sees no committing process, so never `env:`) | absent | absent |
| `assisted` | one `files:<n>`; optionally `scan` | absent | absent |
| `rewritten` | one `rewrite:` tag | required | absent |
| `derived` | one of `trailer`, `forge:…`, `patch-id`, `range` | absent with `trailer`, required with the others | absent |
| `manual` | empty | absent | optional |

The **logical link** of a record is `(commit, session, kind, origin)`. Records with the same logical link are observations of it; a reader shows one link with the union of their evidence and the earliest `at`. For one commit and session a reader lists the kinds in the order `agent`, `assisted`, `rewritten`, `derived`, `manual`. A link that is recorded counts for policy (`check`), whatever its kind; a candidate that was only shown, and never recorded, does not.

Example, at `links/3f/3f786850e387550fdab836ed7e6dc881de23001b/8e8adbe57ca2d82cecfa88518678045e9c0a81a5244dda1cab3c1e494313d8e2`:

```json
{"at":1766430000,"commit":"3f786850e387550fdab836ed7e6dc881de23001b","evidence":["env:claude-code","files:3","tool-commit"],"kind":"agent","session":"claude-code:5f0c2a9e-7b1d-4c3a-9e2f-0a1b2c3d4e5f","t":"link","v":1}
```

### 3.2 Void

Withdraws the links between a commit and a session. Keys: `t` = `"void"`, `v`, `commit`, `session`, `at`; all required.

A Void of a pair (a commit and a session) is **answered** when some `manual` Link of the same pair lists the Void's record ID in `after`; otherwise it is **open**. The state of a pair follows from the set of its records alone, in any merge order:

| The pair has | Links that count |
|---|---|
| no Void | all of them |
| a Void, and at least one is open | none: the pair is **withdrawn** |
| Voids, all answered | its `manual` links only |

So `unlink` is final for everything gitregister observes by itself: an observation of a pair that has a Void never counts, whenever it was recorded and wherever it comes from. A person can still correct it, any number of times: `link` on a withdrawn pair records `manual` links whose `after` lists between them every open Void (the open Void IDs in sorted order, 16 per record, as many records as that takes), and a later `unlink` withdraws the pair again. A Void that a clone had not seen when it linked stays open after the merge, so the pair is withdrawn until someone answers that Void too: withdrawal wins over a correction made without knowing of it.

`unlink` on a pair that is already withdrawn writes nothing. Otherwise it writes a Void whose `at` is the first time, from the current time on, for which no `manual` link of the pair names the ID that the Void would have. Such a Void is always a new record and always open: a Void of the pair that exists and that no manual link names would have made the pair withdrawn. So a second `unlink` within the same second as an answered one takes the next second, and so does one whose ID an `after` list names in advance (an `after` list may name records that do not exist). The `at` of a Void is when it was written by its writer's clock and nothing else: no rule compares it with the `at` of another record, and a Void may carry an earlier time than an older one. A Void applies to one commit; links that were copied to a rewritten commit before the Void are separate.

Two clones that withdraw one pair in the same second write the same Void: it is one fact, and one record (REQ-STORE-006). A `manual` link that answers it answers it for both, also when its writer knew of one of the two only (DECISIONS D28).

### 3.3 SessionEntry

Describes one snapshot of a session. It is the snapshot's manifest (§4) without `title` and `prompt`, with `t` = `"session"` and with the added key `snapshot`. It is therefore the same record on every machine.

| Key | Value | Required |
|---|---|---|
| `t` | `"session"` | yes |
| `v` | `1` | yes |
| `session` | session key | yes |
| `snapshot` | snapshot ID | yes |
| `provider` | object: `kind` (the session key's provider, required), and optional `agent`, `client`, `model`, `version`, each `[A-Za-z0-9][A-Za-z0-9._:@+-]{0,63}` | yes |
| `started` | time; not after `ended` | no |
| `ended` | time | yes |
| `stats` | object of integers: `prompts`, `responses`, `tools`, `redactions` (required), `tokens` (optional) | yes |
| `transcript` | object: `bytes` (integer), `format` (`[a-z0-9-]{1,32}`), `sha256` (64 hex) of the stored, redacted transcript | yes |
| `replaces` | array of snapshot IDs, sorted, no repeats, at most 16, not containing `snapshot` | yes |
| `scope` | `repo` (the session worked only in this repository) or `mixed` | yes |
| `parent` | native session ID of the session that started this one (REQ-CAPTURE-010); the provider is the same. Different from this session's own native ID | no |

The optional provider fields are identifiers, not text: an adapter takes them only from the fields where the agent program states its own name, model, client and version, replaces each character outside the set with `-`, and omits a field that is then empty, too long or does not start with a letter or digit. Nothing a person typed in a session goes there.

`started` and `ended` are the earliest and latest time in the transcript. A transcript without any time has no `started`, and its `ended` is the time of the session's last hook event, or the source file's modification time when there was no event (`scan`, `import`).

A session with links and no SessionEntry is link-only: nothing was captured.

**Sub-sessions.** `parent` is taken by the adapter from where the agent program itself records which session started this one; nothing a person typed goes there. It is part of the manifest, so every machine that captures the same file states the same parent. A reader follows `parent` from session to session to find the *root*: the first session without a `parent`, or whose parent this ledger has no entry for. A walk that has not ended there after 16 steps, or that comes to a session it has passed (only a false entry makes a cycle), ends where it began: that session is its own root. So a broken ancestry splits a family, and never joins two. The parent of a session is what its entries state, whether their snapshots are current, replaced, scrubbed or purged: records stay, so a purge of the session that started the others does not split the family. Entries of one session that disagree (only a false entry does that) are settled by the entry with the smallest snapshot ID, where an entry without `parent` states that there is none. Two different entries of one snapshot (below) are settled by the smaller record ID. An entry of a newer format (§3.0) states nothing that this version can read: a session with only such entries has no entry here, so an older client may show as two families what a newer one shows as one.

**Replacement.** `replaces` lists the snapshots that a capture continues (ARCHITECTURE §5.3 says how a capture chooses them). It only ever concerns snapshots of the same session; an ID that is not a snapshot of that session has no effect.

**Current snapshots.** The ledger alone decides which snapshots of a session are current. A snapshot is current when it has a SessionEntry, no SessionEntry of the same session lists it in `replaces`, and no Tombstone names it or purges the whole session. An entry counts for this even when its own snapshot has a tombstone or its content is not present, so neither scrubbing the newest snapshot nor missing content brings back a snapshot that was replaced. A session normally has one current snapshot. With more than one it has diverged; readers take the one with the most transcript bytes, then the smallest snapshot ID, and say so. A snapshot with conflicting entries (below) comes after all others in that choice, by its ID alone, so every clone makes the same choice whatever content it holds. A current snapshot whose content is not present is shown as unavailable; an older one is never shown as if it were current. When the content of a replaced snapshot of this clone's own is still here (ARCHITECTURE §5.5, step 4), the session's transcript counts as `older` wherever a command says whether it is here, and `transcript` prints that older state after one line on standard error which says that it is an older state and that the current one is not here.

**One entry per snapshot.** Two SessionEntry records with the same `session` and `snapshot` and different bytes cannot both describe the manifest that hashes to that ID: at least one is false. Merging is still the plain union, which never fails (REQ-LEDGER-002); the damage is contained when the ledger is read. For replacement, the `replaces` lists of all entries of that snapshot count, so the answer needs only the ledger. For everything else, the entry that equals the projection of the snapshot's manifest, byte for byte, is the snapshot's entry and the others are ignored; while the manifest is not present the snapshot is unavailable, as any snapshot without content is. `verify` reports every such snapshot under structure, and `sync` does not send its transcript to a remote that does not hold it already (where it is held, it stays for as long as the snapshot is current). An entry that does not equal the projection of its manifest is reported the same way, also when it is the only one.

### 3.4 Tombstone

Keys: `t` = `"tombstone"`, `v`, `session`, `at` (required), `snapshot` (optional snapshot ID).

Without `snapshot` the whole session is purged, for good: a conforming client deletes its copies, never shows the session's content, never publishes it and never captures that session again, also when the source file is still on disk. With `snapshot`, that one snapshot was scrubbed: its content is deleted and never shown or published, and its SessionEntry still counts for replacement (§3.3).

Vectors for all records, valid and invalid: `records.json`. Vectors for whole ledgers (which links count, which snapshots are current, merges, trees a reader refuses): `trees.json`.

## 4. Session tree

The tree of the parentless commit a session ref points to:

```
format                                  the bytes "gitregister-session 1\n"
snapshots/<snapshot id>/manifest        canonical Manifest
snapshots/<snapshot id>/transcript      the redacted transcript
```

Files have mode 100644 and directories mode 40000; the tree holds nothing else. It holds at most 511 snapshots (1,023 files): a reader refuses a larger tree unread, and a writer never makes one. A capture that would be the 512th is refused with the reason, and a merge of two trees that would pass the limit keeps the snapshots with the smallest IDs. Only a source file that was rewritten hundreds of times, so that no capture continues another (§3.3), gets there; `scrub` removes captures that are not wanted.

**Manifest**: the keys of SessionEntry except `snapshot`, with `t` = `"snapshot"`, plus the optional `title` and the optional `prompt`. The snapshot ID is the SHA-256 of the manifest's canonical bytes.

**Title**: 1 to 200 bytes, no character below U+0020, no U+007F, no space at either end. It is derived from the redacted text of the first prompt: each control character becomes a space, each run of whitespace becomes one space, the ends are trimmed, the text is cut at the last character boundary at or before 200 bytes, and trimmed again. If nothing is left there is no title. So that every writer derives the same title, and with it the same snapshot ID, the two classes are fixed lists and do not follow later Unicode versions: a control character is U+0000 to U+001F or U+007F to U+009F; whitespace is U+0009 to U+000D, U+0020, U+0085, U+00A0, U+1680, U+2000 to U+200A, U+2028, U+2029, U+202F, U+205F or U+3000.

**Prompt**: `{start, bytes}`: how the session began, kept so that `show` says it without opening a transcript (DECISIONS D40). It is derived from the redacted text of the first prompt that a person typed, also when the title is a name that a person or the program gave: a U+000D that stands directly before a U+000A is left out, each other control character except U+000A becomes a space, and whitespace is trimmed at both ends (the two classes are the fixed lists of the title, and U+000A counts as whitespace here). `bytes` is the length in bytes of what is left. `start` is that text cut at the last character boundary at or before 1,024 bytes and trimmed at its end again. If nothing is left there is no `prompt`. Spaces inside the text stay as they are, and so do its lines. A manifest is valid when `start` has 1 to 1,024 bytes, no control character except U+000A, no U+000D and no whitespace at either end, and `bytes` is the length of `start` or a number above 1,024; the object has no other key. Like the title it is covered by the snapshot ID, is not part of the SessionEntry, and goes only where the transcript goes; it is made from the stored transcript, after redaction, so it holds nothing that the transcript beside it does not.

A session tree is valid when each manifest hashes to its directory name, each transcript has the size and SHA-256 its manifest states, and all manifests name the session of the ref.

**Newer formats.** A reader that finds a `format` file with a larger number, or a manifest with `v` greater than it knows, cannot tell what the tree holds. It leaves that session's ref exactly as it is, locally and on every remote: it does not merge it, rewrite it or delete it, shows the session as "newer format", and says which version of gitregister is needed if it can tell. This is the session-tree side of §3.0: nothing a newer client wrote is dropped by an older one. The one exception is a purge: when the ledger has a purge Tombstone for the session that the reader can read, whoever wrote it, the ref is deleted whole, whatever its tree holds. Otherwise a `format` file with a large number would keep purged content in place.

A later version raises the number in `format` for every change that this version would take for damage, such as a manifest that is larger than today's limit or not canonical by today's rules, because a reader that cannot read `v` cannot tell newer from broken.

**Invalid trees.** A tree that is invalid and not newer holds nothing that a reader can use. A reader reports it. A writer that has a tree to write for that session replaces it (with the invalid commit as the expected old value on a remote); a writer that has none leaves it where it is, so that nothing is deleted on the strength of a reader's doubt alone.

**Which snapshots a tree holds.** A writer puts in the session's current snapshots (§3.3) whose content it has, and nothing else. A reader uses a snapshot only when its ledger has the snapshot's SessionEntry and the snapshot is current; anything else in a fetched tree is ignored and dropped at the next write. Merging two trees of one session is therefore the union of their snapshots, filtered by the ledger. A session with no snapshot to hold has no commit: its ref is deleted.

Vectors: `trees.json` (trees a reader uses and refuses, merges under a ledger, commit bytes).

**The commit.** So that the same snapshots give the same commit on every machine, its bytes are fixed: the tree; no parents; `author` and `committer` both `gitregister <gitregister@localhost>` at the largest `ended` of the manifests in the tree, with time zone `+0000`; no other header and no signature; the message `session <session id>` followed by one newline. A reader accepts no other commit for a session ref: one with a parent, another name, another time or another message is an invalid tree in the sense above, even when its tree is valid. A parent would keep content reachable that was replaced or scrubbed, and any other text is text that no redaction saw. The `format` file is looked at first, so a session of a newer format is reported as newer and not as invalid.

## 5. Transcripts

A stored transcript is the agent's own file after redaction (ARCHITECTURE §6), in one of these formats:

| `format` | What it is |
|---|---|
| `claude-code-jsonl` | A Claude Code session file |
| `codex-jsonl` | A Codex CLI rollout file |
| `generic-jsonl` | The format of §5.1 |
| `antigravity-jsonl` | An Antigravity transcript file (§5.5) |

Adapters read these with the tolerant JSON reader: any valid JSON per line, with limits (line length 8 MiB, nesting 64, lines 1,000,000). A line that is not valid JSON is kept as text. Unknown fields are ignored, not removed. Each adapter documents the fields it reads and has fixtures per agent version.

**The stored form of a JSON line.** Redaction decodes a line, replaces secrets inside its strings, and writes the line again: the same values in the same order, with no whitespace between tokens, numbers as the source wrote them, and strings with `"` as `\"`, `\` as `\\`, the five characters U+0008, U+000C, U+000A, U+000D and U+0009 as `\b`, `\f`, `\n`, `\r` and `\t`, every other character below U+0020 as `\u00XX` with lowercase hex, and everything else literal. So the JSON values of a line are kept exactly; its bytes are not (spacing and the spelling of escapes can change). A line written this way is never longer than its source unless a marker is longer than the secret it replaces. A line that the reader does not take as JSON (longer or deeper than the limits above, or not JSON at all) is text, at capture and whenever it is read again: redaction replaces the secrets in it and changes nothing else, except that bytes that are not valid UTF-8 become U+FFFD. Two rules keep the stored form of a line independent of how often redaction ran. If the redacted form of a text line would be taken as JSON, it is processed again as a JSON line. And a JSON line whose stored form breaks a limit (possible only when markers are longer than the secrets they replace) cannot be stored: the capture is refused whole (REQ-STORE-005).

### 5.1 Generic transcript format, version 1

JSON Lines. For `git register import` and for agents that have no adapter.

Line 1, the header:

```json
{"gitregister":"transcript","v":1,"provider":"my-agent","session":"run_42","agent":"My Agent","model":"m-1","client":"cli","version":"0.3","cwd":"/work/project"}
```

`gitregister`, `v`, `provider` and `session` are required. An optional `parent` is the native session ID of the session that started this one (§3.3). Each later line is an entry:

```json
{"kind":"prompt","at":"2026-09-29T17:38:18Z","text":"Pick up issue 1."}
{"kind":"tool","at":"2026-09-29T17:38:23Z","end":"2026-09-29T17:38:24Z","tool":{"name":"Bash","args":{"command":"git commit -m x"},"result":"[main 3f78685] x","status":"success"},"shell":true,"cwd":"/work/project"}
{"kind":"tool","at":"2026-09-29T17:38:30Z","tool":{"name":"Edit","args":{"path":"src/a.rs"},"status":"success"},"files":["/work/project/src/a.rs"]}
{"kind":"response","at":"2026-09-29T17:39:12Z","text":"Done.","tokens":1200}
```

| Key | Meaning |
|---|---|
| `kind` | `prompt`, `tool` or `response`. Lines of another kind are stored and not shown |
| `at`, `end` | RFC 3339 times, or integer seconds. `end` is when a tool call finished |
| `text` | The prompt or response. The first prompt of the session (§4) is the first `prompt` entry whose text gives a prompt, that is, has something left after the derivation; the title comes from the first `prompt` entry alone |
| `tool` | `name`, `args` (any JSON), `summary`, `result`, `status` (`pending`, `success`, `failure`, `cancelled`, `unknown`) |
| `files` | Absolute paths the tool call wrote. This is the evidence for `files:<n>` |
| `shell` | `true` when the tool call ran a shell command. With `at` and `end`, this is the evidence for `tool-commit` |
| `cwd` | Working directory of the entry, when it differs from the header's |
| `tokens` | Tokens used by this entry; summed into `stats.tokens` |

### 5.2 AgentSession v1 view

What `transcript --format json` and the viewer endpoints return, with the field names of GitLab's contract (`docs/research/gitlab-gitregister.md` §7):

| Field | Source |
|---|---|
| `contractVersion` | `1` |
| `id` | the session ID |
| `title` | the manifest's `title`, else `null` |
| `status`, `statusLabel` | `finished` / `Finished` |
| `provider` | `kind`, `agent`, `model`, `client`, `version` from the manifest; `label` = `agent`, or `kind` when the manifest has no `agent`, so that a viewer always has a name to show |
| `actor`, `summary` | `null` |
| `startedAt`, `endedAt` | RFC 3339 from `started`, `ended` |
| `links` | one `{type:"commit", ref:<commit id>, title:null, url:null}` per commit that the session is linked to (a pair that is not withdrawn, however many logical links it has), in the order of the commit IDs |
| `metrics` | `steps` = prompts + responses + tools, `tokens`, `costUsd` = `null`, `activeDurationMs` (below) |
| `transcript[]` | `id` (the entry's own ID, else its line number), `kind`, `at`, `actor` = `null`, `text`, `tool` (`name`, `args`, `summary`, `result`, `status`), `subType` = `null` |
| `access` | `{level:"full", reason:"local", transcriptAvailable:true, redacted:[]}`; with no local transcript: `level:"summary"`, `reason:"not-local"`, `transcriptAvailable:false`, `redacted:["transcript"]` and an empty `transcript` |
| `origin` | `{adapter:"gitregister", nativeId:<native session id>, url:null}` |

**With no local transcript** the document is the summary: the same members, from the session's entry in the ledger. `title` is `null`, because the ledger has none. When the ledger has no entry of the session (it was only linked, or it was purged or scrubbed), `provider.kind` and `provider.label` come from the session key, and the other members of `provider`, `startedAt`, `endedAt`, `metrics.steps` and `metrics.tokens` are `null`: what is not known is not made up. `reason` is `not-local` in every one of these cases; the page and the command say which it is.

**`activeDurationMs`** is the time in which the session was at work, in milliseconds. Each shown entry that has a time is a span from `at` to `end`; with only one of the two, or with `end` before `at`, the span has length 0 at `at` (at `end` when there is no `at`). Going through those entries in the order of the transcript, with `L` the latest end of a span so far: the gap from `L` to the entry's start counts when it is more than 0 and at most 300 seconds, and the part of the entry's span that lies after `L` counts whole. So tool calls that ran at the same time are not counted twice, a long tool call counts as work, and a pause of more than five minutes does not. `null` when no shown entry has a time. For entries in time order with no pause this is the time from the first entry to the last. (GitLab's sample shows a little more, the time from `startedAt` to `endedAt`, which no entry of it carries.) A wrong time far in the future makes everything after it count 0; the number is a display value and nothing is decided by it.

A view can be nested two levels deeper than a line of its transcript (66 levels), because an entry's tool arguments stand inside `transcript[].tool`. A reader of views must not use the limit for transcript lines.

Times in a view are whole seconds, except an entry's `at`, which keeps up to three digits of a fraction that the source wrote.

### 5.3 Claude Code session files

What the reader of Claude Code's session files takes from them (provider `claude-code`; files as written by Claude Code 2.1.35x, read by the names of their fields, DECISIONS D32). A file is JSON Lines, one object per line, without a header. Only lines of the `type` `user` or `assistant` carry the conversation; in the file of a main session, such a line with `isSidechain` `true` is a sub-agent's and carries nothing. A field that is not in this table is not read, and a line or a field of another shape than expected is passed over and counted, never an error: the format is the program's own and changes without notice.

For `register.exclude`, read the file argument of every `Edit`, `MultiEdit`, `Write` and `NotebookEdit` call in an assistant's `tool_use` items. Include side chains and further calls in the same message. Resolve relative names from the line's working directory or, when absent, the header's. Keep looking for excluded names in calls that failed, have no answer, or come after the limit of the index of calls. The line and JSON limits still apply. This rule also retains the paths of observed shell edits. It does not add link evidence (REQ-PRIV-004).

| Field | Where it goes |
| `type` | `user` or `assistant`; a line of any other type is an other line. `custom-title` and `ai-title` state a title |
| `customTitle`, `aiTitle` | The title: the last one that a person gave, else the last one that the program made up, else the first prompt that a person typed |
| `sessionId`, `uuid` | Both strings: the line can be the first of the conversation. `sessionId` of that line is the session. `uuid` is the ID of a prompt or response |
| `isSidechain`, `agentId` | `true` and a string on the first line of the conversation: the file is a sub-agent's, its session is `<sessionId>.<agentId>` and its parent `<sessionId>` |
| `entrypoint`, `version` | Of the first line of the conversation: the provider's client and version |
| `timestamp` | The time of an entry; on the line of a result, the end of its call |
| `cwd` | Of the first line of the conversation: the directory of the session. Of an entry's line: that of the entry |
| `isMeta`, `isCompactSummary` | `true`: a user line that nobody typed, so it is no prompt |
| `scheduledTaskId`, `textNotTyped` | A string, or `true`: the prompt was not typed by a person and gives no title. Neither does one that begins with `<` |
| `message.model` | Of the last assistant line where it is an identifier: the provider's model |
| `message.id` | Assistant lines with the same one are one reply, whose tokens count once |
| `message.usage` | `input_tokens` + `output_tokens` + `cache_creation_input_tokens`: the tokens |
| `message.content` | A string is one text. In a list, items of these types: |
| `text`: `text` | The text of a prompt or response; several are joined with a line feed |
| `tool_use`: `id`, `name`, `input` | The ID, name and arguments of a tool call. `Bash` is a shell call |
| `input.description` | The summary of a tool call |
| `input.file_path` | The file that `Edit`, `Write` or `MultiEdit` wrote |
| `input.notebook_path` | The file that `NotebookEdit` wrote |
| `tool_result`: `tool_use_id`, `content`, `is_error` | The call that ended, the text of its result, and `failure` when `true` |
| `toolUseResult.interrupted` | `true`: the call was `cancelled`, unless it is a `failure` |
| `toolUseResult.bashEditDiff` | `changedFiles`, `createdFiles`, `deletedFiles`: the files that a `Bash` call wrote. None when `shared` or `unavailable` is `true`, or `changedFiles` is shorter than `files` and the number `moreFiles` together: it was cut |

A line is one entry at most: an assistant line with several items is its first tool call, or else its text. A session's files are its own file and those of its sub-agents, each a session of its own with the main session as `parent` (§3.3): beside the main file, in `<session id>/subagents/` and in `<session id>/subagents/workflows/<name>/`.

Counted on 532 files of one machine (2026-12-23, values never printed): 478 recognised, none refused, every result paired with its call; 30 MiB are read in about 160 ms with 1.5 MiB of memory beyond the bytes.

### 5.4 Codex rollout files

What the reader of Codex's rollout files takes from them (provider `codex`; files as written by Codex 0.147 to 0.160, read by the names of their fields, DECISIONS D32 and D36). A file is JSON Lines. The first object among the first 1,000 lines must be a `session_meta` with a string `payload.id`. "Own lines" are those that are not history of another thread. A field that is not in this table is not read, and a line or a field of another shape is passed over; such a line is an other line. A file that begins with the mark of zstd (28 B5 2F FD) is refused with an error of its own, which says how to unpack a copy.

For `register.exclude`, read the keys and move destinations (`move_path`) of `FileChange.changes` in `item_started` and `item_completed`. In a `response_item` call to `apply_patch` take the file names from its `*** Add File: `, `*** Update File: `, `*** Delete File: ` and `*** Move to: ` headers. Resolve relative names from the working directory of the rollout. Apply the line and JSON limits. Calls still count when they failed, have no answer or came after the index of calls filled. A patch in prose has no such effect. The evidence for a link is unchanged (REQ-PRIV-004).

A thread can have several files: the first is named `rollout-<time>-<thread ID>.jsonl`, each later one `rollout-<time>-<thread ID>_<another ID>.jsonl`, and none of them names the others. They are parts of one transcript: put in the order of the `payload.timestamp` of their first line and joined, with a line feed between two parts where one is missing and none after the last, they are read as one file (`codex_order`, `codex_join`). Two parts with the same time and different content, a part that states another thread, no part without a second ID, and a part without a time among several are each a refusal with its reason.

| Field | Where it goes |
|---|---|
| `type` | `session_meta`, `turn_context`, `event_msg` or `response_item`; a line of any other type is an other line |
| `timestamp` | The time of a prompt or response. The end of a call whose item states none, or whose output stands on this line |
| `ordinal` | The number of the line, which `subagent_history_start_ordinal` refers to |
| **`session_meta`** | Of the first one: |
| `payload.id` | The session. A later `session_meta` is an other line, whatever its ID |
| `payload.parent_thread_id` | The parent; where it is no string, `payload.source.subagent.thread_spawn.parent_thread_id` |
| `payload.subagent_history_start_ordinal` | The program copied history of the thread that started this one into the file. The own lines begin at the first line whose `ordinal` is this number or higher, or at the first `event_msg` whose `payload.turn_id` is not older than the thread, whichever comes first. What stands before gives no entry, model, title or tokens. Without this field every line is the thread's own |
| `payload.turn_id` of an `event_msg`, and `payload.id` | For that rule only. Both are UUIDs of version 7, whose first 48 bits are the milliseconds since 1970. When one of them is not, the `ordinal` alone counts. The rule is needed because versions 0.147 to 0.156 can state the number of all lines (459 of 3,728 real files, with 807 tool calls of their own). It is wrong in one case: when the first turn of the parent began a moment after this thread did, that turn is taken for this thread's own, and its prompt stands in both sessions (2 of those files; no tool call is doubled) |
| `payload.originator`, `payload.cli_version` | The provider's client and version |
| `payload.cwd` | The directory of the session, and of each entry but a command |
| `payload.timestamp` | When the file begins. Only for a thread with several files: the order in which they are joined |
| `payload.thread_source` | `guardian_review`: nobody typed the prompts of this thread |
| **`turn_context`** | |
| `payload.model` | On the last own line where it is an identifier: the provider's model |
| **`event_msg`** | By `payload.type`: |
| `task_started`: `turn_attribution.turn_trigger` | `guardian_review`, `app_update_resume`, `resume_interrupted_task` or `plugin_onboarding`: nobody typed the prompts of this turn, so they give no title. Neither does one that begins with `<` |
| `token_count`: `info.total_token_usage.total_tokens` | An event with the same number as the own one before it repeats that one and does not count |
| `token_count`: `info.last_token_usage` | `input_tokens` − `cached_input_tokens` + `output_tokens`, summed over the own events: the tokens of the session. They stand on the last response, or without a response on the last entry |
| `item_completed`: `started_at_ms`, `completed_at_ms` | The start and the end of a call |
| `item_completed`: `item.type`, `item.id` | What happened, by the rows below, and the ID of the entry; an item of any other type is an other line |
| `UserMessage`, `AgentMessage`: `content` | A prompt, a response: the `text` of its items of the type `text` or `Text`, joined with a line feed |
| `CommandExecution`: `command` | A shell call named `shell`. The words are joined with spaces, in single quotes where a shell needs them |
| `cwd` | Of a `CommandExecution`: its directory. A `file:` URL, which becomes the path |
| `status`, `exit_code` | `failure` for `failed` or an exit code that is not 0, `success` for `completed` or the exit code 0 |
| `aggregated_output` | Of a `CommandExecution`: its result |
| `duration`: `secs`, `nanos` | How long before its end a call began that has no `started_at_ms` |
| `FileChange`: `changes` | A call named `apply_patch`. When its `status` is `completed`, the keys and each `move_path` are the files that it wrote |
| `stdout`, `stderr` | Of a `FileChange`: its result |
| `McpToolCall`: `server`, `tool`, `arguments` | A call named `<server>.<tool>`, and its arguments |
| `result.content`, `result.isError`, `error.message` | Of an `McpToolCall`: the text of its result, `failure` when `true`, and the result when there is no text |
| **`response_item`** | Only in a file without `item_completed`. By `payload.type`: |
| `message`: `id`, `role`, `content` | A prompt for the `role` `user`, a response for `assistant`: the texts as above, of the types `input_text` and `output_text` |
| `internal_chat_message_metadata_passthrough.content_item_kinds` | One word for each item of `content`. Of a prompt only those with `user.text` count: the program wrote the others |
| `function_call`, `custom_tool_call`: `call_id`, `name`, `arguments`, `input` | A call that is no evidence for a link: nothing says whether it ran a shell or what it wrote. `arguments` is JSON in a string |
| `function_call_output`, `custom_tool_call_output`: `call_id`, `output` | The call that ended, and its result: a text, or a list of items as above. The status is `unknown` |

The title of a session is its first own prompt that a person typed, also for a thread that another thread started.

### 5.5 Antigravity transcript files

What the reader of Antigravity's transcripts takes from them (provider `antigravity`, format `antigravity-jsonl`; one conversation of December 2026 was seen, by the names of its fields, `docs/research/more-agents.md`, DECISIONS D60). A file is JSON Lines. It is recognised when the first object among the first 1,000 lines has an integer `step_index` and strings `type`, `source` and `created_at`. A field that is not in this table is not read, and a line of another shape is an other line.

No line names the conversation. The native session ID is given with the file: by the hook, or, for a file that lies in a folder `<id>/.system_generated/logs/`, by that `<id>`, when it is a UUID. A file from which no ID can be had is refused with that reason. Beside `transcript.jsonl` the program writes `transcript_full.jsonl`, which has the fields that the first one cuts short (`truncated_fields`); where both lie in one folder the full one is read, whichever was named.

| Field | Where it goes |
|---|---|
| `step_index` | The order of the lines; a line whose number is not higher than that of every earlier line that counted is an other line, and so is one whose number is negative or no integer of 64 bits. Only a line of a type that is read (`USER_INPUT`, `PLANNER_RESPONSE`, `GENERIC`) counts. The ID of an entry is `step-<n>`, of a call `step-<n>-<k>` with `k` from 0 |
| `created_at` | The time of the entry. Of a call: its start |
| `type` `USER_INPUT`: `content` | A prompt. The entry keeps the whole text. Where the text begins with `<USER_REQUEST>`, the title of the session and its first prompt are what stands inside that element (every prompt of the conversation that was seen has it) |
| `type` `PLANNER_RESPONSE`: `content` | A response, when it is a string that is not empty |
| `tool_calls[]`: `name`, `args` | One call each, in their order, after the response of their line. `args` is an object (in both files of the conversation that was seen), and a string that holds the JSON of an object is read as that object; anything else gives a call without arguments. In the cut file each value inside `args` is itself JSON in a string (`{"CommandLine":"\"ls\""}`), in the full file the values are plain: a `CommandLine` or a `Path` that begins with `"` and is the JSON of a string is that string, and any other is taken as it stands (so a plain command that is nothing but one quoted word loses its quotes, which changes no decision) |
| `args.CommandLine` of a call named `run_command` | A shell call with that command (the entry names it `command`, as the other readers do) |
| `args.Path` of a call named `edit_file` | The file that it wrote, when the call is a success (so not when its result has an `error` or the `status` `ERROR`, and not when it has no result); that is what link evidence uses. The exclusion (`register.exclude`, REQ-PRIV-004) looks at the path of every such call, whatever became of it and however many calls came before it, also on a line that is an other line because its number goes back, is negative or is missing: a call without a result may have written the file, and its arguments hold text of the file either way. A `Path` that begins with `"` and is not the JSON of a string (a value that the cut file cut) is taken without that first `"`, and the escapes of JSON in it are read as in a string (`\u00e9`, `\\`, `\/`); one that the cut broke is left away, and so is a lone half of a surrogate pair; a backslash before what is no escape of JSON stays. A relative path is kept as it stands, as the other readers keep theirs, so that `register.exclude` sees it (a path that is dropped would let an excluded file's session be recorded) |
| `input_tokens`, `output_tokens` | Their sum, on the response of the line, or on its first call when it has no response; of a `PLANNER_RESPONSE` line with neither (one with `thinking` alone) the sum still counts for the session. `cache_read_tokens` is not read and not part of the sum: in the conversation that was seen it is higher than `input_tokens` on nearly every line, so it is not contained in it |
| `type` `GENERIC`: `content`, `error`, `status` | The result of the oldest call that waits for one: its text (`content` when it is a string that is not empty, else the text of `error`; an `error` that is `null` or empty is none), `failure` when there is an `error` or the `status` is `ERROR`, else `success`, and its `created_at` as the end of the call. A call waits from its line until its result, and no longer than the next `PLANNER_RESPONSE` or `USER_INPUT` line: a call that such a line finds waiting has the status `unknown` and ends at the time of that line (so a `git commit` whose result is missing does not claim the commits of the rest of the session), and one that waits at the end of the file has the status `unknown` and no end. Where the line that ends a call (its result, or the line that finds it waiting) has no time that can be read, the end is the time of the next line that has one, and without such a line the last time before it (a line that is not read for its content, an `ERROR_MESSAGE` or one whose number goes back, is not asked for its time either, and a time that no record can hold counts as none): the call did end there, and a call without an end would reach to the end of the session (second audit of M6-4). When several calls of one line wait and fewer results come than calls, nothing says which result is whose: all calls of that line are then `unknown`, ending at the line that ended the waiting, and the results that came are other lines. Without this, one missing result would give every later call its neighbour's result, and a command that failed could count as a commit that was made (in the conversation that was seen no response or prompt came while a call waited). A `GENERIC` line that ends a call is no other line; one that comes when no call waits is |
| `type` `ERROR_MESSAGE`, `thinking`, every other `type` | Not read: an other line |

Limits. An item of `tool_calls` that is no object with a string `name` is no call and gives no entry. The entries of a file count against the limit on lines of §5 (a call counts as a line), and a file over it is treated as a file with too many lines is. The ID from a folder name is taken in lower case, so that one conversation has one key. `transcript_full.jsonl` beside the named file is read only when it is a regular file in that folder, never through a symbolic link (ARCHITECTURE §7.2: the user named the other file). The session ID that is given with the file passes the same check as an ID read from a file: one that redaction would change is refused. A conversation that was first read from the cut file and later from the full one has two sources of which neither continues the other, and shows as diverged (ARCHITECTURE §5.3); `import` of a folder reads the full file where it is there, so this needs a full file that appeared later.

The provider's agent is `antigravity`; its client is `cli`, `ide` or `app` when a folder `antigravity-cli`, `antigravity-ide` or `antigravity` stands in the file's path, and is absent otherwise. No model and no version are known. The hook looks up the first eight entries of `workspacePaths`, ignoring duplicate paths. It groups absolute paths by common Git directory. Each repository gets a single event with all of its own paths (D107), even when the paths lie in different worktrees. There is no working directory for a file without a hook. If a further absolute path after the eighth entry differs from all paths examined, the call publishes no event. An invalid entry, an unresolved directory or a path in another repository sets `outside` on the groups that can be recorded. No event names a foreign directory. Sub-sessions: none are known.

## 6. Local files

Not shared, but versioned the same way (canonical objects with `t` and `v`), so an upgrade can read what an older version queued.

Events, `events/<time>-<pid>-<n>`: `<time>` is 20 decimal digits of nanoseconds since 1970, `<pid>` the writing process as 10 digits and `<n>` a counter as 6 digits, all padded with zeros, joined by `-`; the time is at most 2^64 − 1 and the process at most 2^32 − 1. Vectors for everything in this section: `vectors/local.json`.

Every event has `t`, `v` (1 unless the table says otherwise) and `at` (seconds since 1970), and no key that its table row does not name. The two IDs of a pair are of one object format. The `t` of a local file (an event or a state file) is 1 to 32 bytes of lower-case letters and `-`, beginning and ending with a letter; a file whose `t` is anything else, or is missing, is damaged. A file whose `v` is greater, or whose `t` has that shape and is not known to this version, is of a newer version: it is left where it is, not read and not counted as damaged (§3.0). (One state file is an exception: `packed`, below.)

| `t` | Keys |
|---|---|
| `commit` | `at`, `commit`, `worktree` (absolute path), `markers` (array of objects sorted by `provider`, one for each provider at most; each has `provider` and, when the marker named a session, `session`: a native session ID, ARCHITECTURE §5.2) |
| `rewrite` | `at`, `worktree`, `how` (`amend` or `rebase`), `pairs` (array of `[old commit, new commit]`, 1 to 256; a hook that is given more writes several events) |
| `session` | `at`, `provider`, `native` (native session ID), `phase` (`start`, `stop`, `end`), `transcript` (absolute path), `cwd` (absolute path); optional `outside`, only ever `true`: the agent's hook named, for the same conversation, a directory that is not in this repository (ARCHITECTURE §5.3, step 3) |
| `session` v2 | As for v1 with `provider` = `antigravity`, `phase` = `start` or `stop`, and a required `also` array of 1 to 7 other absolute paths. The sequence `cwd` followed by `also` increases strictly in byte order. A single directory always uses v1 |
| `child-end` | `at`, `provider` (`claude-code` or `codex`), `native` (a Claude Code parent native ID followed by a dot and a dot-free child ID, or a Codex native ID), `phase` (`end` only), `transcript` and `cwd` (absolute paths). No `outside`. Closes only a known session with this transcript (D106) |
| `pushed` | `at`, `remote`, `updates` in version 2 only, optional `pusher`: the process ID of the Git that pushes, when the hook could learn it (a `sync` clears the marker only when it read it before the drain with which it began and that process had ended by then, ARCHITECTURE §5.5 "Auto"; built with `M4-5b`). It is not the parent of the program that the hook runs, which is the shell of the hook and ends before the push does, but the farthest ancestor that is a `git` and whose child on the way names `pre-push` in its arguments. Written by `pre-push`; it only says that a push to the remote whose commits that remote follows was attempted (ARCHITECTURE §5.5) |

In version 2 of `pushed`, `updates` is an array of 1 to 256 distinct
lowercase SHA-256 digests (64 hex digits each) in increasing byte
order. For each proposed update hash five strings with a single NUL
between adjacent strings and no trailing NUL, in this order.

1. The ASCII string `gitregister push`.
2. The name of the code remote that received the push attempt.
3. The endpoint Git gave the hook as its second argument.
4. The full destination ref as bytes.
5. The new object ID in full lowercase hex, before peeling a tag.

The event's `remote` names the register to sync and can differ from
the code remote. No endpoint, ref name or object ID is copied into the
event in the clear. Version 1 is still a reminder. It contains no
proof of a code update and cannot start an automatic sync (D110).

Names give an order for reading, not a promise about time: two hooks can write at once and clocks can step. The drain therefore handles all `session` events first, then `commit`, then `rewrite`, each kind in name order. For `session` and `commit` events the result is the same in any order. `rewrite` events build on each other (A became B, then B became C), so their name order matters; the drain applies each batch to a fixed point, copying links along chains of pairs until nothing new appears, so that the result does not depend on the order inside one batch. A chain split across two drains whose events arrived in the wrong order is completed by `scan` where the reflog names the pair, which it does for an amend (ARCHITECTURE §5.10). A pair of a `rewrite` event stands for itself, so events that were split need no marker of completeness. `pushed` events are not handled by the drain.

Paths in events and state files are strings, so a worktree or transcript whose path is not valid UTF-8 cannot be recorded: the hook logs that once and does nothing. Paths inside commits are compared as bytes and are never stored.

State files are described in ARCHITECTURE §4.5; each packet that introduces one adds its keys here through the architect. A key that the table calls optional is absent when it has no value; every other key is always there, the ones that are true or false too.

Three state files can be larger than the 65,536 bytes of section 1, because what they count cannot fit: `facts` up to 32 MiB (33,554,432 bytes; the facts of a transcript that need more are used and not kept), `tried` up to 1 MiB (1,048,576 bytes), and `session-state` up to 66 times 65,536 bytes (4,325,376). Every other limit of section 1 holds for them.

| `t` | File | Keys |
|---|---|---|
| `captured` | `state/captured/<session id>` | (Where there are no locks neither `import` nor `scan` writes it: ARCHITECTURE §5.1, DECISIONS D89.) `path` (absolute path of the source file), `bytes` (its size on disk, including for a compressed file), `modified` (its modification time in nanoseconds since 1970, as decimal digits in a string, because a canonical integer ends at 2^53 − 1; absent when the capture ran within two seconds of that time, when the time is in the future or before 1970, and for a symbolic link), `parts` (optional, when the transcript of the session is several files, as a thread of Codex can be: one `{path, bytes, modified?}` for each file after the first, in the order in which the files are joined, each key as the one of the same name beside it, which are those of the first file; the session is unchanged only when every file is, and with `parts` that is known without reading one), `plain` (true when the stored transcript is the file byte for byte), `rules` (a name for the redaction rules, 64 hex digits; absent when the user named secrets), `snapshot`. No key holds a digest of the file (ARCHITECTURE §5.3) |
| `session-state` | `state/sessions/<session id>` | What the `session` events of one session said, folded so that the order in which they are read does not matter and neither does a repeat. `provider`, `native`; `first` and `last` (the smallest and the greatest `at`); `phase` (that of the latest event: the greatest `at`, and among equal times `end` after `stop` after `start`; the session is open unless this is `end`); `transcript` and `transcript_at` (the path of the latest event, and that event's `at`; of two events of one time the smaller path); `dirs` (the distinct `cwd` values, sorted by their bytes, at most 64) and `more` (true when a 65th was left out: the greatest in that order goes; such a session counts as present in every worktree); optional `outside`, only ever `true`: an event of the session had it. It is never taken away, and every snapshot made after it is `mixed`; a current snapshot that is `repo` is replaced at the next drain that can make a new one (ARCHITECTURE §5.3, which names when none can be made and says that a snapshot after a `mixed` one is `mixed` also when this file was lost) |
| `facts` | `state/facts/<session id>` | What the link decision needs of a transcript (ARCHITECTURE §5.2), read from the transcript as it is stored, after redaction, so that this file holds nothing that the store does not. `snapshot` (the snapshot it was read from; the file is used only while `captured/<session id>` names the same snapshot and is itself current, or, when the transcript cannot be read, while the ledger calls that snapshot current: ARCHITECTURE §5.2, DECISIONS D82, D88); `parent` (a session key), `first`, `last` (times), each absent when the transcript has none; `partial` (true when a limit below was reached, a non-absolute name was left out or the adapter reported incomplete facts); `edits`, an array of objects with `path` and, when known, `at`; `calls`, the shell calls, an array of objects with `cwd`, `start`, `end` (each absent when unknown), `commits` (true when the command names a Git command that makes a commit), `words` (the hex words of its output, lower case, sorted, distinct) and, optional and only ever `true`, `made` (the output has at least one line that Git prints for a new commit, ARCHITECTURE §5.2, row `tool-commit`, and `words` has the ID of every such line; absent when it has no such line, when words were left out so that one of those IDs can be missing, and in a file that a version before packet M3-10 wrote, where the call counts as one without such a line). Limits: 65,536 edits, 65,536 calls, 4,096 words in a call and 65,536 in the file, 4,096 bytes in a path (a longer one is left out). No key holds a command, an output or any other text of the transcript |
| `consent` | `state/remotes/<remote>/consent` | What the person was shown when they ran `share` (ARCHITECTURE §5.5). `at`; `level` (`ledger` or `all`); `fetch` and `push` (arrays of URLs, sorted by bytes, without repeats, each 1 to 4,096 bytes without U+0000; `push` is not empty); optional `commits` (a remote name). The URLs are stored as Git resolved them, with a password if they hold one: the file is readable by its owner only, and no message shows a URL other than without the part before `@` and without a query or fragment. The part before `@` is that of the host: `https://name:word@host/path` is shown as `https://host/path` and `name@host:path` as `host:path`; a path on this machine is shown whole, also with an `@` in it; where a password is written so that no Git could use the URL, less is shown rather than more. A file of a newer version means that nothing is sent |
| `trusted` | `state/remotes/<remote>/trusted` | `at`; `commit`: the last ledger commit that was accepted from that remote (REQ-LEDGER-005). Written after each merge (of a fetched ledger, and of the commit that a push put on the remote) and by `sync --accept`. It belongs to the remote's name and stays when the URLs change. No file means that nothing was accepted yet, unless the store has `refs/register/remotes/<remote>/ledger`: then that commit is the trusted one (the file was lost, the ref was not). Where both are there, what was accepted last is the ref's commit when it continues `commit`, and `commit` otherwise (ARCHITECTURE §5.5, step 4: a run that was killed after the ref moved and before this file was written has accepted the newer one). A file that is damaged or of a newer version means that nothing from that remote is merged until `sync --accept <remote>`; `fetch` and `sync` report that remote as `replaced`, and the sentence says that the record of what was accepted cannot be read |
| `remote-error` | `state/remotes/<remote>/error` | Why a `fetch` or `sync` did not finish with that remote, when the reason stays until somebody acts. `at`; `kind`, one of `refused` (a push), `unsigned` (the commit to publish could not be signed), `invalid` (the fetched ledger, or its union with the local one when the two together are over a limit of ARCHITECTURE §7.2: the union is then not made, and the sentence names the limit and says that the two together are over it, not that the remote is at fault), `replaced`, `missing` (its history), `incomplete` (the store could not be made whole; written although it can pass by itself, it is the one kind that the automatic sync tries again, and a fetch that succeeds removes the file); optional `ref` (the ref of the remote, under `refs/register/`); optional `url` (as Git prints it, without a name and password); optional `words` (what the remote or Git said, at most 1,024 bytes, cut at a character; text from outside, escaped wherever it is shown, and never a part of a transcript). A remote that cannot be reached leaves no file. A file that is damaged or of a newer version counts as a refusal that is remembered. Written once by the run that failed, in a hold of `lock`, and never over a kind that stands before its own in this order: `unsigned`, `refused`, then `invalid`, `replaced` and `missing`, then `incomplete`. Removed by the run that succeeds in what had failed (ARCHITECTURE §5.5), and by a `sync` by hand before it tries. The file so says why *a* `fetch` or `sync` did not finish, not why the last one did not |
| `purging` | `purging/<session id>` | A purge or a scrub that is not finished in this clone or on a remote (ARCHITECTURE §5.6; DECISIONS D70). It is written before the tombstone. `session`, the session key (before the tombstone nothing else names it: the file's name is a hash); `at`, the time that the tombstone carries, and for a tombstone that arrived its `at`, so that a run after a kill writes the same record; `kind`, `purge` or `scrub`; optional `here`, `true` while the removal in this clone is not known to be finished: it is written with the file and dropped only when a removal ended without a failure and the store then had no object that no ref of gitregister reaches and nothing that a killed Git left under a temporary name (DECISIONS D94 point 5); without locks only `repair --nothing-running` drops it (ARCHITECTURE §5.1, DECISIONS D94); absent when only remotes wait, so that not every `sync` and `fetch` removes again; `remotes`, an array in the order of their names of `{remote, noted, ref?, last?, isOrdered?}`: the remote's name; `noted`, a stamp `<time>-<pid>-<n>` as in the name of an event, new whenever the remote is put into the file and whenever a `sync` notes a push there, so that no entry is ever one that it was before (DECISIONS D75); the commit that the store knew as that remote's ref of the session when the entry was written, or that a `sync` of this clone pushed there after the purge began (absent when none is known); how the last try ended there (`refused`, `unreachable`, `kept moving`, `not signed`, `unfit`: the results of §8 that leave a remote in the file; absent before the first try); and `isOrdered`, `true` when a person ran `purge` or `scrub` for the session in this clone, absent when a tombstone brought the deletion, which is then carried to that remote only with a consent that stands (an entry that is added later is ordered when an entry of the file is, or when the file has no tombstone yet and names no remote); optional `held`, an array of snapshot IDs in ascending order: the new snapshots that this clone holds only because this scrub fetched content to redact it (ARCHITECTURE §5.6), absent when there are none. A remote leaves the array when it is done or has nothing of the session, and then only when its `noted` is what the purge read before the look that found it so; and when it is given up, which has no look and compares nothing. `remotes` may be empty while `here` is there. The file goes when neither `here` nor a remote is left in it, and with it a snapshot of `held` is dropped here when a remote took it; one that this scrub sent to no remote is kept (ARCHITECTURE §5.6: the redacted transcript would otherwise exist nowhere). A clone that had the transcript before the scrub writes no `held` and keeps its copy. A file that is damaged or of a newer version is kept, reported by `status` and `doctor`, and makes every `sync` and `fetch` say that a deletion is waiting that it cannot read; `purge <session>` replaces a damaged one and stops before any write at one of a newer version |
| `sharing` | `state/sharing/<session id>` | `at`; `state` (`never` or `allow`). A file that is damaged or of a newer version counts as `never` |
| `tried` | `state/tried` | Version 2 exactly when `watch` is present (D108, below). Otherwise version 1. `events`: an object from the name of an event to the number of times its handling failed, 1 or 2 (at the third failure the event is moved to `events/failed/` and its entry goes); at most 10,000 entries, and an entry whose event is gone is dropped. `decided` (always there, also when empty): the names of the `commit` events that wait (ARCHITECTURE §5.2, decided again) and whose latest decision took in all the news there was, sorted by their bytes, without repeats, at most 10,000; a name whose event is gone is dropped. A waiting commit that is named here is not decided again until there is news; one that is not named is decided in the next round that has room for it. `scan` and `import` clear every name in `decided` before storing a new capture (ARCHITECTURE §5.10). A name goes when news arrives that a round cannot use: the decision failed, the round had no room for the commit, or the repository was busy (a rebase under way) while the commit was due for a decision, for a captured session or for any other reason. `decided` also names the `rewrite` events that a round has handled and that stay on purpose: their old commit is not decided yet, or their new commit is gone and their 60 seconds are not over (ARCHITECTURE §5.1). A rewrite that is named here is no work until there is news: no event of its old commit, and no rewrite that leads to that commit, is in the queue any more, or its 60 seconds (those of the last rewrite of its chain) are over. A rewrite that failed or whose own worktree is busy is not named. The names share the order, the bound and the rule for a name whose event is gone; a file without rewrites has the bytes it had before (DECISIONS D56). Optional `unreached`, absent when it would be empty (a file without it has the bytes it had before): an object from the name of a `commit` event to the time, in seconds, at which a drain first found that nothing reaches its commit and that no rewrite in the queue names it (ARCHITECTURE §5.1); at most 10,000 entries; an entry goes when its event is gone, when its commit is reached again or when a rewrite names it; a time later than the drain's own counts as the drain's time |
| `packed` | `state/packed` | `kib`: what the store weighed when a drain last packed it (ARCHITECTURE §5.1, "Packing"), in KiB, an integer from 0. The weight is what `git count-objects -v` says: its `size` and `size-pack` together, and 12 for each loose object (`count`) and 2,048 for each pack (`packs`). Only the drain of a hook writes the file: before it packs the store, after that, and when the store weighs less than the file says. A file that is missing or damaged counts as 0. So does one of a newer version, and it is replaced: the one exception to the rule above, because the file holds nothing that cannot be had again |
| `verified` | `state/verified` | `commit`: the ledger commit up to which `verify` found nothing wrong. Written only by a `verify` whose structure, history and content results have no failure (content that was not checked for lack of a transcript or of anything new counts as none), and removed by a full check that fails; a file that is damaged, of a newer version, or that names a commit the ledger does not have makes the next check a full one. `signed` (optional): the ledger commits of remotes whose signatures, with those of all commits before them, a check accepted; an array sorted by name without doubles, at most one for each remote. A check of signatures that passes, or that finds no ledger of a remote, writes the commits that it began from and never older ones; an empty array is not written. `signedFrom` (optional, only beside `signed`): the commits that `register.<remote>.signedFrom` named for the remotes with a ledger here when `signed` was written; an array sorted by name without doubles, absent when there was none. `signed` then says nothing of these commits and those before them, and it counts only for a check for which the same commits are named. The two are written, kept and dropped together. When `signedFrom` is damaged, no signature is accepted yet, and the limit of 64 KiB holds for both together. A full check of signatures that fails drops the member; every other check keeps it. A missing or damaged member, or one that would make the file larger than 64 KiB, means that no signature is accepted yet, and `commit` is used all the same. A version from before this member calls the file damaged and does a full check. |
| `since` | `state/since` | `at`: when `init` first made the register here. Written once, by the `init` that creates the directory `state/`, and never replaced. A file that is missing, damaged or of a newer version means that the time is not known: `scan` then asks for `--since` |
| (no record) | `state/paused` | An empty file. Only that it exists counts (ARCHITECTURE §5.9); what it holds is never read |
| (no record) | `state/drafts/<session id>` | An empty file. The ID is the session key’s hash (§2). Its presence counts as local evidence when a purge or scrub arrives. D112 and ARCHITECTURE §§5.1 and 5.6 give the write and removal order. Its contents are never read. |

**Silent-session observations (D108).** The optional `watch` in `tried` is an
array of 1 to 64 rows, strictly increasing by the bytes of the first
two fields together. Each row is `[event, sessionId, [stateHash, filesHash]]`.
The event name must occur in `decided`. The session ID is the hash in
§2. Both tags are lowercase hexadecimal SHA-256, 64 digits each.

- `stateHash` covers the exact canonical bytes of the session state.
- `filesHash` covers a concatenation in increasing path byte order. For
  each file append its UTF-8 path, one zero byte, its length in bytes
  and its modification time in nanoseconds since 1970-01-01 UTC.
  Both numbers are unsigned, eight bytes, most significant byte first.

Retry counts, decisions and unreached times take precedence over
observations within the 1 MiB limit. The writer only records files it
considered for a waiting commit. A new decision replaces its observations.
Removing a decision drops the associated rows. Dropping the last row
restores the version 1 spelling. These local hints never enter the ledger.

## 7. Commit trailer

`Agent-Session: <session key>`, one trailer per session, added only by `prepare-commit-msg` when `register.trailer` is true and the committing process names its session (REQ-LINK-005, ARCHITECTURE §5.2). It is added as the last line of the message: after a blank line, or directly after the last line when the message's last paragraph already consists of trailers (lines of the form `Token: value`, the token of letters, digits and `-`). The first paragraph of a message is its subject and never counts as trailers, as for Git: under `fix: a typo` the trailer stands after a blank line. Empty lines at the end of the message stay, except after a last paragraph of trailers, which the new one joins. The added lines end as the last line of the message that has an end does (LF or CRLF). A message without any text gets no trailer: Git refuses to commit an empty message, and a trailer would make it commit. A line of the message that already is this trailer, the name in any letter case, is not added again. Readers accept the trailer name in any letter case and ignore values that are not valid session keys.

**Reading** (ARCHITECTURE §5.7; DECISIONS D52). A reader takes a message as naming a session for each of its lines, wherever the line stands, that is `Agent-Session:`, then blanks or none, then a valid session key (§2), once a CR at its end and blanks (space, tab) at both ends are taken away; the letters of the name are compared without regard to ASCII case. Any line and not only the last paragraph, because a squash on a forge puts the messages of the squashed commits into the body with their trailers. Each key counts once; the first 64 are read, and a message that names more makes what is said of its commit incomplete (`mayBeIncomplete`). Nothing else in a line names a session: no key in running text, no key with something behind it.

An **agent mark** for `check --policy linked` is such a line, or the e-mail address of a known agent as the commit's author, its committer, or in a line `Co-authored-by: <name> <address>` (the name may be missing; `Co-authored-by` compared as above, the address taken between the last `<` and a `>` that ends the line). Addresses are compared whole and without regard to ASCII case. The line is read as bytes for this: a name that is not UTF-8 does not hide the address. The built-in list, to which `register.check.agent` adds:

| Agent | Address | Known from |
|---|---|---|
| Claude Code | `noreply@anthropic.com` | its documentation of the `attribution` setting |
| Codex | `noreply@openai.com` | reports of its `commit_attribution` setting; not confirmed from the vendor's pages (D52) |
| Cursor | `cursoragent@cursor.com` | third-party reports; not confirmed from the vendor's pages (D52) |

## 8. Documents of the query commands

What `--json` prints (REQ-QUERY-006). One document on one line. A key marked `?` is absent when the value is not known; a key has one type, except for the explicit `null` values below. The AgentSession view has its own rules in §5.2. `rangeIsCut` says that a range was asked for in a shallow clone, where it ends with the history that the clone has. A `subject` is the first paragraph of the commit's message as one line and has at most 4,096 bytes: a longer one is cut at a character boundary, and the object that holds it has `subjectIsCut: true`, a key that is absent otherwise (packet M5-11). A commit that is here and whose message could not be read, because Git's answer for that commit alone is over the host's limit, has `isHere: true`, no `subject` and `mayBeIncomplete: true`; the text forms print `(its message is too large to be read)` in the place of its subject, the command ends with status 0, and a filter that would need the message (`log --agent-only`) names each such commit that it leaves out. Later versions add keys and add values to the closed lists below; they remove and rename nothing. Times are UTC in the form `2026-09-29T17:38:18Z`; IDs are full lowercase hex. Every text that came from a transcript, a record or Git is the value itself, with what a reader cannot see written as JSON escapes (ARCHITECTURE §7.5). The examples in `crates/cli/tests/json/` are compared whole with real output.

**Session** (in `show` and `sessions`):

| Key | Value |
|---|---|
| `key`, `id` | the session key and the session ID |
| `provider` | `{kind, agent?, client?, model?, version?}` |
| `startedAt?`, `endedAt?`, `tokens?`, `title?` | from the current snapshot's entry and manifest |
| `steps?` | `{prompts, tools, responses}` |
| `transcript` | `{state, snapshot?, olderSnapshot?, bytes?, format?, otherSnapshots, scrubbedSnapshots, removedAt?}`. `state` is one of `here` (in this clone's session ref or a store's ref of a remote, ARCHITECTURE §5.5), `older` (only an older readable snapshot is here, named by `olderSnapshot`, while `snapshot` still names the current one), `not here`, `never captured`, `purged`, `scrubbed`, `newer format`, `damaged`. `otherSnapshots` are the current snapshots besides the one shown, when the session diverged |
| `diverged` | whether more than one snapshot is current |
| `parent?` | `{key, id}`: the session that started this one, when its entries name one (§3.3). Entries that disagree, which only a false entry makes, are settled so that a session always has one answer: the entries of the current snapshot count, and of different entries of that snapshot the one with the smaller record ID; a session without a current snapshot (purged, scrubbed, not captured whole) is settled as §3.3 settles it for the family. When the manifest is here its `parent` is shown, which is one of those entries. The text forms say it on the session's own line with the parent's key (`started by claude-code:3f9a…`, the name that the other lines of the same output show and that every command takes), and the text, Markdown and HTML forms of `transcript` say it in their head: a sub-agent's session is never shown as if it stood alone, in any output (REQ-CAPTURE-010) |
| `started?` | how many sessions name this one as their parent, each session counted once, for the parent that the ledger's entries give it by the rule of `parent`. Only a document that was made from every session of the ledger has it: `sessions` without a range, and the head of `transcript` in its text, Markdown and HTML forms. There 0 is written, and the key is absent when the ledger is over the limits within which it is read whole (`linksNotRead`). `show`, `log`, `blame` and `sessions <range>` read the sessions of their commits only, would count too few, and do not have the key; they still name the `parent`. A record of a newer format about any session can hide one that this session started, so with such a record in the ledger the count is said to be possibly incomplete, by the sentence and under the condition that `sessions` has for its list (REQ-NFR-007, §3.0); `transcript` says it on standard error, where its other notes go, and not in the page. The text forms say it when it is not 0 (`started 3 sessions`) |
| `mayBeIncomplete` | whether a record of a newer format touches the session (§3.0) |

**`show`**: `{commits, rangeIsCut, mayBeIncomplete, queueNotRead}`. `queueNotRead` is true when events waited and the drain before the answer could not come to its end (ARCHITECTURE §5.1): what they tell of is not in the answer. Each commit is `{id, subject?, isHere?, sessions, mayBeIncomplete}`, in the order asked for. Each of its sessions is a Session with, in addition: The text form shows the first link of a session of a commit and says how many more there are; with `--all` it shows all.

| Key | Value |
|---|---|
| `links` | one `{kind, evidence, origin?, at, observations}` per logical link (§3.1): `evidence` is the union of the tags of its observations, `at` the earliest, `observations` their number. Empty for a pair that is withdrawn |
| `withdrawn`, `withdrawnAt?` | whether the pair is withdrawn, and since when; such a pair is listed only with `--all` |
| `withdrawals` | every withdrawal of the pair, the oldest first: `{at, answered}`, where `answered` says that a person linked the pair again afterwards (§3.2). The text form shows them with `--all` |
| `firstPrompt?` | `{text, bytesLeftOut}`: the start of the first prompt, from the `prompt` of the current snapshot's manifest (§4) and from nothing else: no transcript is opened for it. `text` is at most the first three lines and 240 bytes of `start`, cut at a character boundary and trimmed at its end; `bytesLeftOut` is the manifest's `bytes` less the bytes of `text`. Absent when the manifest has no `prompt` |

**Named sessions.** In `show`, `log`, `blame` and `resolve` each commit also has `named`: the sessions that its message names and that it has no link to that counts, without those of a withdrawn pair (ARCHITECTURE §5.7), as `{key, id, hasEntry}` in the order of the message; `hasEntry` says whether the ledger has a SessionEntry of that session (one lookup by path; whether some other commit links it is not looked for). The text forms list them under the commit's sessions with the words "named in the message, not recorded" and the `resolve` command that records them. In `sessions` with a range a session that is only named is not listed.

**`log`**: the document of `show` with `hasMore` in addition: whether the range has another commit that passes the filter after the `-n` results. A tail of filtered-out commits gives `false`. A failure to read a batch, including a single commit over the links limit, stops the walk with status 2. Earlier output can remain. The commits are in the order of `git rev-list`. With `--agent-only` or `--no-agent` it holds only the commits that the filter keeps.

**`blame`** (`-L` takes two positive decimal line numbers separated by a comma, inclusively): `{path, rev?, hunks, commits, historyIsCut, mayBeIncomplete, queueNotRead}`. `path` is the file's path from the top of the repository, also when the command was called in a subdirectory (in a bare repository: from the top of the tree). `rev` is the whole ID of the commit that the argument led to, not the argument; absent when the file of the working tree was blamed. `historyIsCut` says that the clone is shallow and a blamed commit has no parent in it, so that lines blamed on it may be older (ARCHITECTURE §5.7). `hunks` are the runs of lines that Git blames on one commit, in the order of the file: `{start, lines, commit?, originalStart, originalPath?}` with line numbers from 1; a hunk without `commit` is not committed yet. `originalPath` is the file's path in the blamed commit and is absent when that is `path`. The `originalPath` values of one document have together at most 16 MiB (16,777,216 bytes): a history that needs more is refused with status 2 and a sentence that names the limit and `git blame`, because a repository can hold a name of any length and repeat it in every hunk (audit of M5-3; ARCHITECTURE §5.7). `commits` has each blamed commit once, in the order of its first hunk, in the shape of `show`. The document has no text of the file.

**`resolve`**: `{commits, rangeIsCut, isWritten, candidatesNotSearched, queueNotRead}` (`rangeIsCut` as for `show`: a range was requested in a shallow clone, even if it ends before the shallow boundary, and a cut range of `--from` sets `mayBeIncomplete` of the commit). Each commit is `{id, subject?, named, candidates, from, written, leftOut, mayBeIncomplete}`. `candidates` is an array of `{origin, sessions}` (`sessions` as `{key, id}`), empty with `--from`; `from` is the same shape for the commits of `--from` that have sessions, empty without it. `written` is an array of `{session: {key, id}, evidence, origin?}` with `evidence` one of `trailer`, `range`, `patch-id`; without `--write` it is what `--write` alone would record; the candidates stand in `candidates`, and `--accept-candidates` without `--write` is refused with status 2 (packet M5-4), so a preview never counts a candidate as written. `leftOut` is an array of `{session?, evidence, origin?, reason}` (`session` as `{key, id}`) with `reason` one of `is the commit itself`, `withdrawn` (the pair has a Void, open or answered), `already linked` (the pair has a link that counts and is not `derived`), `already recorded` (a link of this commit, session and origin holds this evidence), `candidate not accepted`, `not stated` (a named session, with `--from`); when several hold, the first of this list is said. `session` is absent in one case only: a commit of `--from` that is the commit itself and has no session, which is one item with that commit as `origin`. `candidatesNotSearched` is true when no candidate was looked for: the ledger is over the limits within which it is read whole, the clone is a partial one in which patches cannot be made without a fetch, or Git makes no patch at all (ARCHITECTURE §5.7). The `sessions` of a candidate leave out those that the commit has already, and a commit has at most one candidate for each session. A commit's `mayBeIncomplete` is also true when some commits could not be compared with it: files are missing in a partial clone, the commit stands where a shallow clone's history ends, a patch has a part that Git does not show as text, or Git could not make the patch of a linked commit (ARCHITECTURE §5.7).

**`why`**: `{path, line, rev?, result, reason?, commit?, session?, sessions, tool?, prompt?, mayBeIncomplete, queueNotRead}`. `result` is `exact`, `candidate` or `unavailable`. `reason` is absent for `exact`; for `candidate` it is `no tool call matches` or `line too short`; for `unavailable` one of `not committed`, `no link`, `transcript not here`, `never captured`, `purged`, `scrubbed`, `damaged`, `newer format` (with several linked sessions, the first of this list that holds for one of them, after `transcript not here`). `commit` is the blamed commit in the shape of `show`. `session` (`{key, id, parent?}`) is the session of the writing call; `sessions` are all that were looked at, as `{key, id, state, parent?}` with `state` as in `transcript.state`; `mayBeIncomplete` is also true for an `exact` answer when one of them could not be read (ARCHITECTURE §5.7); `parent` (`{key, id}`) is the session that started a sub-agent, as the ledger's entry names it (REQ-CAPTURE-010). `tool` is `{name?, summary?, at?, entry, bytesLeftOut}` (`name` is absent when the transcript has none; `name` and `summary` are cut as in the text, and `bytesLeftOut` is what both cuts left out together; `at` is a time in whole seconds, as every time of these documents) and `prompt` is `{text, bytesLeftOut, entry}`, where `entry` is the entry's ID in the transcript as `transcript --json` gives it.

**`stats`**: `{range, commits, providers, authors, paths, otherPaths, note, mayBeIncomplete, queueNotRead}`. `range` is `{commits, isCut}`; `commits` is `{all, linked, namedOnly}`; `providers` is an array of `{kind, commits, sessions}`; `authors` of `{address, commits, linked}`; `paths` of `{path, commits, linked}` (at most 20) and `otherPaths` is `{paths, commits, linked}` for the rest; `note` is the fixed sentence of ARCHITECTURE §5.7. Arrays are ordered by `linked`, then `commits`, both falling, then by name.

**`forge sync`**: `{forge, project, isDryRun, commits, alreadyLinked, notOnForge, leftToResolve, rangeIsCut, mayBeIncomplete, queueNotRead}`. `commits` has the commits that the forge was asked about and that a merged request names as its own, one element for each commit and request, in the order of the range and then of the requests' numbers, so an `id` can come twice; `alreadyLinked` is the number of commits with a link that counts, also one that came while the forge was asked; `notOnForge` the number that the forge does not have; `leftToResolve` the number that belong to a merged request which names another commit; `rangeIsCut` and `mayBeIncomplete` as in `resolve`. Each commit is `{id, request?, written, leftOut, notes, mayBeIncomplete}`: `request` is the number; `written` and `leftOut` as in `resolve` (evidence `forge:github:<n>` or `forge:gitlab:<n>`; two more reasons: `no link for the origin`, whose entry has no `session`, and `is the commit itself`); `notes` is an array of the closed words `commit list was cut`, `commit list is gone`, `merged by rebase`, `way of merging is not known`. **`forge comment`**: `{forge, project, request, isDryRun, action, body, records, deleted, found?, createdId?, showingHeld}` with `action` one of `created`, `replaced`, `unchanged`, `left` (a comment there has another text that was made from as many records or from more, or it is in a newer format; ARCHITECTURE §5.11); `records` is the number of ledger records the body was made from; `deleted` is the number of further comments of its own that the run removed; `found` is `{id, format, records, isOfThisRun?}` of the comment that was kept, when there was one, and with `left` of the comment that was left; `isOfThisRun` is there and true when this run created the comment and then had to leave it as it is; `createdId` is there when this run created a comment that stays and that `found` does not describe, and is its ID as the forge gives it (also when the forge does not list the comment yet, or somebody deleted it at once); `showingHeld` is an array of the IDs, as the forge gives them and in rising order, of the comments of its own that stay and show a link or a capture of a session that this clone holds back (empty when there is none; a comment of a newer format is not read and is never in it).

**`forge comment`** returns `{forge, project, request, isDryRun, action, body, records, deleted, found?, createdId?, showingHeld}`. The project path belongs to `github` or `gitlab`. The request number is local to it. The action is `created`, `replaced`, `unchanged` or `left`. A dry run describes the proposed action. `body` is the proposed Markdown, including the marker and the stamp. `records` is the count in that stamp. `deleted` counts duplicates removed. When present, `found` is `{id, format?, records?, isOfThisRun?}` for the comment found, with the fields that were readable from its marker. `isOfThisRun` is present and true only for a comment this run created and then had to leave. `createdId` names a comment created and kept. `showingHeld` lists the IDs of comments whose text still shows links or captures the clone holds back (D91 and D95).

**`check`**: `{result, range, policies, queueNotRead}`. `result` and each policy's `result` are one of `holds`, `violated`, `not checked`; the document's is `violated` when any policy's is, else `not checked` when any is, else `holds`, and with `not checked` the document has the `error` member of every status 2 (ARCHITECTURE §5.7, §7.5). When the command ends before any policy is looked at (no store, no local ledger, a range Git cannot list), the document is `{error}` alone. `range` is `{commits, isCut}`. Each policy is `{policy, result, checked, failures, notChecked, doesNotEstablish}`: `checked` is how many things it looked at (marked commits, sessions, published commits); `failures` and `notChecked` are arrays of `{commit?, session?, snapshot?, remote?, ledgerCommit?, mark?, reason}` (`session` as `{key, id}`; `mark` is `named` or `address`; `snapshot` is there for every item of `transcripts` that is about one); `doesNotEstablish` is an array of the fixed sentences of ARCHITECTURE §5.7, the same with every result. For `linked`: "`linked` does not see an agent's commit that carries no mark." and "A link says that a session was recorded with a commit, not that the session wrote its changes." For `transcripts`: "`transcripts` does not compare a transcript with what the agent did." For `signed`: "`signed` is about the signatures on the commits of the published ledger, which Git judges with the keys this user trusts; it does not say that a record is true." and "`signed` does not cover a link that is not published yet." A session that counts as never captured over an unread queue has an item `queue not read` of its own beside the one of the range. The reasons, by policy: `linked`: `no link`, `no link to the named session`, and not checked for `range is cut`, `newer format`, `links not read`, `too many named sessions`, `queue not read`; `transcripts`: `never captured`, `purged`, `scrubbed`, `damaged`, `no remote has it`, and not checked for `not here`, `remote not reached`, `newer format`, `links not read`, `range is cut`, `queue not read`; `signed`: `not signed`, `not accepted`, and not checked for `no remote ledger`, `history not read`, `cannot verify`.

**`verify`** returns `{structure, history, content, signatures}`. Each has `result` (`pass`, `fail`, `not checked`) and, for `not checked`, a `reason`. The first three have `problemCount` and `problems`. The latter is the bounded list of the first problems, each `{name, commit?, file?, problem}`. The count includes problems beyond that list.

| Check | Other fields |
|---|---|
| `structure` | `records`, `newerFormat` |
| `history` | `ledger` (`local`), `commits` |
| `content` | `transcripts`, `sessionsWithoutTranscript`, `newerFormat` |

When the coverage is known those three checks also say `covered: "all of it"` with `because`, or `covered: "since the last check"` with `since` naming the earlier ledger commit. `--full` asks for all of it.

**`verify`**, the member `signatures`: `{result, reason?}` when nobody looked, else `{result, reason?, checked, accepted, unsigned, refused, notVerified, acceptedEarlier, leftOut?, remotesNotRead, commits}`. `checked` is how many commits this check looked at, and the four after it are what it found for them; `acceptedEarlier` is how many an earlier check accepted and this one did not look at. `leftOut` is how many commits need no signature because of `register.<remote>.signedFrom`; they are in none of the other counts. It is there only when the key counts for a remote with a ledger here, also when it is 0. `remotesNotRead` names the remotes whose ledger could not be listed whole. `commits` is an array of `{commit, remotes, reason}` with at most 10,000 items; `reason` is `not signed`, `not accepted` or `cannot verify`.

**`sessions`**: `{sessions, rangeIsCut, mayBeIncomplete, linksNotRead, queueNotRead}` (`queueNotRead` as for `show`). Each is a Session with `commits` (the number of commits it is linked to) or, when a range was given, `commitsInRange`. `linksNotRead` is true when the ledger is over the limits within which it is read whole: then no session has `commits`, and a session that the ledger knows only from links is not listed. The text form says both in a last line. A range is never answered in part, and with a range `linksNotRead` is always false: a range is answered from the links of its own commits, which are read whole whatever the size of the ledger.

**`link`, `unlink`**: `{result, commit: {id, subject?, isHere?}, session: {key, id}, wasLinked, recordsWritten, sessionPurged, mayBeIncomplete}`. `result` is one of `linked`, `linked again`, `already linked`, `withdrawn`, `already withdrawn`.

**`init`**: `{dryRun, store, program?, gitHooks?, agentHooks?}`, and `error` beside them when no Git hook could be installed (status 2). With `--dry-run` the document is the same and says what would be done. `store` is `{path, objectFormat, result}` with `result` one of `created`, `unchanged`. `program` is the path of the binary that the hooks call; absent when they call whatever `gitregister` is on `PATH`. `gitHooks` is `{way, hooks}`, absent in a bare repository; `way` is `files`, `config` or `lines` (ARCHITECTURE §5.9). `hooks` has one step for each thing done or left, so a hook that moves from one way to another has two: `{hook, path, setting?, result, reason?, byHand?, command?}`. `path` is the file that the step is about (a hook file, or the configuration file), `setting` the section of the configuration when the step is there. `result` is one of `created`, `added`, `updated`, `unchanged`, `removed`, `deleted`, `left`, `notPossible`; `reason` comes with the last two, and `byHand` with a `notPossible` that the person can complete: the one line to add. `command` comes with a step that left a hook file without its executable bits because the file has lines of somebody's own (a `removed` of `uninstall` or of a move, ARCHITECTURE §5.9): the one command that gives the bits back, `chmod +x` and the path quoted for a POSIX shell; `reason` then says why the file stayed. It is never a line for a hook file. `agentHooks` is a list of `{agent, path?, result, reason?}` with the same results, absent with `--no-agents` and in a bare repository without `--agent`; `path` is absent when the agent's directory cannot be told.

**`doctor`** returns `{checks}` in display order. Each check is `{check, result, found, fix?}`. The result is `ok`, `warn`, `fail` or `skip`. Warnings and failures carry `fix`.

**`repair`** returns `{steps}` in execution order. Each step is `{step, done, remaining}`. The first two are strings. `remaining` is an array of `{what, advice}` including any work the command could not finish.

**`import`** returns `{result, session, snapshot, bytes, redactions, scope, replaces, currentSnapshots, mayBeIncomplete, skippedEnv}`. `session` is the key. `result` is `captured`, `completed`, `unchanged`, `already recorded`, `purged` or `excluded`. `snapshot`, `bytes`, `redactions` and `scope` are `null` when the command has no content to describe. Otherwise these give the snapshot ID, byte count, `{total, byKind}` (counts by detector name, or `null` for `byKind` when only the total is known), and `repo` or `mixed`. `replaces` lists snapshot IDs. `currentSnapshots` is a count. `skippedEnv` lists variable names, never values.

**`redact --check`** returns `{findings, isInRepository, skippedEnv}`. Each finding is `{kind, line, bytes}` with a detector name, line number and byte count. The text that matched is absent.

**`status`**: `{store, isStoreDamaged, capture, recorded, waiting, drain, lastFailure, disk, purgingHere, remotes}`. `purgingHere` is the number of sessions whose deletion is not finished in this clone (a `purging` file with `here`); the text has it in the row of the deletions, which is printed when this number or one of a remote is not 0. `store` is `{path, objectFormat}`, or `null` when there is none or it cannot be opened. `capture` is `{isPaused, hasAgentHooks}`. `recorded` is `{sessions, sessionsWithoutTranscript, sessionsWithOlderTranscript?, links, withdrawn, newerFormat, recordsNotOpened, lowerBounds}`, or `null` when the ledger cannot be counted. `sessionsWithOlderTranscript` counts sessions without the current transcript that still have an older one here. Omit it when the refs did not settle during the count. Above the record limit the command counts names instead, giving `{countedByName:true, sessionsNamed, sessionsWithContentHere, sessionsWithTombstonesOnly, linkRecords, commitsWithLinkRecords, voidRecords, tombstones, unknownClassRecords, lowerBounds}`. `waiting` is `{events, failed, otherEntries, sessionEvents, commitEvents, rewriteEvents, pushEvents, triedAgain, waitingForStateFile, waitingForTranscript, lowerBounds}`: the events in the queue, those set aside, entries of the queue that are no events, the events by kind, those whose handling failed once or twice, those waiting for a state file, and the commits that wait for a transcript (ARCHITECTURE §5.2, decided again; only the `commit` events that `decided` names or that wait undecided are counted, not the rewrites it names). `pushEvents` counts each waiting push file, even several for one remote. The count can be a lower bound. `waitingForStateFile` counts events whose session state could not be written. A `drain-write state ... session=<id>` log entry must be at least as recent as the event, and the state file must lack what the session event says or be absent for a commit whose marker names that session. `lowerBounds` may name this count. `drain` is `{runningSeconds}` when a drain that announced itself seems to run still (only where the file system has no locks, DECISIONS D41; elsewhere the lock says whether one runs, and `status` neither waits for it nor takes the lock), else `null`. `lastFailure` is `{time, operation, kind}` or `null`. `disk` is `{bytes, lowerBounds}`. `remotes` is an array in the order of the names, with one element for each remote that has `register.<remote>.share` or `register.<remote>.fetch` set or a directory under `state/remotes/`: `{remote, level, consent, changed?, fetchedAt?, notThere, hasPushWaiting, error?, purging}`. `consent` is `none`, `stands` or `share again` (with `changed` as for `sync`); `fetchedAt` is the time of `trusted`; `notThere` is the number of records of the local ledger that the store's copy of the remote's ledger lacks, as of the last sync and whatever may be sent (`status` uses no network and reads no commit of the code repository); `hasPushWaiting` says that the remote has a `pushed` marker: a push to the remote whose commits it follows that no finished sync has cleared (an automatic sync that did not reach the remote leaves it true, and `lastFailure` is its line); `error` is `{kind, at}` of the remembered `remote-error`; `purging` is the number of deletions that are not finished there. Every `lowerBounds` lists the keys beside it whose number is a lower bound, because a limit was met while counting (at most 10,000 events are opened).

**`scan`**: `{since, isDryRun, files, sessions, commits, links, captured}`. `since` is the bound as a time, or `null` for `all`. `files` is `{opened, notOpened, refused}`, with `refused` an object of numbers by reason: `tooLarge`, `excluded`, `compressed`, `unreadable`, `newer`. `sessions` is `{captured, grown, unchanged, elsewhere, before, purged, isPaused}`: sessions captured for the first time, captured again because their transcript grew, found as they are in the store, found to have worked only elsewhere, found here but unrecorded and started before the bound (`before`), and skipped because of a purge tombstone. `commits` is `{looked, unreachable, rewritten}`: reflog entries decided, entries whose commit no ref reaches any more, and amend pairs handled. `links` is the number of link records added (with `--dry-run`: that would be added). `captured` lists the sessions of `captured` and `grown` as the elements of `sessions` (above), with `started` when known, newest first.

**`transcript`**: the AgentSession view of §5.2. `access.redacted` has `"links"` whenever the list in `links` is not known to be whole: when the links could not be read (the ledger is over its limits; `links` is then empty), and when a link or a withdrawal of the session's commits is of a newer format (`links` then has those that could be read). The text form says which of the two it is. When there is no transcript to print: `{session: {key, id}, transcript: {state, removedAt?}, error}` and status 2; a session tree over its limits is `damaged` here like any other tree that cannot be read. The refusal words for `--fetch` are `newer format`, `over a limit`, `not a session`, `wrong manifest`, `wrong transcript`, `not in the ledger` and `scrubbed`.

**`share`**: `{remote, level, commits?, urls, result}`. `level` is what holds after the command: `none`, `ledger` or `all`. `urls` is `{fetch, push}`, two arrays of URLs, each without the part before `@`, without a query and without a fragment. `result` is one of `shared`, `unchanged`, `stopped`, `not shared` (no level was given and none is configured: nothing was written).

**`fetch`**: `{remotes}`, one for each remote in the order of their names: `{remote, fetched, ledger?, arrived?, error?}`. `fetched` is one of `merged`, `unchanged`, `no ledger` (the remote has none yet), `replaced`, `missing`, `invalid`, `incomplete`, `unreachable`, `unfit` (a setting of ARCHITECTURE §5.5 makes the fetch unsafe or impossible), `busy` (the store's lock). `ledger` is the remote's ledger commit. `arrived` is `{links, sessions, voids, tombstones, newerFormat, removedHere, keptOlder}`: the records that the local ledger did not have, by kind, the local snapshots that a tombstone among them removed, and the local snapshots that an entry among them replaced and whose content is kept (ARCHITECTURE §5.5, step 4). A fault of this clone's own store or ledger is no error of a remote: the command ends with status 2 and the sentence of that fault, and no `error` file of a remote is written. `error` is a sentence for every value after `no ledger`.

**`sync`**: `{isDryRun, remotes}`. Each remote has the keys of `fetch` and `{level, urls, published, changed?, tries, headsNotHere, isShallow, records, transcripts, refs, held}`. `level` and `urls` as for `share` (the level that holds now: the lower of the configuration's and the consent's). `published` is one of `done` (also when all that was sent is a deletion that waited: a tombstone, a ref that was deleted), `nothing to send`, `not sent` (a dry run with something to send; one with nothing says `nothing to send`), `not shared`, `share again` (`changed` is an array of what is not as agreed: of `urls`, `level` and `commits`, in this order), `not tried` (the run stopped before the push: the fetch did not finish, for whatever reason, and `fetched` says which; or this clone cannot be asked what is published, an old Git in a partial clone, where `fetched` can be `merged`; or this clone could not finish the ledger commit: another command kept its lock, or the directory for the signature or the tree in the store was gone at each of the tries), `not signed` (signing is required and failed, or it cannot be told whether it is required), `refused`, `kept moving` (the remote moved at each of the tries), `unreachable` (the push did not reach the remote, or Git gave up before it asked; nothing is remembered and Git's words are shown), `unfit` (a setting refuses the push; it comes before `share again`), `left to another` (an automatic sync only, so only in `log`: another run waits for the key of this remote and follows the push). With `isDryRun`, `fetched` and `arrived` say what a run would say, and nothing is merged. `tries` is how often steps 1 to 6 ran. `headsNotHere` is the number of branch and tag heads of the `commits` remote that the code repository does not have, and `isShallow` says that the clone is shallow (ARCHITECTURE §5.5, "Published commits"). `records` is `{links, sessions, voids, tombstones, newerFormat, paths}`: what was sent, or with `isDryRun` what would be, with the path of each record in the ledger (IDs and fixed words only). After a push that the remote did not take, nothing was sent: the numbers are 0 and `paths` is empty. The ledger and the transcripts are separate pushes: when the ledger was taken and a transcript was refused, `records` has the numbers of the ledger and `transcripts` lists only what the remote took. `transcripts` is an array of `{session: {key, id}, snapshot, bytes, redactions}`. `refs` is an array of `{session: {key, id}, action}` for each session ref of the remote that is rewritten or deleted without anything new (`action` is `rewritten` or `deleted`). `held` is an array of `{what, why, record?, session?, snapshot?, count?, branch?}`: `what` is `record`, `session`, `snapshot` or `ref`; `why` is one of `private`, `mixed scope`, `unpublished`, `pending work`, `purged`, `newer format`, `conflict`, `over limit`, `not here`, `newer tree`, `invalid tree`, `no shared link`; `count` is the number of commits for `unpublished` and `pending work`; `branch` is there for `pending work` that only a remote-tracking branch of another remote holds, and names that branch (the first by name when there are several). Each thing that is held back has one item and one reason. A `record` (a link, a void or a record of a newer format) has `record`, its path; a `session` stands for its entries, its tombstones and its content together and has `session` as `{key, id}`; a `snapshot` has `session` and `snapshot`; a `ref` (what should leave the remote's ref of a session and stays) has `session`. Where several reasons apply, `core` gives one, the same in every run, and the reasons of privacy come first (`private`, `purged`, `mixed scope`). The link of a commit that is not published has `count` 1; a session none of whose links is on a published commit is `unpublished` with the number of those commits, and one that has no link that counts at all is `no shared link`. The text form prints the same: for each remote its URLs, what arrived, the numbers of what was sent, and what is held back by reason; with `--dry-run` each record, each session and each thing held back has a line of its own (REQ-SYNC-003). `isRestoredUnsigned` (optional, only ever `true`): `--restore` put back, or would put back, a ledger commit without a signature although commits are to be signed; so too when the commit below a join that was accepted last has none.

**`purge`**: `{session: {key, id}, isDryRun, wasKnown, here, remotes, sourceFile?}`. `wasKnown` is false for a key that the register had no record of. `here` is `{snapshots, bytes, isRemoved?}` (`isRemoved` is absent for a dry run and otherwise says whether local removal finished): what was removed from this clone (with `isDryRun`: what would be); `bytes` counts the transcripts, not the manifests. `remotes` is an array of `{remote, urls, result?, error?}` with `urls` as for `share` and `result` one of `done`, `nothing there`, `refused`, `unreachable`, `kept moving`, `not signed`, `unfit`, `given up` (absent with `isDryRun`). `here` has `isRemoved`, false when the store still has an object of the session after the removal (the status is then 2, and the text says that the content is still in this clone, never that it was removed). `sourceFile` is the path of the agent's own file when it is known and exists.

A `sync` that could not finish a deletion of `purging/` at a remote ends with status 2 and gives that remote an `error`. A `sync` or `fetch` after which the store still has content of a purged session (its own deletion or one that a tombstone brought) ends with status 2 and says so in one sentence on standard error that names the session and `gitregister purge <session>`; its document has `purgingHere` as `status` does.

**`scrub`**: `{session: {key, id}, isDryRun, snapshots, remotes, sourceFile?}`. `snapshots` is an array of `{snapshot, result, replacedBy?, redactions?, from?}`: `result` is `changed`, `unchanged`, `removed` (its content could not be obtained) or, with `isDryRun` only, `not here`; `replacedBy` is the new snapshot, `redactions` its count, and `from` says what was redacted again: `source file` or `stored transcript`. `remotes` as for `purge`, each with `sent` (true when the new snapshots went there too).

**Any command that could not do what was asked** (status 2): a document with `error`, a sentence that says what could not be done and what to do next.

## 9. Agent Trace export

`export --format agent-trace` (ARCHITECTURE §5.7, DECISIONS D53) writes records of the Agent Trace specification, version 0.1.0 (agent-trace.dev, read on 2026-12-24), one a line. Keys are written in the order of this table; a key marked optional is left out when there is nothing to say. A session that this clone marked `private` (`state/sharing/<session id>` says `never`), and each session that it started, is left out as if the clone did not have it: its links do not count, a commit with no other link that counts gets no record, its lines are `unknown`, and neither its key nor its ID is anywhere in the output (DECISIONS D97).

| Key | Value |
|---|---|
| `version` | `"0.1.0"`, as the specification's own examples have it (its schema's pattern asks for two numbers; the examples are what readers were written against) |
| `id` | A UUID that is the same at every export of the same commit from the same links: the first 16 bytes of the SHA-256 of `gitregister agent-trace 1`, a NUL, and the commit ID in hex, with the version bits set to 8 and the variant bits to RFC 9562's |
| `timestamp` | The earliest `at` of the commit's links that count |
| `vcs` | `{"type":"git","revision":<the full commit ID>}`: 64 digits in a SHA-256 repository, although the specification's text speaks of 40 |
| `tool` (optional) | `{"name","version"}` from the provider of the linked sessions (`agent`, else `kind`; `version`), only when they all agree (sessions of which one has a version and another has none do not agree, and `tool` is left out); `version` is left out when no entry of these sessions has one |
| `files` | One `{"path","conversations"}` for each file to which the commit adds lines, compared with its first parent (a root commit: with nothing), in the order of Git's diff. A file that is binary, deleted or only renamed is left out. Binary is what Git decides from the content of the two sides alone (a NUL byte in the first 8,000 bytes): an attribute (`-diff`, `binary`, a driver that says so), wherever it is set, and no setting of the user's takes a file out of a record (DECISIONS D97). A commit that adds no line gets a record with `files` empty |
| `conversations` | For each session with ranges in that file, in the order of the sessions' IDs (a linked session, or one that a linked session started, by the rules of `why`: ARCHITECTURE §5.7, the same depth, and a withdrawn pair stands): `{"url","contributor","ranges"}` with `url` = `urn:gitregister:session:<session ID>` and `contributor` = `{"type":"ai","model_id"}`. `model_id` is `<vendor>/<model>` when the provider kind is one of the built-in list (`claude-code`: `anthropic`; `codex`: `openai`) and the entry has a model, else it is left out. Then, when added lines are left, one conversation without `url`, with `contributor` = `{"type":"unknown"}` and those lines as ranges |
| `ranges` | `{"start_line","end_line","content_hash"}`: a run of added lines, numbered from 1 in the file at this commit, both ends included. A run is a session's when a writing call of that session (ARCHITECTURE §5.7, `why`, without the rule for short lines, which is for a single line) holds all of its lines in a row; a run of fewer than 12 bytes that are not blanks is never a session's. When calls of several sessions hold a run, it is the session's that began last, as in `why`. The path of a call is compared with the files of the commit and of the first commit that the range gives (the newest: the order of `git rev-list`), as `why` compares it with the blamed commit and the one that the blame started from. So a file that was renamed since can make the same commit, with the same `id`, name a session in one range and say `unknown` in another. A run that two calls wrote together, or in which a person changed a line, is nobody's: the run is the unit. `content_hash` is `sha256:` and the hex of the SHA-256 of the run's bytes with their line ends |
| `metadata` | `{"gitregister":{"version":<the program's version>,"links":[…]}}`, with one `{"session":{"key","id"},"kind","evidence","origin"?}` for each logical link of the commit. After `links`, each optional: `startedSessions`, one `{"session":{"key","id"},"of":<the ID of the session that started it>}` in the order of the IDs for each session of a conversation that has no link of its own to the commit (`of` can name a session that is nowhere else in the record, when the one that started it wrote none of the lines); `patchNotRead`, `true` only when the added lines of the commit could not be read here (over a limit; Git could not make the patch; the commit is one where a shallow clone's history ends, by the clone's own list of such commits, never a true root; or Git was not asked any more after 200 failures in a row: `files` is then empty, and the command says on standard error how many commits Git could not give and how many it was not asked for); `pathNotUtf8`, `true` only when a path in `files` is no UTF-8 and is written with U+FFFD in place of what is none. The last two never stand together |

