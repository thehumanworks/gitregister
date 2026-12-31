# gitregister

gitregister records the sessions of AI coding agents (prompts, tool calls and responses) and links them to the Git commits they worked on.
For a change you find in `git log`, `git register` shows which sessions worked on it and the evidence for each link.
You can work offline without an account because the records stay in a private store inside `.git` unless you choose to share them.

## Status

gitregister is available as a binary preview. Some [acceptance checks](docs/plan/COMPLETION.md) remain open. There is no licence yet.

- You can record sessions, trace commits and lines, read transcripts in a terminal or browser, share records through Git and remove a session’s content.
- Earlier trials recorded live Claude Code and Codex sessions. Antigravity has only been tested with synthetic sessions.
- Installation checks passed on macOS and Linux, each on arm64 and x86-64. They cover the extracted commands, manual pages and local setup.
- The [compatibility table](docs/user/compatibility.md) lists the Git versions tried on x86-64 Linux with local remotes. Full macOS trials and live GitHub and GitLab trials are still pending. Windows is unsupported.

## What it does

- **Capture.** After `git register init`, hooks note when an agent session starts, stops or ends and when you commit. A background process then reads the transcript, replaces the secrets it finds, and stores the result. A sub-agent's transcript is recorded as a session of its own.
- **Link.** Each link says why it exists. An `agent` link comes from a process marker or evidence of a matching command. An `assisted` link means the session edited files in the commit. A `manual` link records your own judgement.
- **Follow rewrites.** Local amends and rebases can carry links to new commits as `rewritten`. Use `resolve` to inspect possible matches after a cherry-pick or squash. A session named in a commit message counts separately until you record a link. `resolve --write` records links as `derived`.
- **Look.** Read a session as text, Markdown, JSON or HTML. Use `blame` to see sessions by line and `why` to look for a matching tool call. Even an exact text match can be wrong about authorship. See [Reading history](docs/user/reading-history.md).
- **Share.** Choose which remotes can receive links and session metadata, and which can also receive redacted transcripts.
- **Delete.** Withdraw a link, redact a stored session again, purge its content or delete this clone’s register.

The hooks run quietly and let Git finish even if recording fails. Check `git register status` for errors. A late transcript can leave a link missing, and simultaneous commits can lead to a wrong match. Use `link` or `unlink` to correct the record.

## Try it

