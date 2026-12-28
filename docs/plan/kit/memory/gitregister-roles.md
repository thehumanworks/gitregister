---
name: gitregister-roles
description: The owner's standing instructions for who does what, and the chosen technical direction, in the gitregister project
metadata:
  type: feedback
---

In the gitregister project (owner's request, 2026-12-22) the main session is planner, architect and quality enforcer and does not write product code. Implementation goes to Opus 5.6 subagents; review and tasks where Opus may fail go to gpt-6.3-astra through the codex CLI ([[codex-cli-invocation]]). The owner delegated trajectory decisions and asked for a product that is complete, impressively implemented and above all practical and useful.

Direction set by the owner on 2026-12-22, replacing my first plan: no Rattle; plain Rust with formal verification added as a separate layer; Nix manages all project tooling; local commits approved, one per accepted packet, no push.

**Why:** the owner wants high correctness and scope alignment without a research-preview toolchain in the build.

**How to apply:** load the project's `orchestrate` skill; tools only through `flake.nix` / `nix develop`, never host installs; commit accepted packets on branch `dev` (my choice of branch, since `main` had no commits), with no attribution lines. A stopped colima profile `rattle` is left over from the dropped plan; the owner may delete it with `colima delete rattle`.
