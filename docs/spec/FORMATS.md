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

The tree of a ledger commit (`<cc>` is the first two characters of the commit ID):

```
format                                         the bytes "gitregister-ledger 1\n"
links/<cc>/<commit id>/<record id>             Link
voids/<cc>/<commit id>/<record id>             Void
sessions/<ss>/<session id>/<record id>         SessionEntry
tombstones/<ss>/<session id>/<record id>       Tombstone
```

Every entry is a regular file (mode 100644) or a directory. Nothing else is allowed in the tree. A record's path is derived from its fields and its hash; a record at any other path is invalid.

Every record is a canonical object with a type `t` and a version `v` (1 here). A record of a known type with unknown keys, or with a missing required key, is invalid. A record whose `v` is greater than the reader knows is kept and reported as a newer format: it is never dropped, rewritten or interpreted (REQ-NFR-007). Records hold no free text (REQ-PRIV-005).

### 3.1 Link

One observation that a session produced or contributed to a commit.

| Key | Value | Required |
|---|---|---|
| `t` | `"link"` | yes |
| `v` | `1` | yes |
| `commit` | commit ID | yes |
| `session` | session key | yes |
| `kind` | `agent`, `assisted`, `rewritten`, `derived` or `manual` | yes |
| `evidence` | array of evidence tags, sorted by bytes, no repeats, at most 8 | yes |
| `origin` | commit ID, different from `commit` | see below |
| `at` | time of the observation | yes |

Evidence tags:

| Tag | Meaning |
|---|---|
| `env:<provider>` | The committing process carried that provider's marker. The provider equals the session key's provider |
| `tool-commit` | The commit was made while a shell tool call of the session was running in the worktree |
| `files:<n>` | `n` committed paths were edited by the session; `n` from 1 to 99999, no leading zero |
| `scan` | Found by `scan` after the fact, not by a hook |
| `trailer` | The commit message has an `Agent-Session` trailer naming this session |
| `rewrite:amend`, `rewrite:rebase` | Copied from `origin` by the `post-rewrite` hook |
| `forge:github:<n>`, `forge:gitlab:<n>` | Copied from `origin` through pull/merge request `n` (1 to 2^53 − 1) |
| `patch-id` | Copied from `origin` by `resolve`, by patch equivalence |
| `range` | Copied from `origin` by `resolve --from` |

Rules per kind:

| Kind | Evidence | `origin` |
|---|---|---|
| `agent` | has `env:<provider>` or `tool-commit`; may have `files:<n>`, `scan` | absent |
| `assisted` | has `files:<n>`; may have `scan`; has neither `env:` nor `tool-commit` | absent |
| `rewritten` | exactly one `rewrite:` tag | required |
| `derived` | at least one of `forge:…`, `patch-id`, `range`, `trailer` | required, except when the only tag is `trailer` |
| `manual` | empty | absent |

The **logical link** of a record is `(commit, session, kind, origin)`. Records with the same logical link are observations of it; a reader shows one link with the union of their evidence and the earliest `at`.

Example, at `links/3f/3f786850e387550fdab836ed7e6dc881de23001b/8e8adbe57ca2d82cecfa88518678045e9c0a81a5244dda1cab3c1e494313d8e2`:

```json
{"at":1766430000,"commit":"3f786850e387550fdab836ed7e6dc881de23001b","evidence":["env:claude-code","files:3","tool-commit"],"kind":"agent","session":"claude-code:5f0c2a9e-7b1d-4c3a-9e2f-0a1b2c3d4e5f","t":"link","v":1}
```

### 3.2 Void

Withdraws every link between a commit and a session, whenever recorded. Keys: `t` = `"void"`, `v`, `commit`, `session`, `at`; all required. A void cannot be undone; link another session or accept the link.

### 3.3 SessionEntry

Describes one snapshot of a session. It is the snapshot's manifest (§4) without `title`, with `t` = `"session"` and with the added key `snapshot`. It is therefore the same record on every machine.

