PACKET: M2-8-prompt-in-manifest
STATUS: done
REQS: REQ-QUERY-001, REQ-NFR-005, REQ-REDACT-001, REQ-SYNC-002

Every acceptance point is met after round 2. The sections up to "Round 2" are the report of round 1, when the status was `partial`: the end-to-end suite failed there because `tests/e2e` was outside the file list. "Round 2" at the end has the final state.

## What changed

- `crates/core/src/record/`: `Prompt` (it can only be made valid) and `derive_prompt`. The control and whitespace lists of FORMATS 4 are now one copy each, shared by title and prompt. The manifest reads and writes the optional key `prompt`; the ledger entry has none. `Manifest::with_prompt` is new. `Manifest::new` stays as the constructor without a prompt, so tests outside the list compile unchanged.
- `crates/core/src/capture/`: the prompt goes from the facts into the manifest. The facts are read from the redacted transcript only.
- `crates/adapters/src/`: each reader returns the first typed prompt beside the title, also when the title is a name.
- `crates/cli/src/show.rs`, `show/page.rs`, `content.rs`: `show` takes the prompt from the manifest. The code that read transcripts for it is removed, with no fallback.
- `crates/cli/src/import/read.rs`: one line, `prompt: facts.prompt`. **This file is not on the packet's list.** It is the only place where adapter facts become capture facts, and the drain uses it too. No file of the drain was edited.
- Test support outside `show`: `crates/cli/tests/cli/machines.rs` and `hook/inside.rs` (the recording machine keeps what Git was given on stdin). Examples `show.json`, `sessions.json`, `sessions-range.json`: only snapshot IDs changed.

New files, which Nix does not see until they are staged:

- `crates/core/src/record/characters.rs`
- `crates/core/src/record/prompt.rs`
- `crates/adapters/src/typed.rs`
- `docs/plan/reports/M2-8-prompt-in-manifest.md`

The changes in `docs/spec/**` and `scripts/dev/gen-vectors.py` were in the tree when I started. I did not touch them.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, all nine steps ok; no file under `crates` changed after it)
- acceptance:

| # | Test | Seen failing first |
|---|---|---|
| 1 | `every_first_prompt_gives_the_stated_object` and the snapshot tests in `crates/core/tests/record_vectors.rs` | yes, with a stub that derives and reads no prompt |
| 2 | `a_derived_prompt_is_valid_and_derives_itself` in `record_properties.rs` | yes, same stub |
| 3 | `a_secret_in_the_first_prompt_is_not_in_the_manifest` in `crates/cli/tests/cli/secrets.rs`: Claude Code with no name, a generated name and a given name; Codex; also a secret across byte 1,024 | not before the code: it passed on its first run because core was done. It fails for the right reason under mutation A below |
| 4 | `show_reads_no_transcript` (five sessions, real Git, looks at what `cat-file` is asked for); `a_long_prompt_is_cut`; `queries_only_read_and_ask_git_little` (limit for `show` 11, now 10) | the first yes (5 transcripts read, 0 wanted), the limit yes. `a_long_prompt_is_cut` passed with the old `show` as well, which shows the output is the same |
| 5 | `with_level_ledger_no_prompt_goes` in `crates/core/tests/sync/scenarios.rs`, over the selection | yes, with the stub |
| 6 | gate passes; mutation check done; end-to-end suite fails, see below | |

- tests added: those above, and `a_prompt_is_a_start_and_the_length_of_the_whole`, `a_carriage_return_before_a_line_feed_is_left_out`, `exactly_the_listed_characters_are_changed_and_trimmed_in_a_prompt`, `the_first_prompt_is_kept_beside_a_name` (Claude Code), `the_first_prompt_is_kept_beside_the_title` (Codex), `the_first_prompt_with_a_text_is_kept` (generic). `a_file_without_a_parent_keeps_its_snapshot_id` was changed: it now checks that the old ID still belongs to the manifest without the prompt, and the exact bytes with it.
- end-to-end, this tree: 112 passed, 45 failed. All 45 stop in the harness check `the store is not sound: no entry is the projection of the manifest`. 4 of them are in `queries.rs`, which is unchanged.
- end-to-end, in a copy with the patch: with only the `sound.rs` line, 156 passed and 1 failed (`an_import_records_the_facts_of_the_transcript`); `queries.rs` 32 of 32. With both lines I ran `capture.rs` again: 25 of 25. The whole suite was not run once more with both lines.
- mutation check:
  - A, by hand in a copy: the prompt taken from the source file before redaction. Caught by `a_secret_in_the_first_prompt_is_not_in_the_manifest` (the secret stood in the manifest) and by `everything_in_the_manifest_comes_from_the_redacted_transcript`.
  - B, by hand in a copy: `bytesLeftOut` counted from the start, not from the whole prompt. Caught by `a_long_prompt_is_cut`.
  - cargo-mutants on the changed lines of `core` and `adapters`: 69 mutants, 48 caught, 21 did not compile, none survived.
- verification (V packets): not one.

## Not done / known gaps

- `tests/e2e` is not updated, so the end-to-end suite is red until the patch is applied.
- Not run: `scripts/gate full`, `nix build`, `nix flake check`, and Kani. I did not compile `verification/proofs`; a search found no use of `Manifest` there.
- cargo-mutants was not run on `crates/cli`; there only mutation B.
- In one end-to-end run in the copy, `fact_05_a_remote_that_moves_during_the_push_refuses_in_other_words` (`transport_spike.rs`) failed: Git answered `[remote rejected] (failed to update refs)`. It passed in the runs before and after. I did not look for the cause.

## Needs a decision

