# Recording Pi sessions

Run these commands in the Git repository where you work with [Pi](https://github.com/earendil-works/pi).

```sh
git register init --agent pi --dry-run
git register init --agent pi
git register doctor
```

If Pi is already open, run `/reload` in Pi. Ask it to edit a file, then commit the change. To see what gitregister recorded, run the following commands.

```sh
git register show HEAD
git register sessions --provider pi
git register transcript pi:019b4e6a-1f2d-7c3e-8a4b-5d6e7f809a1b
```

Replace the example session key with the key from `sessions`. Pi generates a unique ID by default. If you use `pi --session-id`, choose a different ID for each conversation in the same Git repository, including its linked worktrees.

## What gets installed

Plain `git register init` detects Pi by its agent directory. Use `--agent pi` to select only Pi, even before its first run. The command installs Git hooks in the repository and a global [Pi extension](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/extensions.md) at `~/.pi/agent/extensions/gitregister.js`. If you use a different Pi home, set `PI_CODING_AGENT_DIR` for both programs.

The extension reports the session ID, transcript path, working directory and phase. The background process reads and redacts the file. The extension skips sessions without a file, including `pi --no-session`. A repository without a register records nothing.

To stop recording in one repository, run `git register pause`. To remove the extension and this repository's Git hooks, run `git register uninstall --agents`. This also removes gitregister's hooks for other agents across all repositories. It leaves an edited or unrelated extension file alone.

## Importing an existing session

Automatic capture reads files under Pi's `sessions/` directory, or directly in the directory you set with `PI_CODING_AGENT_SESSION_DIR`. Set overrides to absolute paths in the environment of both programs. If you use a separate `--session-dir` or disable extensions, you can import an individual [Pi session file](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/session-format.md).

```sh
git register import /path/to/session.jsonl
git register link HEAD pi:019b4e6a-1f2d-7c3e-8a4b-5d6e7f809a1b
```

The second command is optional. Use it when you know the session worked on that commit. Import detects Pi from the file header. You can also specify `--format pi-jsonl --provider pi`. Importing the same file again picks up new messages.

## How commits are linked

Pi's [shell tools](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/environment-variables.md) pass the session ID and file to Git. The Git hook records that exact path even if the extension is disabled. It checks the session directory and header before capture. A command you type in Pi with `!` or `!!` supplies no agent marker. Successful `edit` and `write` calls can still provide evidence that Pi helped with a commit. Attempted writes also count when checking `register.exclude`.

gitregister stores the redacted session file, including branches. The transcript view shows the conversation in file order. A fork can contain work from another checkout. Entries older than the fork are left out of its view and commit evidence. Forks and sessions with incomplete nested tool records are marked as mixed and held back from automatic sharing.
