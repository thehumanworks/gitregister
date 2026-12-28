# M7-4b-sandbox-tests: the tests in the Nix sandbox on Linux
Milestone: M7    Agent: implementer    Depends on: M7-4a

## Goal
`nix build` and `nix flake check` pass on Linux with the Nix sandbox on. Today 4 of 1,054 tests of the CLI target fail there (found by piece B, 2026-12-28); the sandbox was off on the Mac, and the build machine never built the package alone.

## Requirements
- REQ-TOOL-002: `nix build` produces the binary and `nix flake check` runs the fast gate in the sandbox. REQ-NFR-003.

## Design
Fixed:
- `install::by_hand::init_takes_its_lines_away_beside_a_call_that_was_added_by_hand` and `install::somebody::a_hook_keeps_its_arguments_and_its_input` run a hook that begins with `#!/usr/bin/env bash`; the sandbox has no `/usr/bin/env`. Where that file does not exist the hook that is **run** begins with the absolute path of the `bash` on `PATH`; everywhere else nothing changes. One helper for both.
- `hook::message::the_message_file_keeps_its_mode`: the sandbox refuses the set-group-ID bit, which Git gives to directories with `core.sharedRepository`. The half of the test that needs it asks first whether a directory can get the bit, and is left out where not; the first half always runs.
- `held::a_test_that_panics_leaves_no_program_behind`: `kill` was missing; the architect has added `procps` to the package's check inputs. See that it passes.
- No product code changes. No test is skipped as a whole.

## Model
none: tests only.

## Files
May create or change: `crates/cli/tests/**`, `tests/e2e/**` if the end-to-end tests fail for the same reasons.
Must not change: `crates/*/src/**`, `flake.nix`.

## Acceptance
1. `nix build` passes with the sandbox on (`--option sandbox true`, under the `setpriv` prefix of `docs/plan/CLOUD.md`), and so does `nix flake check`.
2. The three tests pass in the dev shell too and still run their whole length there.

## Out of scope
`aarch64-linux`.
