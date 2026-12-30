# Troubleshooting

The first check reports on Git itself. Expect `ok` with Git 2.45 or newer.
Git 2.34 through 2.44 report `warn` because they can skip commits in a partial clone.

```console
$ git register doctor --json | jq -r '.checks[0].result'
<git-result>
```

Run `git register doctor` without the filter to read **all** the checks and suggested fixes. The first result above is for Git alone. A warning points to something to review, a failed check gives status 1, and a skipped check indicates that a prerequisite was missing.

| Check | What to do |
| --- | --- |
| `git` | Put a working Git 2.34 or later on `PATH`. Check the version in the same environment as the hook. |
| `repository` | Run in a Git repository or pass `-C` with its path. Check any inherited `GIT_DIR` and `GIT_WORK_TREE` settings. |
| `store` | Run `git register init` for a new register. If a file or symlink blocks the store, inspect and preserve it before moving it aside. |
| `permissions` | Make the register directory private to its owner. Check ownership, free space and write access in the common Git directory. |
| `lock` | Let another writer finish. Use a local file system with advisory locks if the current one cannot provide them. |
| `leftovers` | Read the listed paths. Run `git register repair` after an interruption. |
| `objects` | Check available space and the reported object or pack. Repair recoverable leftovers. Restore missing content from a trusted copy. |
| `ledger` | Run `git register verify --full`. Upgrade for a newer record format. Keep a copy before attempting recovery from a trusted ledger. |
| `binary` | Ensure `gitregister` and `git-register` from the same installation are first on `PATH`. |
| `git hooks` | Inspect `core.hooksPath` and existing hooks. Preview `init --dry-run` before reinstalling. Preserve other tools’ hooks. |
| `hook program` | Check that the installed executable still exists and hooks can run it. Rerun `init` after moving an installation. |
| `claude-code` | Check `CLAUDE_CONFIG_DIR` and the syntax and permissions of `settings.json`. Preview the installer again. |
| `codex` | Check `CODEX_HOME`, inspect `hooks.json` and review the hooks in `/hooks`. |
| `antigravity` | Check the user configuration in `~/.gemini/config/hooks.json` and the original location of the conversation logs. |
| `grok build` | This conditional check addresses compatibility with Claude hooks. Use the [generic transcript](agents.md) for these sessions. |
| `signing` | Set the named key, `register.sign` or `commit.gpgsign`, to a valid boolean in the reported configuration file. |

## After an interruption

```console
$ git register repair --json | jq -r '.steps[0].step'
leftovers
```

Read the full output for anything that remains. Repair removes abandoned temporary files and retries failed events. It cannot reconstruct missing transcripts. Use `--nothing-running` only after checking that no Git or gitregister process is using this repository or its worktrees. Without working file locks, move the repository to a file system with reliable locks before relying on concurrent operations.

### Keep maintenance separate

Let Gitregister maintain its private store. Avoid running `git gc`,
`git repack` or `git prune` in that store while Gitregister is active.
The code repository can use its normal Git maintenance.

In particular, Git can treat `gc.pid` as stale after twelve hours.
If a machine slept during maintenance, check that the original process
really ended before running another repair. A lock file’s age alone
cannot tell you that. If Git reports a pack without its index, check
available disk space and run `git register repair` before removing
anything. Keep a backup of any remaining damaged files.

## The agent finished but nothing appeared

Check `git register status` for a pause, waiting events or the last failure. A Codex sandbox can allow edits in the worktree while restricting `.git`. Run the checks from a shell with access to the common Git directory. Review `git register scan --dry-run` before recovering missed sessions. You can also import a known transcript and make a manual link.

If Git cannot identify the repository within two seconds, a hook
can return without recording the event. The commit or push still
goes ahead. There may be no entry in `status` because the hook never
found the place to write the log. This can happen on a heavily loaded
machine.

Once the machine has caught up, check `git register show HEAD` for
the expected link. Preview recovery with `git register scan --dry-run`.
If the proposed links look right, run `git register scan`. A scan can
only use evidence that still exists. For a missed push, check the
sharing settings in `git register status`. If you intended to update
`origin`, run `git register sync origin`.

## A network operation waits

Check Git’s credentials and the remote URL from a foreground shell. A credential helper can open its own window even if terminal prompts are disabled. Gitregister cannot dismiss that window. Configure a noninteractive helper for automation. If signing needs a passphrase, finish the foreground operation with your signing agent available.

Each Git fetch that Gitregister starts has a ten-minute limit. A command can contact more than one remote or try again. The limit does not cover every step of a sync. A separate helper started for a foreground terminal prompt can outlive Git. If a fetch times out, check for a waiting helper before retrying.

A `.keep` file in the store can belong to a live fetch. Its contents alone do not say whether that fetch ended. `doctor` can report these files without treating them as corruption. Avoid removing them by hand while a fetch may still need them.