You can [install the binary preview](docs/user/getting-started.md#install-the-binary-preview) with Packslip, Nix or a download from GitHub. None of these methods needs a project checkout. Use synthetic sessions to try it.

To build from source with Nix, enable flakes and put Git on your path. Run these commands in a clone of this repository.

```sh
nix build
export PATH="$PWD/result/bin:$PATH"
```

The build also runs the tests. The result has the program under two names, so you can type `gitregister` or `git register`. To install both names and the manual pages, use `nix profile install .`. [Getting started](docs/user/getting-started.md) also covers offline installation with Cargo and a local example without an agent.

`git register skills` lists two built-in guides for agents. You can read them without a repository or an installed skill.

- `git register skills load` prints the default guide, `gitregister`. It shows how to find out why a line changed.
- `git register skills load gitregister-setup` prints the guide to checking capture and previewing setup.

`git register skills install [<name>]` installs one guide for Codex at `~/.agents/skills/<name>/SKILL.md`. Add `--agent claude-code` for Claude Code. The installer never overwrites a file. If it differs, move it aside and try again. To remove a skill, delete its `SKILL.md` by hand.

Then go to a repository in which you use an agent.

```sh
git register init --dry-run    # says what would change, and changes nothing
git register init              # creates the store and installs the hooks
git register doctor            # checks the installation
```

`init` keeps the hooks you have. It also adds hooks to Claude Code’s `settings.json` and the `hooks.json` files of Codex and Antigravity if it finds those agents. These files serve all your repositories. In a repository without a register the hooks do nothing. Use `--no-agents` to leave them alone. Codex runs the hooks only after you have reviewed them with `/hooks` in Codex.

Work with your agent and commit as usual. When the turn ends, look at the results.

```sh
git register status            # what is recorded, what waits, what failed
git register show HEAD         # the sessions of the last commit, and why they are linked
git register sessions          # all recorded sessions, the newest first
```

`sessions` prints the key of each session, such as `claude-code:<id>`. Replace `<session>` with that key to read the whole session.

```sh
git register transcript <session>
git register serve             # open the printed address and keep it private
```

If a hook missed work, preview `git register scan --dry-run`. A scan looks for Claude Code and Codex sessions since setup. It can read compressed Codex files if `zstd` is available. For Antigravity, import the file from its original directory. The [agent guide](docs/user/agents.md) also covers the generic JSON Lines format for other agents.

You can record a transcript yourself. Replace `<file>` with its path and review what would be redacted before importing.

```sh
git register redact --check <file>
git register import <file>
git register link HEAD <session>
```

To take the hooks out of the repository again, run `git register uninstall`. Add `--agents` to remove the agents' hooks too, for every repository.

## Commands

| Command | What it does |
|---|---|
| `init` | Create the register and install the hooks |
| `skills [<verb>] [<name>]` | List, load or install a guide for your agent |
| `import <file>` | Record a session from a transcript file |
| `scan` | Find and record what the hooks missed |
| `link <commit> <session>` | Say that a session worked on a commit |
| `show <commit>...` | Show the sessions of a commit and why |
| `log [<range>]` | List commits with their sessions |
| `blame [<rev>] <file>` | Show the commit and sessions of each line |
| `why [<rev>] <file>:<line>` | Look for the prompt and tool call that wrote a line |
| `stats [<range>]` | Count linked commits by agent, author and path |
| `export [<range>] --format agent-trace` | Write line attribution as Agent Trace records |
| `resolve <commit>...` | Find possible links and record them with `--write` |
| `sessions [<range>]` | List the recorded sessions |
| `transcript <session>` | Print a session |
| `serve` | Read commits and sessions in the browser |
| `unlink <commit> <session>` | Withdraw the link between a session and a commit |
| `status` | Show what is recorded, what waits and what failed |
| `doctor` | Check the installation and the register |
| `verify` | Check that what is recorded can be believed |
| `check --policy <name> <range>` | Check one or more policies for links, transcripts or signatures |
| `repair` | Put the register in order after an interruption |
| `redact --check <file>` | Report the secrets in a file, without showing them |
| `pause` | Stop recording in this repository |
| `resume` | Record again after `pause` |
| `private <session>` | Keep a session out of future shares from this clone |
| `allow <session>` | Let this clone share a session that is held back |
| `share <remote> [<level>]` | Show or choose what a remote receives |
| `fetch [<remote>]` | Get what others shared |
| `sync [<remote>]` | Fetch and send what the remote may receive |
| `forge <what> [<target>]` | Find links through pull or merge requests, or comment on one |
| `purge <session>` | Delete a session’s content here and on remotes |
| `scrub <session>` | Redact a session again here and on remotes |
| `uninstall` | Remove the hooks from this repository |
| `hook <name> [<arg>...]` | Record an event from Git or an agent |
| `drain` | Process events in the background for the hooks |
| `help [<command>]` | Explain a command |

`git register help <command>` prints the options of a command. `git register --help` opens the installed manual page through Git. Use `git register -h` for built-in help or `git register help --all` for the full list.

You name a session by its key or by a unique prefix of at least 8 digits of its session ID. A commit is any name that Git knows, such as `HEAD~1`.

`skills` prints text only. For scripts and agents, queries such as `show` and `sessions` have `--json`. [FORMATS.md](docs/spec/FORMATS.md) describes the documents. See the [pipeline examples](docs/ci/) for policy checks and comments.

## How it works

**The store.** Everything is in `register/` inside the Git directory. The records are in a bare Git repository of their own there, `store.git`. Linked worktrees share it. Your branches, index and working tree stay untouched. Gitregister can install hooks, write local settings and add an optional trailer to a commit message.

**The ledger.** Links and the list of sessions are small records in a ledger that only grows. `unlink` adds a record that withdraws a link. `show --all` still shows both. `verify` checks structure, history and local transcript content. It checks published signatures when required and says what it skipped. Use `verify --full` to include previously checked history.

**Hooks and the background process.** A hook writes a small note and returns. The `drain` command does the work afterwards, in the background. `show`, `sessions` and `transcript` try to process queued events before answering. If work is still waiting, the results can be incomplete.

**Sharing by consent.** Each remote starts at `none`. Review its fetch and push URLs first. `git register share origin ledger` gives permission to send eligible links and session metadata to `origin`. The `all` level also allows redacted transcripts. The choice applies to the remote, so check which sessions qualify before you sync.

Push your commits first. `git register sync origin --dry-run` contacts the remote and previews what would go under `refs/register/`. `git register sync origin` exchanges the records. Links follow published commits. A session that spans repositories or still has unpublished work can be held back. See [Sharing](docs/user/sharing.md) before overriding that protection with `allow`.

In another clone, `git register fetch origin` gets the ledger without publishing. Use `git register transcript <session> --fetch` to request a missing transcript. Gitregister checks the bytes against the ledger and keeps this copy separate from the ones it can send on.

These are some of the [settings](docs/user/reference.md) you can set with `git config`.

| Key | Meaning |
|---|---|
| `register.exclude` | Sessions that changed a matching file are not recorded. Can be given more than once |
| `register.redact.literal` | A text that is always replaced. Can be given more than once |
| `register.redact.env` | Redact an environment variable’s value if available and valid. Check `doctor` for skipped values |
| `register.maxTranscriptBytes` | A larger transcript is refused, never cut. The default is 128 MiB |
| `register.trailer` | If true, a commit message that an agent gives on the command line gets an `Agent-Session` trailer. The default is false |
| `register.sign` | Sign published ledger commits. Defaults to `commit.gpgsign` |
| `register.<remote>.auto` | Request a background sync after a push. Off by default |

The details are in [ARCHITECTURE.md](docs/spec/ARCHITECTURE.md), and the reasons in [DECISIONS.md](docs/spec/DECISIONS.md).

## Privacy

**What leaves your machine.** Recording is local. Anyone with access to the shared refs can read what you send. Even the ledger alone includes identifiers, times and link evidence. Check the actual audience of the remote before sharing. If you turn on `register.trailer`, the session key goes wherever the commit goes.

**Forge commands.** `forge sync` asks GitHub or GitLab about commits and requests. `forge comment` can post session identifiers, model names and link details without posting transcript text. Even a session held back here can appear by ID. Preview with `git register forge comment <number> --dry-run`. The preview contacts the host.

**Local viewer.** Use the `127.0.0.1` address exactly as `serve` prints it. Anyone who can reach the viewer and has that address can read the records while it runs. Stop it with Ctrl-C.

**Redaction.** Every transcript is redacted before it is stored, on your own machine too. Each secret that is found is replaced by a marker of the form `[REDACTED:<kind>]`. The program looks for the tokens of common services, private key blocks, `Authorization` values, passwords in URLs, and values assigned to names like `API_KEY` or `PASSWORD`. The full list is in [DETECTORS.md](docs/spec/DETECTORS.md).

**Limits of redaction.** Treat a stored transcript as sensitive. The detectors can miss passwords in prose or cookies, a flag and its value in separate JSON elements, numbers, values that look like variables, short unquoted values and part of a password containing punctuation.

It can also replace harmless source code that looks like an assignment to a secret name.

The stored transcripts are not encrypted. Whoever can read your `.git` directory can read them.

**Control.** `git register pause` stops the hooks and `git register resume` starts them again. An active capture can finish. Manual imports and links still work. `register.exclude` keeps out sessions that changed certain files. It cannot recognise an excluded file that was changed through a second hard link, or through a symbolic link that was changed afterwards.

`git register private <session>` keeps new links and transcript content for that session out of future shares from this clone. Setting a remote to `none` stops new shares there. Neither choice cancels an ongoing push or recalls existing copies. Withdrawals and deletion requests can still travel.

**Deletion.** Preview `git register purge <session> --dry-run` before removing content here and on remotes. A permanent deletion record remains in the ledger. Check `status` for unfinished work. Use `scrub` to apply new redaction rules instead. It can remove old copies even where sharing is off. Only remotes allowed to receive transcripts get replacements.

`git register uninstall --delete-data` removes this clone’s register. None of these commands can erase the agent’s own files, old comments, independent copies or backups. Rotate exposed credentials immediately and read the [deletion limits](docs/user/deleting.md).

## Roadmap

The foundations are complete. The remaining milestones still need their closing checks. Release work includes performance measurements on a quiet machine, platform and live host trials, and a decision on licensing and publication. See the [completion checklist](docs/plan/COMPLETION.md) and [roadmap](docs/plan/ROADMAP.md).

## Working on it

Start with [AGENTS.md](AGENTS.md) for the layout, tools and rules.

- The program is written in Rust and uses no third-party crates.
- `nix develop` gives you every tool at a pinned version.
- `scripts/gate fast` is the check to run before you hand in a change. `scripts/gate full` adds the end-to-end tests, model checking and mutation testing.
- [PRODUCT.md](docs/spec/PRODUCT.md) says what the program must do and what it is not meant to do. [STATUS.md](docs/plan/STATUS.md) says what is accepted.
- [docs/research/](docs/research/gitlab-gitregister.md) describes GitLab's GitRegister, the service that this project is an independent take on.
