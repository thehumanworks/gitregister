# Status

Updated: 2026-12-22

**Milestone:** M0 (foundations), closing.

| Item | State |
|---|---|
| Research record (`docs/research/`) | done |
| Specification, architecture, decisions, roadmap | written; revised on 2026-12-22 for plain Rust with a separate verification layer (D8), Nix tooling (D9), commits per packet (D10) |
| QA harness (`scripts/gate`, `scripts/qa/`), hooks, agents, skills | in place |
| Nix dev shell, `nix build`, `nix flake check` | in place |
| Workspace (packet M0-1) | accepted: seven crates, lint policy, kernel `hex`, `gitregister --version` |
| Verification layer | not started; Kani is not in nixpkgs and must be packaged (packet V-1) |

## Next

1. Apply the design review (`docs/plan/reviews/design-review-1.md`) to the specification.
2. M1: kernel and core data.
3. V-1: Kani in the dev shell and the first harness (K1), beside M2.

## Notes

- The colima profile `rattle` (stopped) is left over from the dropped Rattle plan. `colima delete rattle` removes it.
