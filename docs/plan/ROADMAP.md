# Roadmap

Milestones are closed in order. A milestone closes when its exit criteria hold,
`make gate-full` is green, the codex review has no open blocking finding, and
the architect has recorded the result in `docs/plan/STATUS.md`.

Task packets live in `docs/plan/tasks/`. One packet is one unit of work for one
implementer. The architect writes packets; implementers do not create or edit them.

| # | Milestone | Requirements closed | Exit criteria |
|---|---|---|---|
| M0 | Foundations | NFR-001, NFR-002, TOOL-001..003 | Workspace builds; Nix dev shell, `nix build` and `nix flake check` work; gate green |
| M1 | Kernel and core data | STORE-006, LEDGER-001/002 (pure part), REDACT-001..004, VER-001/002 | K1-K7 functions implemented with unit and property tests; canonical codec, SHA-256, ledger map, redaction in place |
| M2 | Git storage | STORE-001..005, LEDGER-003/004, LINK-001..004, SYNC-001..005 | `init` (refs and config only), `link`, `import`, `show`, `verify`, `sync`, `push`, `fetch` work end to end with two clones and a bare remote, including concurrent pushes |
| M3 | Capture | CAPTURE-001..003, 005..008, LINK-005..007, INST-001..005, LINEAGE-001 | A real Claude Code session and a real Codex session end with a linked, redacted, pushed record and no manual step; hooks chain and fail open |
| M4 | Query | QUERY-001..008, LINEAGE-002/003/005 | Every query command with text and `--json` output; `why` finds the tool call for a line in the fixtures |
| M5 | Forges and policy | FORGE-001..005, LINEAGE-004 | PR/MR comment and squash lineage against fake forges, and once against a real GitHub and GitLab test repository when the owner provides one; CI templates |
| M6 | Viewer, API, privacy | SERVE-001..003, PRIV-001..004 | Viewer usable in a browser; GitRegister read API answers as specified; `purge` verified across two clones |
| M7 | Hardening and release | NFR-003..007, CAPTURE-004 | Full e2e matrix, performance budgets measured, docs complete, release artifacts and install path |
| V | Verification layer (runs beside M2 to M7, blocks only the release) | VER-003..005 | Kani packaged in the dev shell; a harness per K-property with a stated bound, all passing; mutation testing of `kernel` and `core` with no unreviewed survivor |
| S | Stretch | VER-006 | Unbounded proofs of K2 and K3 |

## Order inside a milestone

1. Architect writes the packets.
2. Implementer (Opus 5.6) works one packet: tests first, then code, then `scripts/gate fast`.
3. Spec auditor (read-only) checks the packet's diff against its requirements.
4. Architect reviews, runs the gate, commits the packet on `dev`.
5. Codex (gpt-6.3-astra) reviews the milestone diff; blocking findings become packets.
6. Architect closes the milestone after `scripts/gate full`.

The verifier (Opus 5.6, highest effort) works the V packets independently of the product milestones, starting once M1 has landed.

## M0 packets

- `M0-1-workspace`: cargo workspace and crate skeletons, lint policy, remove `serde_json`, the first kernel module (hex), a binary that prints its version.

The Nix dev shell, package and flake check were written by the architect as part of the environment.
