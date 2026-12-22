# gitregister: architecture

Status: baseline. Only the architect edits this file. Sections marked

## 1. Principles

1. **Git is the database.** Everything shared is a Git object under `refs/register/`. Transport is `git push` and `git fetch`.
2. **Functional core, thin shell.** All logic is pure code over bytes and values: it parses, decides and returns a plan. A small shell runs `git`, reads files and prints. The core never starts a process or opens a socket.
3. **Verification is a separate layer.** The product is ordinary Rust. Proof harnesses live in their own crate and check the product's code without changing it (§8, DECISIONS D8).
4. **No dependencies.** Rust `std` only. The supply chain stays empty, and everything the model checker has to reason about is our own small code.
5. **Grow-only shared state.** Shared records are immutable and content-addressed, so merging is set union and can never conflict.
6. **Fail open in hooks, fail closed in checks.** A hook must never break a commit or a push. `verify` and `check` must never pass when something is wrong.
7. **Redact before store.** The only function that produces bytes for a Git object takes a redacted value as input (enforced by types, §6).

## 2. Workspace layout

```
Cargo.toml     workspace
flake.nix      every tool, pinned; `nix build`, `nix flake check`
crates/
  kernel/      pure   primitives with model-checked properties: hex, canonical codec, SHA-256, ledger map, redaction walk, ref names, limits
  core/        pure   model, JSON reader, ledger tree, linking rules, lineage, policies, planning
  adapters/    pure   transcript readers: claude-code, codex, (gemini, opencode, cursor), AgentSession v1 writer
  render/      pure   text, Markdown, HTML and JSON output; Agent Trace export
  host/        shell  process, filesystem, environment, clock; `git` plumbing; forge helpers
  cli/         shell  argument parsing, command dispatch, the `gitregister` / `git-register` binary
  serve/       shell  HTTP/1.1 server over std::net, viewer assets (parsing and routing live in core/render)
tests/         end-to-end scenarios that drive the built binary against real `git`
verification/  perimeter.toml, the `proofs` crate (Kani harnesses), the accepted-mutants list
```

`pure` and `shell` are the levels of §8. Dependencies point only
downwards in this list: `cli → host, serve, render, adapters, core, kernel`;
`core → kernel`; nothing in `kernel`, `core`, `adapters` or `render` depends on
`host`, `cli` or `serve`.

## 3. Identifiers

| Name | Form | Notes |
|---|---|---|
| Commit ID | 40 or 64 lowercase hex | As Git prints it. Abbreviations are resolved by the shell before the core sees them. |
| Session key | `<provider>:<native id>` | provider: `[a-z0-9-]{1,32}`; native id: `[A-Za-z0-9._-]{1,128}`. Same shape as GitRegister's `client_ref`. |
| Session ID | 64 hex = SHA-256 of the session key bytes | Used in ref names and paths: fixed length, safe characters, uniform sharding. |
| Record ID | 64 hex = SHA-256 of a record's identity or content (§4.3) | The last path component of a ledger record. |

SHA-256 is used for all our own identifiers whatever object format the repository uses.

## 4. Formats

### 4.1 Canonical encoding

Ledger records are JSON objects in a canonical form, so that a value has exactly one byte representation:

