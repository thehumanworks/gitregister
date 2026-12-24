# M2-8-prompt-in-manifest: the start of the first prompt is kept in the manifest

Milestone: M2    Agent: implementer    Depends on: M2-5e

## Goal

`show` says how each session began without opening a transcript (DECISIONS D40). A capture writes the start of the first prompt that a person typed, redacted, into the snapshot's manifest; `show` reads it there. After this packet no query but `transcript` reads a transcript blob.

## Requirements

- REQ-QUERY-001: `show` lists the sessions with the title and first prompt when the transcript is present locally.
- REQ-NFR-005: `show` for a commit answers within its bound; it opens no transcript.
- REQ-REDACT-001: nothing is written to the store before redaction. The prompt in the manifest comes from the stored, redacted transcript.
- REQ-SYNC-002: what is shared is chosen per remote: nothing, ledger records, or ledger records and transcripts. The prompt is transcript text, so the SessionEntry of the ledger has neither `title` nor `prompt`.

## Design

Fixed, and already in your working copy as uncommitted changes of the architect (do not edit them; if the code cannot meet them, report):

- `docs/spec/FORMATS.md` section 4, "Prompt" (the derivation, the limits, what makes a manifest valid), section 3.3 (the SessionEntry is the manifest without `title` and `prompt`), section 8 (`firstPrompt` comes from the manifest alone: at most three lines and 240 bytes of `start`, `bytesLeftOut` is `bytes` less the bytes of `text`).
- `docs/spec/vectors/records.json`: two more `snapshots` (one with a prompt of several lines, one with a cut start), the list `prompts` (19 texts and what each gives, among them the cuts inside a character and behind whitespace), 16 more `invalid_snapshots`, and `invalid` "session: prompt in a ledger record". The tests that read the vectors read these too.

In the code:

- `core::record`: a `Prompt` that can only be valid, `derive_prompt(redacted_text) -> Option<Prompt>` beside `derive_title`, with the two character classes shared with the title (one list each, not two copies). The manifest reads and writes the optional key; the entry made from a manifest has neither `title` nor `prompt`; a ledger record with `prompt` is refused.
- The capture (`core::capture::prepare`) takes the text from the same read of the stored transcript that gives the title. The adapters hand over the first prompt that a person typed, also where the title is a name (`customTitle`, `aiTitle`, the Codex thread name): today they keep only the derived title in that case.
- `show` takes `firstPrompt` from the manifest; `cli/src/content.rs::first_prompts` and what only it needs go. The title is still left out of the text form when it is what `derive_title` makes of the prompt's start.
- No migration: nothing has been released. A snapshot without `prompt` is valid and `show` prints no prompt for it.

Yours to choose: the shape of `Prompt` and of what the adapters return.

## Files

May create or change: `crates/core/src/record/**`, `crates/core/src/capture/**`, `crates/adapters/src/**` (what the title code touches), `crates/cli/src/show.rs`, `show/**`, `content.rs`, `crates/render/src/**` only if a type it uses changes, tests of these crates, `crates/cli/tests/json/**` (examples), `verification/proofs/**` only if a harness no longer compiles (say which).
Must not change: `docs/**`, `scripts/**`, the drain (`crates/cli/src/drain/**`: another agent works there), `tests/e2e/tests/queries.rs` (it must pass unchanged; if a test of it cannot, report the test and the sentence of the specification).

## Acceptance

1. Every case of `prompts` in the vectors gives the stated object or none; every new snapshot and invalid snapshot is accepted or refused as stated.
2. Properties over generated text: `derive_prompt` never panics; what it returns is valid by the reader's own check; `bytes` is at least the length of `start`; a `start` that was not cut gives itself back when it is derived again.
3. A capture of a transcript whose first prompt holds a secret that a detector finds: the manifest's `start` has the replacement, and the secret's bytes are in no object of the store (for Claude Code and for Codex, and for a session whose title is a name).
4. `show` for a commit with five sessions starts no Git command that reads a transcript blob (count the commands of the fake host or of the real one, as the query tests do), and prints the same `firstPrompt` as before for prompts within 1,024 bytes; for a longer one `bytesLeftOut` is still right.
5. The entry that the ledger gets from a manifest with a prompt has no `prompt`, and `core::sync` selects nothing for a remote at level `ledger` that holds one (a test over the selection, not a reading of the code).
6. `scripts/gate fast` passes; the e2e suite passes; mutation check on the changed lines.

## Out of scope

Reading queries in fewer Git processes (M2-5c). The prompt in `sessions` or in the HTML page (M5). Old snapshots.
