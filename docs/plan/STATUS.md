# Status

Updated: 2026-12-22

**Milestone:** M1 (data contracts), starting. M0 is closed (tag `M0-done`).

| Item | State |
|---|---|
| Research record (`docs/research/`) | done |
| Specification | revision 3, after design review 2 (`docs/plan/reviews/spec-r2-formats.md`): transport in the code repository with the store as object directory, ledger-only snapshot currency, sharing levels `none`/`ledger`/`all`, voids that a person can link after, closed evidence grammar, transactional local writes (DECISIONS D18 to D23) |
| Formats and reference vectors (`docs/spec/FORMATS.md`, `docs/spec/vectors/`) | revised with the specification; vectors come from `scripts/dev/gen-vectors.py`, which shares no code with the product. `trees.json` states whole ledgers and session trees: which links count, which snapshots are current, merges, refused trees, what commands write |
| QA harness (`scripts/gate`, `scripts/qa/`), hooks, agents, skills | in place; a requirement now counts as covered only when a test names it |
| Nix dev shell, `nix build`, `nix flake check` | in place |
| Workspace (packet M0-1) | accepted: seven crates, lint policy, kernel `hex`, `gitregister --version` |
| Verification layer | tooling in place: Kani 0.69.0 and its Rust toolchain are pinned in the dev shell (`nix/kani.nix`), `verification/proofs` has a first harness, `scripts/qa/kani.sh` compares runs with `verification/harnesses.txt`, the perimeter check refuses deleted harnesses and lowered bounds. Verified on macOS (Apple silicon) only; the Linux package evaluates but has not been built |

## Next

| Packet | State |
|---|---|
| `M1-1-hash-codec` | accepted (`27d56d8`) |
| `M1-3-json-reader` | accepted (`e8045e6`) |
| `M1-2-names-union-replace` | accepted (`0825a7a`) |
| `M1-4-records` | accepted |
| `M1-5-detectors` | running |
| `M1-6-ledger`, `M1-7-session-tree` | packets written, with their vectors (`trees.json`); after M1-5 |
| `V-1-kani-k1-k5-k7` | running |
| `V-2` | harnesses for K2, K3, K4, K6; before M1 closes |

Then: codex review of the M1 diff, `scripts/gate full`, close M1.

## Open questions for the owner

- Live GitHub and GitLab rows of the compatibility table (M7) need a test repository on each. Nothing is pushed anywhere until the owner provides them.

## Notes

- The colima profile `rattle` (stopped) is left over from the dropped Rattle plan. `colima delete rattle` removes it.
- Hardening, to settle before M1 closes: `Assembler::json_string` escapes a whole piece before it checks the size (up to six times the piece in memory for a moment); `UnionError` has no `Display`; `RecordError::Encoding` cannot be reached by a test.
- Remote names that differ only by case can collide as loose refs on a file system that ignores case, as in Git itself. To document with `init` (M2).
- Design review 2 was run on revision 2 before the formats met more code; its dispositions are DECISIONS D23. Revision 3 itself is reviewed with the M1 diff.
