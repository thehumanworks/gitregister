# Status

Updated: 2026-12-22

**Milestone:** M1 (data contracts), starting. M0 is closed (tag `M0-done`).

| Item | State |
|---|---|
| Research record (`docs/research/`) | done |
| Specification | revision 3, after design review 2 (`docs/plan/reviews/spec-r2-formats.md`): transport in the code repository with the store as object directory, ledger-only snapshot currency, sharing levels `none`/`ledger`/`all`, voids that a person can link after, closed evidence grammar, transactional local writes (DECISIONS D18 to D23) |
| Formats and reference vectors (`docs/spec/FORMATS.md`, `docs/spec/vectors/`) | revised with the specification; vectors come from `scripts/dev/gen-vectors.py`, which shares no code with the product. Tree vectors come with packet M1-6 |
| QA harness (`scripts/gate`, `scripts/qa/`), hooks, agents, skills | in place; a requirement now counts as covered only when a test names it |
| Nix dev shell, `nix build`, `nix flake check` | in place |
| Workspace (packet M0-1) | accepted: seven crates, lint policy, kernel `hex`, `gitregister --version` |
| Verification layer | not started; Kani is not in nixpkgs and must be packaged (packet V-1) |

## Next

| Packet | State |
|---|---|
| `M1-1-hash-codec` | accepted (`27d56d8`) |
| `M1-3-json-reader` | accepted (`e8045e6`) |
| `M1-2-names-union-replace` | packet revised after review 2; next |
| `M1-4-records` | packet revised after review 2; after M1-2 |
| `M1-5-detectors` | packet revised after review 2; after M1-4 (both change `core`) |
| `M1-6-trees` | packet not written yet |
| `V-1` | Kani in the dev shell, harnesses K1 and K5, tracing and perimeter hardening; before M1 closes |

Then: codex review of the M1 diff, `scripts/gate full`, close M1.

## Open questions for the owner

- Live GitHub and GitLab rows of the compatibility table (M7) need a test repository on each. Nothing is pushed anywhere until the owner provides them.

## Notes

- The colima profile `rattle` (stopped) is left over from the dropped Rattle plan. `colima delete rattle` removes it.
- Design review 2 was run on revision 2 before the formats met more code; its dispositions are DECISIONS D23. Revision 3 itself is reviewed with the M1 diff.