- UTF-8, no byte order mark, no whitespace outside strings, no trailing newline.
- Object keys are unique and sorted by their UTF-8 bytes.
- Values are objects, arrays, strings, `true`, `false`, and unsigned integers from 0 to 2^53 - 1 written without sign, leading zeros, fraction or exponent. No `null` (absent keys are omitted), no floats.
- Strings escape only `"` as `\"`, `\` as `\\`, and bytes below 0x20 as `\u00XX` with lowercase hex. Everything else is literal. Strings must be valid UTF-8 and may not contain U+0000.

The canonical decoder is strict: it rejects any input that the encoder could not have produced. Therefore `decode(encode(v)) = v` and, when `decode(b) = v`, `encode(v) = b` (kernel contract K2).

Transcripts from agents are arbitrary JSON or JSON Lines. They are read by a separate tolerant JSON reader in `core` and are stored as the agent wrote them, after redaction.

### 4.2 Refs

```
refs/register/ledger                               commit chain; tree in §4.3
refs/register/sessions/<ss>/<session id>           commit chain; tree in §4.4   (<ss> = first two hex of the session ID)
```

Local-only state lives in `<git common dir>/register/` and is never pushed (§4.6).

### 4.3 Ledger tree

```
format                                   "gitregister-ledger 1\n"
links/<cc>/<commit id>/<record id>       Link
sessions/<ss>/<session id>/<record id>   SessionEntry
tombstones/<ss>/<session id>             Tombstone
```

**Link** (record ID = SHA-256 of the canonical encoding of its identity `{commit, kind, origin, session}`):

```json
{"at":1766430000,"author":"Ada <ada@example.org>","commit":"<commit id>","evidence":["env:claude-code","files:3","trailer"],
 "kind":"agent","origin":"<commit id, only for rewritten/derived>","session":"claude-code:5f0c…","v":1}
```

`kind`: `agent` (the agent's process made the commit), `assisted` (a session was active and edited files in the commit), `rewritten` (copied from `origin` by a rewrite), `derived` (copied from `origin` by forge lookup or `resolve --write`), `manual` (`git register link`).

**SessionEntry** (record ID = SHA-256 of its whole canonical encoding; a session that grows has several entries and the current one is the greatest by `(ended, at, record id)`):

```json
{"at":1766430100,"ended":1766430050,"provider":{"agent":"Claude Code","client":"cli","kind":"claude-code","model":"…","version":"…"},
 "session":"claude-code:5f0c…","started":1766429000,"stats":{"prompts":4,"redactions":1,"responses":9,"tokens":37043,"tools":21},
 "title":"…","transcript":{"bytes":48211,"format":"claude-code-jsonl","sha256":"…"},"v":1}