| Key | Value | Required |
|---|---|---|
| `t` | `"session"` | yes |
| `v` | `1` | yes |
| `session` | session key | yes |
| `snapshot` | snapshot ID | yes |
| `provider` | object: `kind` (the session key's provider, required), and optional `agent`, `client`, `model`, `version`, each `[A-Za-z0-9 ._:/@+()-]{1,64}` | yes |
| `started` | time; not after `ended` | no |
| `ended` | time of the last transcript entry | yes |
| `stats` | object of integers: `prompts`, `responses`, `tools`, `redactions` (required), `tokens` (optional) | yes |
| `transcript` | object: `bytes` (integer), `format` (`[a-z0-9-]{1,32}`), `sha256` (64 hex) of the stored, redacted transcript | yes |
| `replaces` | array of snapshot IDs that this snapshot continues, sorted, no repeats, at most 16, not containing `snapshot` | yes |
| `scope` | `repo` (the session worked only in this repository) or `mixed` | yes |

A session with links and no SessionEntry is link-only: nothing was captured.

A snapshot is **current** when no SessionEntry of the same session lists it in `replaces` and no Tombstone names it or purges the whole session. An entry counts for this even when its own snapshot has a tombstone, so scrubbing the newest snapshot does not bring back the one it replaced. A session normally has one current snapshot. With more than one it has diverged; readers take the one with the most transcript bytes, then the smallest snapshot ID, and say so.

### 3.4 Tombstone

Keys: `t` = `"tombstone"`, `v`, `session`, `at` (required), `snapshot` (optional snapshot ID). Without `snapshot` the whole session is purged. With it, that snapshot was scrubbed.

Vectors for all records, valid and invalid: `records.json`.

## 4. Session tree

The tree of the parentless commit a session ref points to:

```
format                                  the bytes "gitregister-session 1\n"
snapshots/<snapshot id>/manifest        canonical Manifest
snapshots/<snapshot id>/transcript      the redacted transcript
```

**Manifest**: the keys of SessionEntry except `snapshot`, with `t` = `"snapshot"`, plus the optional `title`: at most 200 bytes of text, taken from the redacted transcript, with control characters removed. The snapshot ID is the SHA-256 of the manifest's canonical bytes.

A session tree is valid when each manifest hashes to its directory name, each transcript has the size and SHA-256 its manifest states, and all manifests name the session of the ref.

The commit's author and committer are `gitregister <gitregister@localhost>` at the manifest's `ended` time, with the message `session <session id>`, so that the same snapshots give the same commit on every machine.

## 5. Transcripts

A stored transcript is the agent's own file after redaction (ARCHITECTURE §6), in one of these formats:

| `format` | What it is |
|---|---|
| `claude-code-jsonl` | A Claude Code session file |
| `codex-jsonl` | A Codex CLI rollout file |
| `generic-jsonl` | The format of §5.1 |

Adapters read these with the tolerant JSON reader: any valid JSON per line, with limits (line length 8 MiB, nesting 64, lines 1,000,000). A line that is not valid JSON is kept as text. Unknown fields are ignored, not removed. Each adapter documents the fields it reads and has fixtures per agent version.

### 5.1 Generic transcript format, version 1

JSON Lines. For `git register import` and for agents that have no adapter.

Line 1, the header:

```json
{"gitregister":"transcript","v":1,"provider":"my-agent","session":"run_42","agent":"My Agent","model":"m-1","client":"cli","version":"0.3","cwd":"/work/project"}
```

`gitregister`, `v`, `provider` and `session` are required. Each later line is an entry:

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
| `text` | The prompt or response |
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
| `provider` | `kind`, `agent`, `model`, `client`, `version` from the manifest; `label` = `agent` |
| `actor`, `summary` | `null` |
| `startedAt`, `endedAt` | RFC 3339 from `started`, `ended` |
| `links` | one `{type:"commit", ref:<commit id>, title:null, url:null}` per logical link that is not void |
| `metrics` | `steps` = prompts + responses + tools, `tokens`, `costUsd` = `null`, `activeDurationMs` |
| `transcript[]` | `id` (the entry's own ID, else its line number), `kind`, `at`, `actor` = `null`, `text`, `tool` (`name`, `args`, `summary`, `result`, `status`), `subType` = `null` |
| `access` | `{level:"full", reason:"local", transcriptAvailable:true, redacted:[]}`; with no local transcript: `level:"summary"`, `transcriptAvailable:false`, `redacted:["transcript"]` and an empty `transcript` |
| `origin` | `{adapter:"gitregister", nativeId:<native session id>, url:null}` |

## 6. Local files

Not shared, but versioned the same way (canonical objects with `t` and `v`), so an upgrade can read what an older version queued.

Events, `events/<time>-<pid>-<n>`, where `<time>` is 20 decimal digits of nanoseconds since 1970, `<pid>` the writing process and `<n>` a counter, so that name order is time order:

| `t` | Keys |
|---|---|
| `commit` | `at`, `commit`, `worktree` (absolute path), `markers` (array of providers, sorted) |
| `rewrite` | `at`, `worktree`, `how` (`amend` or `rebase`), `pairs` (array of `[old commit, new commit]`) |
| `session` | `at`, `provider`, `native` (native session ID), `phase` (`start`, `stop`, `end`), `transcript` (absolute path), `cwd` |
| `pushed` | `at`, `remote`, `pid` (the Git process), `updates` (array of `[local commit, remote ref]`) |

Paths in events and state files are strings, so a worktree or transcript whose path is not valid UTF-8 cannot be recorded: the hook logs that once and does nothing. Paths inside commits are compared as bytes and are never stored.

State files are described in ARCHITECTURE §4.5; each packet that introduces one adds its keys here through the architect.

## 7. Commit trailer

`Agent-Session: <session key>`, one trailer per session, added only by `prepare-commit-msg` when `register.trailer` is true (REQ-LINK-005). Readers accept the trailer name in any letter case and ignore values that are not valid session keys.
