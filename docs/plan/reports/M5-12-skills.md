# M5-12 · Load or install agent skills

The [plan](../tasks/M5-12-skills.md) and [D114](../../spec/DECISIONS.md#d114-ship-the-agents-guide-with-the-command-that-it-describes)
cover REQ-SKILL-001 and REQ-SKILL-002. Both votes were 5/5. The
[bounded model check](MODEL-skills.md) preceded product changes. The second
decision refined the implementation of the model's blocked destination.

## What changed after the first pass

- `why` can identify a child as the writer when only its parent appears in
  `show`. The history guide now uses `session.key` for that exact match.
  A synthetic parent and child in a SHA-256 repository demonstrated the difference.
- The first help row pushed three other rows to 80 columns. Shortening the
  placeholder restored the width limit for both command names.
- A broken Git directory override could make a checkout look like an ordinary
  directory. A linked worktree could also lose sight of the main checkout
  when its Git directory was elsewhere. The latter happened even with the
  metadata under `admin/.git` and a different repository inside the main one.
  Check resolved ancestors and refuse indeterminate markers. The hook
  installer still uses its original check.

## Evidence on x86-64 Linux

- The six new end-to-end tests first failed on the original binary. The new
  build passed the skills, commands and footprint suites (42 tests). The
  guide examples ran against synthetic data with disposable homes. Git
  2.34.8 and 2.56.1 both passed the worktree and content trials.
- All 18 focused CLI and table tests passed. The host interruption test
  detected omission of the file sync. A loader changed to trust an installed
  file failed the edited-copy test. Removing the check for an unreadable
  pointer failed the separate-checkout regression.
- A standalone copy worked without Git or HOME for list and load. Both agent
  installations matched the corresponding source bytes. Six rounds of
  eight concurrent processes included two different bundles for the same
  name. Each round had one creator, only the winning version reported success,
  and all observed copies were whole.
- The optimized release binary from the Nix build also passed the
  standalone trial and all 48 competing installations.
- The changed crates passed Clippy with warnings denied. Required test
  references and the README check passed.

## Limits

The model covers two commands and an external creator at one destination.
It assumes stable ancestors and private staging files. A killed writer
can leave a hidden temporary. The check gives no power-loss guarantee.
The trials used real Git and synthetic sessions. No macOS run or live
agent account was used.

The local fast gate passed all 37 small TLC configurations. At the owner's
request, the local gate and Nix package check stopped during the Rust suite.
The results above precede the merge of the newer main branch, including Pi
capture. No local CI was run on that merge.
