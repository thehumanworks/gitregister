---
name: codex-cli-invocation
description: How to call the codex CLI with gpt-6.3-astra on this machine without it hanging or erroring
metadata:
  type: reference
---

On this machine `codex exec` needs three things or it fails: `-c daybreak=false` (the user-level `~/.codex/config.toml` enables a feature that gpt-6.3-astra rejects with "Daybreak is unavailable"), stdin closed or a prompt on stdin (otherwise it waits forever), and an explicit sandbox (`-s read-only` for reviews) because the user's default is `danger-full-access`. Do not edit the user's codex config. In the gitregister project this is wrapped by `scripts/codex review|ask|solve`.
