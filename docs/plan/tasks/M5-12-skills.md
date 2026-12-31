# M5-12. Two skills for agents that use gitregister

Milestone M5. Modeler, then implementer and independent acceptance tester.
Depends on M5-7 and M4-5a. Decision D114.

## Goal

An agent given only the binary can run `git register skills load` and investigate
a line in a commit. A person can install the same skill for future sessions,
or choose a separate guide for configuring capture. Existing users see one new
entry in `help --all`. No migration, implicit install or settings change.

## Requirements

- REQ-SKILL-001 covers listing, loading and both workflows.
- REQ-SKILL-002 covers single-file installation, idempotence and refusal.
- Preserve REQ-STORE-004, REQ-INST-005, REQ-NFR-006 and REQ-NFR-008.
  Check the design before writing product code (REQ-VER-007).

## Design and order of work

1. Check ARCHITECTURE §§5.9 and 7.5 against the two agent locations and
   actual command syntax. Model a single chosen destination, including rivals
   from different releases. A design fault goes back to the circle.
2. Acceptance tests from the specification and CLI tests first. Cover both
   spellings, help width and status, both defaults and each named choice.
3. Keep one closed catalog with `include_str!` for each
   `crates/cli/skills/<name>/SKILL.md`. Use the existing command table and
   output path. Ensure `load` preserves the exact bytes through that path.
   Teach local history, uncertainty and privacy with real examples.
   Separate setup diagnosis from actions that require consent.
4. Reuse the hook worktree guard and expose the bounded `git_directory`
   reader from `drain.rs` for D114 V2. Keep filesystem work in host. Prefer
   `Temporary::open_apart`, `fill` with flush and `create` to implement
   exclusive publication. The store's fixed temporary name is unsafe here.
   Use bounded reads of regular files. No changes to other writers.
5. Check generated sequences, competing writers and errors, then take a
   fresh pass from the checkpoint. Test the packaged binary away from a
   checkout with a disposable home. Compare loaded and installed bytes.
   Exercise the guides on a synthetic repository.

## Model

`verification/models/skills/Skills.tla` and `Skills.cfg`. Check selection,
isolated load, honest success, no replacement, safe paths, publication of
whole files, interruptions, collisions and completion under scheduled steps
and returning I/O. Carry the invariants in two generated tests. `skills_use_only_the_bundle`
covers selection, load isolation and refusal before writes.
`skills_keep_the_winner` covers unsafe destinations, contention, retries
after interruption, complete publication, truthful results and completion.
Name each property above its test. Leave TypeOK to TLC.

## Files

Modeler owns `verification/models/skills/` and the index. Implementer owns
`crates/cli/skills/`, the skills command, CLI dispatch, table, worktree guard
visibility, host file primitives and their tests. Acceptance owns
`tests/e2e/` alone. No third-party crates, changes to contributor skills,
hook behaviour, store formats, tracked project installations or force flags.

## Acceptance

- List without a repository, Git on PATH or an installed copy. Compare load
  output with each source and installed file. Reject invalid action, name,
  target, extra arguments and unsupported options before writes.
- Run install twice, also with a read-only identical file, edited file,
  unrelated temporary, unsafe path, linked worktree or symlink. Include
  a separate Git directory and nested and unrelated dotfiles repositories. Preserve
  conflicts without leaking bytes. A concurrent winner keeps its entire file.
- Run TLC, `scripts/gate fast`, due requirement tracing, end-to-end tests
  and `nix build`. Record limits as well as passes.
