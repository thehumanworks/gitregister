PACKET: M7-2-man-pages
STATUS: partial
REQS: REQ-INST-005

## What changed

- `crates/render/src/lib.rs` exposes the pure manual renderer.
- `crates/render/src/man.rs` builds the overview and each command page. It escapes roff requests and wraps text before mandoc expands UTF-8.
- `crates/render/tests/man.rs` checks punctuation, backslashes, hyphens and controls.
- `crates/cli/src/table.rs` supplies file and setting descriptions and an example in the help.
- `crates/cli/src/help.rs` gives the renderer the same usage, options and paragraphs the executable uses.
- `crates/cli/src/bin/gitregister-man.rs` writes the pages into a directory named by its one argument. The install phase runs `gitregister-man "$out/share/man/man1"`.
- `crates/cli/src/main.rs` opens the named manual when Git passes through a known subcommand and `--help`. The executable's own help remains available if the manual is missing.
- `crates/cli/tests/cli/main.rs` registers the tests.
- `crates/cli/tests/cli/man.rs` checks command and flag coverage, lint, both routes through Git, fallback and output errors.
- `crates/cli/tests/cli/binary.rs` updates the comment on the failing-viewer test.

## Evidence

- gate: reserved for the integrated branch by the lead.
- tests added: `every_command_and_only_its_options_are_in_the_manual`, `every_manual_passes_mandoc`, `git_opens_the_right_manual_and_the_executable_keeps_its_own_help`, `help_has_a_fallback_and_never_passes_an_unknown_name_to_man`, `manual_writer_needs_one_writable_destination`, `roff_cannot_turn_an_argument_into_a_macro`.
- Pinned rustc smoke test with the actual table, parser, renderer, writer, version and manual dispatch, isolated from the rest of the CLI. Eight tests passed including the pipeline parser. The setup replaced the parser's argument-error formatter with a panic and used a small executable calling the manual dispatch directly. It did not exercise machine startup or the command handlers.
- `mandoc -T lint` passed without diagnostics for all 35 pages then generated. An initial run caught long input lines. Git 2.56.1 with `MANPAGER=cat` displayed GIT-REGISTER(1) for `git register --help` and `git help register`, and GIT-REGISTER-SHOW(1) for `git register show --help`.
- mutation check: in the smoke copy, emitting a hyphen without its backslash failed `roff_cannot_turn_an_argument_into_a_macro`. Restoring the escape passed.

### Integrated manual trial

At `216aeef` and `6c7da97`, the dev build of `gitregister-man` generated 36 pages.
`mandoc -T lint` read all 36 with no diagnostics. In a temporary prefix
with a clean home, `scripts/qa/check-install.sh` passed with Git 2.56.1
and 2.34.8. It checks both version commands, `git help register`,
`git register --help` and `git register show --help`.

With no index in the new directory, mandoc 1.14.6 also printed a notice
about `mandoc.db` for the two overview calls. Running
`makewhatis "$prefix/share/man"` on a writable copy of the pages cleared
the notice on both Gits. All three help calls displayed the right page
in both trials.

## Not done / known gaps

The [integration checklist](../COMPLETION.md) tracks Cargo, the release
installation and the packaged build separately from this dev build.

## Needs a decision

None.

## Out-of-scope observations

The probe of Git 2.56.1 found that the first two help calls go straight to man. Git invokes the executable for the third form.
