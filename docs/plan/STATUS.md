# Status

Updated: 2026-12-22

**Milestone:** M1 (data contracts), starting. M0 is closed (tag `M0-done`).

| Item | State |
|---|---|
| Research record (`docs/research/`) | done |
| Specification | revision 2, after design review 1: private store, sharing by consent, content-addressed records, snapshots, events and drain (DECISIONS D11 to D17) |
| Formats and reference vectors (`docs/spec/FORMATS.md`, `docs/spec/vectors/`) | written; vectors come from `scripts/dev/gen-vectors.py`, which shares no code with the product |
| QA harness (`scripts/gate`, `scripts/qa/`), hooks, agents, skills | in place; a requirement now counts as covered only when a test names it |
| Nix dev shell, `nix build`, `nix flake check` | in place |
| Workspace (packet M0-1) | accepted: seven crates, lint policy, kernel `hex`, `gitregister --version` |
| Verification layer | not started; Kani is not in nixpkgs and must be packaged (packet V-1) |

## Next

1. M1 packets, in the order of `docs/plan/ROADMAP.md`: `M1-1-hash-codec`, `M1-2-names-union-replace` and `M1-3-json-reader` can run side by side; then `M1-4-records`, `M1-5-detectors`, `M1-6-trees`.
2. Codex review of the M1 diff, then `scripts/gate full`.
3. V-1: Kani in the dev shell and the first harnesses (K1, K5), once M1 has landed.

## Open questions for the owner

- Live GitHub and GitLab rows of the compatibility table (M7) need a test repository on each. Nothing is pushed anywhere until the owner provides them.

## Notes

- The colima profile `rattle` (stopped) is left over from the dropped Rattle plan. `colima delete rattle` removes it.
- Revision 2 has not yet had a second-model review of its own. It is reviewed with the M1 diff, where the formats meet code.