```

A link-only session has no SessionEntry. `transcript` is absent when the transcript is kept local only.

**Tombstone**: `{"at":…,"by":"Name <email>","reason":"…","session":"…","v":1}`.

**Merge rule.** A ledger tree is a map from path to blob. The merge of two trees is the union of their paths; when both have the same path with different blobs (possible only for Link, whose ID covers identity and not `at`/`author`/`evidence`), the blob whose bytes are smaller in lexicographic order wins. This is a join on a semilattice, which is why REQ-LEDGER-002 holds (kernel contract K3). A merged ledger commit has both heads as parents.

**Append-only rule.** For every ledger commit `C` and every parent `P`: each path of `P` is a path of `C`, with the same blob or (for links) the lexicographically smaller of the two. `verify` checks this for the whole history.

### 4.4 Session tree

```
meta          canonical: {"format":"claude-code-jsonl","session":"…","v":1}
transcript    the agent's transcript, redacted, otherwise byte-for-byte
session.json  normalized record: AgentSession contract v1 (docs/research/gitlab-gitregister.md), redacted
```

Each capture that changes the transcript adds a commit whose parent is the previous one. If the remote ref is not an ancestor (two machines captured the same session), the version with the later `ended`, then the greater commit ID, becomes the tip of a merge commit.

### 4.5 Configuration

Git configuration, section `register`:

| Key | Default | Meaning |
|---|---|---|
| `register.remote` | the current branch's push remote, else `origin` | Where the ledger goes |
| `register.transcriptRemote` | same as `register.remote` | Where transcripts go; `none` keeps them local |
| `register.autoPush`, `register.autoFetch` | `true` | REQ-SYNC-001 |
| `register.trailer` | `true` | REQ-LINK-005 |
| `register.maxBlobBytes` | `33554432` | REQ-STORE-005 |
| `register.redact.literal`, `register.redact.env` | none (multi-valued) | REQ-REDACT-003 |
| `register.exclude` | none (multi-valued pathspecs) | REQ-PRIV-004 |
| `register.sign` | follows `commit.gpgsign` | REQ-LEDGER-004 |
| `register.strict` | `false` | REQ-CAPTURE-008 |
| `register.forge` | detected | `github`, `gitlab`, `none` |

### 4.6 Local state

`<git common dir>/register/`:

```
active/<session id>     canonical: session key, provider, transcript path, cwd, started, head at start, pid marker
captured/<session id>   canonical: transcript size and SHA-256 at last capture (makes capture incremental)
cache/patch-ids         patch ID → commit, for linked commits (rebuildable)
paused                  present while capture is paused
log                     one line per hook run that failed (no transcript content, REQ-NFR-006)
```

## 5. Flows

**Session start** (agent hook): write `active/<session id>`.

**Commit** (`prepare-commit-msg`, then `post-commit`): read `active/*`; for each live session decide the link kind (§5.1); add the trailer in `prepare-commit-msg`; in `post-commit` write the links to the ledger. No network.

**Rewrite** (`post-rewrite`): Git passes old and new commit IDs on stdin; copy each link of `old` to `new` as `rewritten` with `origin = old`.

**Session end / stop** (agent hook): read the transcript, redact, normalize, write the session ref and a SessionEntry; link commits made during the session that have no link yet.

**Push** (`pre-push`): `sync` scan for missed sessions (bounded time), then push the ledger and the session refs that the pushed commits link to. A rejected ledger push is fetched, merged and retried.

**Query**: read the ledger tree; for a commit with no direct link, apply the lineage fallbacks of REQ-LINEAGE-002/003; fetch a transcript only when the command needs its content.

### 5.1 Link decision

Input: the commit's changed paths, the active sessions with the paths each one has edited so far (from its transcript's edit tool calls), and the environment of the committing process.

| Condition | Result |
|---|---|
| The committing process carries the agent's marker (for example `CLAUDECODE=1`, or the Codex equivalent) and that session is active | `agent`, evidence `env:<provider>` and `files:<n>` |
| No marker, a session is active, and it edited at least one changed path | `assisted`, evidence `files:<n>` |
| No marker and no overlap | no link (REQ-LINK-007) |

This is a pure function in `core` with a table-driven test per row.

## 6. The redaction type barrier

```rust
pub struct Redacted { bytes: Vec<u8>, count: u32 }   // fields private to kernel::redact
pub fn redact(input: &[u8], rules: &Rules) -> Redacted;
```

`Redacted` can only be built by `redact`. The functions that produce blob contents for transcripts and session records take `&Redacted`. There is no constructor, `From` impl or `pub` field that bypasses it, and a QA check greps for attempts.

A detector is a hand-written scanner (no regular expression engine): given the input and a position it returns the length and kind of a secret that starts there, or nothing. `redact` walks the input once, tries the detectors at each position, copies bytes that are not in a match, and writes the marker for those that are. Markers contain no byte that any detector accepts as the start or continuation of a secret, which gives idempotence (kernel contract K4).

## 7. The shell

`host` exposes a small trait so that everything above it is testable with a fake:

```rust
pub trait Host {
    fn git(&mut self, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;
    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;  // gh, glab, curl
    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError>;
    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    fn list_dir(&mut self, path: &str) -> Result<Vec<DirEntry>, HostError>;
    fn env(&self, name: &str) -> Option<String>;
    fn now(&self) -> u64;
}
```

Git plumbing only, never porcelain output parsing: `rev-parse`, `cat-file --batch`, `hash-object -w`, `mktree`, `commit-tree`, `update-ref` (with the expected old value, so concurrent writers cannot lose each other's work), `ls-tree -z`, `for-each-ref`, `rev-list`, `diff-tree -z --name-only`, `patch-id --stable`, `config`, `fetch`, `push`. Arguments are passed as an argument vector, never through a shell. Values from records are never used as options: they are validated by the kernel (K6) and placed after `--` where the command allows it.

Core functions return plans (values that describe the Git objects to write and refs to move); the shell executes them. The same plan types are what tests assert on.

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

Kani compiles the same MIR rustc does and checks every input within the bound: the assertions, and also that no panic, overflow or out-of-bounds access is reachable in the code under test. Each harness documents its bound and why it is enough (for example, the codec's behaviour per field does not depend on the number of fields beyond two). Under plain cargo the crate compiles to nothing, so the product never needs Kani.

Because the harnesses see only public API, the kernel keeps its checked functions small and free of hidden state, and takes sizes as parameters so that a harness can use small ones.

Mutation testing (`cargo-mutants`) runs over `kernel` and `core`: every mutant must be killed by a test or a harness, or be listed with a reason in `verification/mutants-accepted.txt` (REQ-VER-004).

Kani is not in nixpkgs. The first verification packet packages a pinned Kani release for the dev shell; until it lands, the gate's verification step reports SKIP.

### 8.3 Kernel properties

| ID | Function group | Checked property |
|---|---|---|
| K1 | hex encode/decode | never panics; `decode(encode(b)) = b`; decode accepts exactly lowercase hex of even length |
| K2 | canonical encode/decode (§4.1) | never panics on any byte input; round-trip in both directions; the decoder accepts only canonical input |
| K3 | ledger map merge (§4.3) | never panics; commutative, associative, idempotent; every input path is in the output; lookups in the output are the join of lookups in the inputs |
| K4 | redaction walk (§6) | never panics; terminates within a linear number of steps; idempotent; bytes outside matches are preserved in order; no detector matches in the output |
| K5 | SHA-256 | never panics; agreement with FIPS 180-4 test vectors by test; padding and length arithmetic checked for all lengths up to two blocks |
| K6 | ref and path builders | never panics; the result contains only `[0-9a-f/]` after the fixed prefix, has no `..`, no empty component and no leading `-` |
| K7 | limits | size and count checks cannot overflow; an accepted length is at most the limit |

Every property is also a property test under cargo, so it is exercised on each `cargo test` with larger random inputs than the model checker's bound.

### 8.4 What the verification does not cover

Stated in the README and in `git register --version --verbose`: model checking is bounded, with the bounds listed in `verification/proofs`; the shell (`host`, `cli`, `serve`) is ordinary tested Rust; Kani, CBMC, rustc and `git` are trusted.

## 9. Testing strategy

| Layer | What | Where |
|---|---|---|
| Unit | Each pure function, table-driven | next to the code, `#[cfg(test)]` |
| Property | Round-trips, merge laws, redaction idempotence, with a small hand-written generator and shrinking by halving | `crates/*/tests/prop_*.rs` |
| Golden | Transcript fixtures per agent and version → expected normalized record and rendered output | `crates/adapters/tests/fixtures/` |
| End-to-end | Scripted scenarios with real `git`: two clones and a bare remote, concurrent pushes, rebase, squash, worktrees, SHA-256 repositories, hook chaining | `tests/e2e/` |
| Forge | A fake `gh`/`glab` on `PATH` that replays recorded responses; live tests only when a token is set | `tests/forge/` |
| Model checking | Kani harnesses for K1 to K7, bounded, all inputs within the bound | `verification/proofs/` |
| Mutation | `cargo-mutants` on `kernel` and `core`; survivors fail the milestone gate | `verification/mutants-accepted.txt` |
| Fuzz-style | Decoders and detectors on random and mutated inputs for a fixed time budget; must not panic | `crates/*/tests/fuzz_*.rs` |
| Performance | The budgets of REQ-NFR-004/005, measured by a script, reported not asserted on shared machines | `tests/perf/` |

Every test names the requirement it covers. A requirement with no test is reported by `scripts/qa/req-trace.sh`, and a milestone cannot close while one of its MUST requirements is uncovered.