1. **Apply this patch to `tests/e2e`, or widen the packet so that I may.** I recommend applying it. It follows FORMATS 3.3 and 4: the ledger entry has neither `title` nor `prompt`. The harness still refuses an entry that holds a prompt, so nothing is weakened. File: `/Users/tomas/experiments/gitregister/.work/m28-mut/e2e-proposed.patch`.

```diff
--- a/tests/e2e/src/sound.rs
@@ fn projection
-        .filter(|(name, _)| name != "title" && name != "t")
+        .filter(|(name, _)| name != "title" && name != "prompt" && name != "t")
--- a/tests/e2e/tests/capture.rs
@@ an_import_records_the_facts_of_the_transcript
             r#"{{"ended":1790703553,"parent":"run_1","#,
+            r#""prompt":{{"bytes":17,"start":"Pick up\u000a issue 1."}},"#,
```

   The comment above `projection` ("without the title") should then also name the prompt.

2. **Generic format: which prompt counts when the first prompt entry has no text?** FORMATS does not say. I take the first prompt entry with any text left, which is what `show` printed before and what the other two formats do. The title still comes from the first prompt entry only. I recommend stating this in FORMATS 5.

## Out-of-scope observations

- `show` differs from before in these cases, all following from the format: a prompt that nobody typed (scheduled, wrapped in a tag, an automatic Codex turn) is no longer shown as the first prompt; tabs and other control characters appear as spaces; sessions recorded before this packet show no first prompt.
- `show` no longer notices a transcript object that was swapped for other bytes of the same size, because it does not open it. `content_that_the_ledger_does_not_describe_is_not_shown` now expects the prompt of the manifest in that case.
- A control character before `<` now counts as beginning with `<`, because the test for a tag uses the cleaned text.
- A snapshot from before this packet whose content is missing from the store is not written again by a new capture of the same transcript: its ID was made without a prompt.
- The packet speaks of a Codex thread name as a title. The adapter reads no such name; Codex titles come from prompts only.

## Round 2

### What changed

- `tests/e2e/src/sound.rs`: the projection leaves out `prompt` as well as `title`, and its comment says so.
- `tests/e2e/tests/capture.rs`: the expected manifest of `an_import_records_the_facts_of_the_transcript` has the prompt.
- `crates/adapters/tests/generic.rs`: new test `after_a_blank_first_prompt_the_second_is_the_prompt_and_not_the_title`. Until now the two halves of the rule had a test each, but none stated this case. No product code changed in round 2.

### Evidence

- gate: `RESULT: PASS` on the final tree, in the second of two runs. The first run failed in one test, `install::asked::outside_a_repository_nothing_happens`; see "Observations".
- end-to-end (a): 157 passed, 0 failed, one run of the whole suite with both lines. `queries.rs` 32 of 32, unchanged.
- `fact_05_...` (a): it passed in this run. Over both rounds it failed once in four runs of the suite. The one message: `another refusal: [remote rejected] (failed to update refs)`. The test prints no more of Git's output than that.
- the harness still refuses an entry with a prompt: tried with a temporary test in a copy. It complained twice, `the key prompt is unknown` and `no entry is the projection of the manifest`. No test that stays states this.
- proof harnesses (b): `scripts/qa/kani.sh --only-codegen` compiles all of them without checking any: exit 0, under two minutes. The crate depends on `register-kernel` only, so it cannot see `Manifest`, and this packet does not change the kernel.
- mutants of `crates/cli` (c): 25 on the changed lines of the four files, 19 caught, 6 did not compile, none survived. Run with the tests of `show`, `sessions`, `transcript`, `secrets`, `shapes` and `import` and the unit tests, not the whole suite.
- by hand: the title of the generic format taken from the second prompt when the first is blank. Result: `after_a_blank_first_prompt_...` fails. Restored.
- hand trial (e), release build, a prompt of 1,352 bytes with a tab and three CR LF:

```
$ gitregister show HEAD
555e10369103  Add a
  trial:one  trial  2026-12-24 07:00 UTC  2 steps in 9 s
    link        manual     linked by hand
    transcript  here
    prompt      Rework the parser of dates.
                Keep the old names.
                (1,301 bytes left out)

$ gitregister show HEAD --json     (the member firstPrompt)
"firstPrompt":{"text":"Rework the parser of dates.\nKeep the old names.","bytesLeftOut":1301}
```

  The manifest has `bytes` 1,348 (the source less three CR and the last space) and a `start` of 1,023 bytes, because the cut at 1,024 fell behind a space. 47 bytes shown and 1,301 left out are 1,348. The whole output is in `/Users/tomas/experiments/gitregister/.work/m28-mut/trial.txt`.

### Differences from what was asked

- The trial repository was made with `mktemp -d`, not under `.work/m28-mut/`: the hook refuses Git commands that change a repository anywhere else. I removed it afterwards.
- `show <session>` does not exist: `show` takes commits, and `show trial:one` answers `'trial:one' names no commit of this repository` with status 2. I linked the session to `HEAD` and ran `show HEAD`.

### Not done / known gaps

- Not run: `scripts/gate full`, `nix build`, `nix flake check`, and the model checking itself.

### Needs a decision

none

### Observations

- `install::asked::outside_a_repository_nothing_happens` can fail on a busy machine. It compares all files of the fixture before and after. The only difference was `code/.git/objects/maintenance.lock`, there before and gone after. That is most likely the background maintenance which Git starts after the fixture's commit; I did not prove it. The load was 60 to 75. The test then passed ten times out of ten alone, and in the second gate run. Setting `maintenance.auto=false` in the fixture should end it; I changed nothing.
