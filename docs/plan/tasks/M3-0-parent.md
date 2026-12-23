# M3-0-parent: a session can name the session that started it

Milestone: M3    Agent: implementer    Depends on: M1, M2-4-adapter-generic, M2-4-import. Runs in a copy of its own, beside the M2 packets.

## Goal

The optional key `parent` in a manifest and its SessionEntry, from the transcript's header through capture into the record, and the root of a session as a function of a ledger. Nothing reads sub-agent files yet (the Claude Code and Codex readers and the drain do, later); after this packet the data model can say "this session was started by that one", and every reader finds the same root.

## Requirements

- REQ-CAPTURE-010 (the part that is the format's): DECISIONS D32; FORMATS §3.3 (the key `parent`, the paragraph "Sub-sessions"), §4 (a manifest has the keys of the entry), §5.1 (the header's optional `parent`).

## What is already in your copy

The architect changed the vector generator and ran it: `docs/spec/vectors/records.json` has a valid entry and a manifest with `parent`, six refused entries and one refused manifest; `ids.json` and `ids.txt` have the key of a sub-session; `docs/spec/vectors/families.json` is new and states roots. These files are inputs. The tests that read `records.json` fail in your copy until the record code knows the key: that is the first thing to make green. Do not edit a vector or the generator; a vector you think is wrong is a finding.

## Work

1. **Records** (`crates/core/src/record/`). `parent`: optional, a native session ID (the grammar of FORMATS §2, the existing type), different from the native ID of the record's own session. In the manifest and in the entry; the entry stays the projection of the manifest, byte for byte, so `parent` is in both or in neither. Canonical order follows from the key name. Every constructor and reader of the two types states it; no default that hides a forgotten call site (a compile error at each is what I want, so say in the report which call sites you touched).
2. **Roots** (`crates/core/src/ledger/`). A function of a ledger value and a session key that returns the root's key, by the rule of FORMATS §3.3: the parent of a session is what its entries state, current or not, and the entry with the smallest snapshot ID settles a disagreement; a session with no entry has no parent; the walk ends at a session without a parent or whose parent has no entry; more than 16 steps or a cycle makes the session its own root. And the reverse, for outputs that group: the sessions of a ledger whose root is a given session, in key order. Both without recursion and with work bounded by the sessions looked at. Tested against every case of `families.json` (build the ledger from the case: one entry per listed session) and by properties: the root of a root is itself; a session and its root have the same provider; adding a session that nobody names as parent changes no other root; a purge of the parent (a tombstone for the whole session) changes no root; two entries of one session that state different parents, and one that states none, are settled by the smallest snapshot ID in every order of insertion.
3. **Generic format** (`crates/adapters/`). The header's optional `parent`: read, validated as a native session ID, refused with the existing header error when it is not one or equals `session`; carried in `Header` and in the facts. The AgentSession view does not change (say so in the report if you find a field of FORMATS §5.2 where it belongs).
4. **Capture** (`crates/core/src/capture/`). The parent of the facts goes into the manifest. Two captures of one file state the same parent, so the snapshot ID of an unchanged file does not change for files without `parent` (a test pins one existing snapshot ID from the current tests to show it).
5. **`import`**: no new option. A file with `parent` in its header is stored with it; one test through the CLI that reads the stored entry back.

## Files

May change: `crates/core/src/record/**`, `crates/core/src/ledger/**`, `crates/core/src/capture/**`, `crates/adapters/src/**`, the tests of those crates, and call sites elsewhere that no longer compile (`crates/cli/src/import/**`, `crates/render/**`, `crates/host/**` tests): there, the smallest change that states the new field. One new test in `crates/cli/tests/cli/import.rs`.
Must not change: `docs/**`, `scripts/**`, `verification/**`.

## Acceptance

1. Every vector of `records.json`, `ids.json` and `families.json` is read by a test and holds.
2. `scripts/gate fast` prints `RESULT: PASS` in your copy. Mutation testing of the root function and of the `parent` validation leaves nothing, or each survivor is listed with its reason.
3. The report lists every call site that now states a parent, and what `None` means at each.

## Out of scope

Reading Claude Code or Codex files, finding sub-agent files on disk, showing families in `show`, `sessions` or the pages, sharing rules (ARCHITECTURE §5.5), the link decision (M3-1).
