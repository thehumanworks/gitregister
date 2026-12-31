# gitregister

gitregister records the sessions of AI coding agents (prompts, tool calls and responses) and links them to the Git commits they worked on.
`git log` tells you what changed; `git register` tells you which agent session worked on it, and on what evidence.
The records stay in a private store inside your `.git` directory: there is no server and no account.

## Status

gitregister is in development and has no release yet.

- **Works today, on one machine:** recording Claude Code and Codex sessions through hooks, importing transcript files, linking sessions to commits, looking at them, checking and repairing the store.
- **Does not exist yet:** sharing records with other people, deleting a single session, and finding sessions that the hooks missed. See [Roadmap](#roadmap).
- **Tried on:** macOS with Git 2.56. Linux is a target and has not been tried. Git 2.34 is the oldest version the program accepts, but the program as a whole has not been tried with old versions. Windows is not supported.
- **Tried with:** recorded and simulated agent sessions. A live run of each agent, from its first prompt to a linked commit, is still to be done.

Known gaps in recording:

- When you amend or rebase, the links of the old commits are not copied to the new ones.
- A commit waits up to a day for the transcript of its session. If the transcript comes later, the link can be missing. You can add it with `git register link`.
- A commit that you make in the same second as a Git commit of a session can be linked to that session as `agent`. You can withdraw the link with `git register unlink`.
- Compressed Codex files are not read. The hooks record a Codex session that is spread over several files as one, but `import` takes only the file you name.

## What it does

- **Capture.** After `git register init`, hooks note when an agent session starts, stops or ends and when you commit. A background process then reads the transcript, replaces the secrets it finds, and stores the result. A sub-agent's transcript is recorded as a session of its own.
- **Link.** A commit is linked to a session only on evidence, and each link says what that evidence is:
  - `agent`: the commit came out of a command that the session ran. The sign is a marker in the committing process, or a Git command of the session at that moment.
  - `assisted`: the session edited files of the commit. This does not say who wrote the commit.
  - `manual`: a person made the link with `git register link`.
- **Look.** You can ask for the sessions of a commit or a range, list all sessions, and print one as text, Markdown, JSON or an HTML page.
- **Share.** Not built yet. Nothing you record leaves your machine through gitregister today.
- **Delete.** You can delete the whole register of a repository. Deleting one session is not built yet.

Hooks are made not to get in your way: they print nothing, and they never make a commit or a push fail.

## Try it

You need [Nix](https://nixos.org) with flakes enabled, and Git. In a clone of this repository:

```sh
nix build
export PATH="$PWD/result/bin:$PATH"
```

The build also runs the tests. The result has the program under two names, so you can type `gitregister` or `git register`.

`git register skills` lists two built-in guides for agents. You can read them without a repository or an installed skill.

- `git register skills load` prints the default guide, `gitregister`. It shows how to find out why a line changed.
- `git register skills load gitregister-setup` prints the guide to checking capture and previewing setup.

`git register skills install [<name>]` installs one guide for Codex at `~/.agents/skills/<name>/SKILL.md`. Add `--agent claude-code` for Claude Code. The installer never overwrites a file. If it differs, move it aside and try again. To remove a skill, delete its `SKILL.md` by hand.

Then go to a repository in which you use an agent:

```sh
git register init --dry-run    # says what would change, and changes nothing
git register init              # creates the store and installs the hooks
git register doctor            # checks the installation
```

`init` keeps the hooks you have. It also adds hooks to Claude Code's `settings.json` and Codex's `hooks.json` in your home directory, if it finds those agents. These files serve all your repositories; in a repository without a register the hooks do nothing. Use `--no-agents` to leave them alone. Codex runs the hooks only after you have reviewed them with `/hooks` in Codex.

Work with your agent and commit as usual. Then look:

```sh
git register status            # what is recorded, what waits, what failed
git register show HEAD         # the sessions of the last commit, and why they are linked
git register sessions          # all recorded sessions, the newest first
```

`sessions` prints the key of each session, such as `claude-code:<id>`. With it you can read the whole session:

```sh
git register transcript <session>
git register transcript <session> --format html > session.html
```

You can also record a transcript file yourself, and check first what would be redacted:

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
| `link <commit> <session>` | Say that a session worked on a commit |
| `show <commit>...` | Show the sessions of a commit and why |
| `sessions [<range>]` | List the recorded sessions |
| `transcript <session>` | Print a session |
| `unlink <commit> <session>` | Withdraw the link between a session and a commit |
| `status` | Show what is recorded, what waits and what failed |
| `doctor` | Check the installation and the register |
| `verify` | Check that what is recorded can be believed |
| `repair` | Put the register in order after an interruption |
| `redact --check <file>` | Report the secrets in a file, without showing them |
| `pause` | Stop recording in this repository |
| `resume` | Record again after `pause` |
| `private <session>` | Never share a session |
| `allow <session>` | Share a session that is held back |
| `uninstall` | Remove the hooks from this repository |
| `hook <name>` | What Git and the agents call; not for people |
| `drain` | Record what waits; the hooks start it themselves |
| `help [<command>]` | Explain a command |

`git register help <command>` prints the options of a command. `git register --help` does not work yet, because Git looks for a manual page; use `git register -h` or `gitregister --help`.

You name a session by its key or by at least 8 digits of its session ID. A commit is any name that Git knows, such as `HEAD~1`.

Many commands support `--json` for scripts and agents. `skills` prints text only. The JSON documents are described in [FORMATS.md](docs/spec/FORMATS.md).

`private` and `allow` note your choice now. They take effect when sharing exists.

`import` reads session files of Claude Code and Codex, and a documented generic format of JSON lines that you can write for other agents ([FORMATS.md](docs/spec/FORMATS.md), section 5.1).

## How it works

**The store.** Everything is in `register/` inside the Git directory. The records are in a bare Git repository of their own there, `store.git`. Linked worktrees share it. Your branches, your index and your working tree are not touched, and an ordinary `git push` or `git fetch` does not see the store. Two things can change in your repository: `init` may write hooks or hook settings, and a commit message gets a trailer if you ask for it (`register.trailer`, below).

**The ledger.** Links and the list of sessions are small records in a ledger that only grows. `unlink` does not remove a link; it adds a record that withdraws it, and `show --all` still shows both. `verify` checks that each record is valid, that no record was changed or removed, and that each stored transcript is the one that was recorded. It says what it did not check.

**Hooks and the background process.** A hook writes a small note and returns. The `drain` command does the work afterwards, in the background. `show`, `sessions` and `transcript` first record what still waits, so their answers are current.

**Sharing by consent.** The design is that nothing is sent to a remote until you allow it for that remote. The part that sends is not built yet.

You set these with `git config`:

| Key | Meaning |
|---|---|
| `register.exclude` | Sessions that changed a matching file are not recorded. Can be given more than once |
| `register.redact.literal` | A text that is always replaced. Can be given more than once |
| `register.redact.env` | The name of an environment variable whose value is always replaced. Can be given more than once |
| `register.maxTranscriptBytes` | A larger transcript is refused, never cut. The default is 128 MiB |
| `register.trailer` | If true, a commit message that an agent gives on the command line gets an `Agent-Session` trailer. The default is false |

The details are in [ARCHITECTURE.md](docs/spec/ARCHITECTURE.md), and the reasons in [DECISIONS.md](docs/spec/DECISIONS.md).

## Privacy

**What leaves your machine.** Nothing. No command that exists today uses the network. If you turn on `register.trailer`, the session's key is part of the commit message and goes where the commit goes.

**Redaction.** Every transcript is redacted before it is stored, on your own machine too. Each secret that is found is replaced by a marker such as `[REDACTED:github-token]`. The program looks for the tokens of common services, private key blocks, `Authorization` values, passwords in URLs, and values assigned to names like `API_KEY` or `PASSWORD`. The full list is in [DETECTORS.md](docs/spec/DETECTORS.md).

**Limits of redaction.** It finds shapes and names, not meaning. Treat a stored transcript as sensitive. Among other things it does not find:

- a password in a sentence, such as "the password is hunter2";
- `curl -u user:pass`, or the value of a cookie;
- a flag and its password as two separate elements of a JSON list, or a number under a secret name;
- a value that looks like a variable, such as `$name`;
- short values without quotes after a colon, such as `password: admin`;
- the rest of an unquoted password after a character such as `;`, `,` or `&` in the middle of a line.

It can also replace harmless source code that looks like an assignment to a secret name.

The stored transcripts are not encrypted. Whoever can read your `.git` directory can read them.

**Control.** `git register pause` stops recording in a repository and `git register resume` starts it again. `register.exclude` keeps out sessions that changed certain files. It cannot recognise an excluded file that was changed through a second hard link, or through a symbolic link that was changed afterwards.

**Deletion.** `git register uninstall --delete-data` deletes all recorded sessions and links of a repository for good. It does not touch the agent's own session files, and it cannot reach copies of your `.git` directory, such as backups.

## Roadmap

This is designed and not available yet. Names and details can change.

| Milestone | State | Content |
|---|---|---|
| M0 | done | The workspace, the Nix build and the checks |
| M1, data contracts | in work | The record formats, the ledger and redaction. The parts are built; the closing review is open |
| M2, local product | in work | The commands above. Faster reading is still in work |
| M3, capture | in work | Still to come: links that follow an amend or a rebase, `git register scan` for sessions that the hooks missed, compressed Codex files, a trial with live agents |
| M4, sharing | in work | See below |
| M5, reading history | planned | `git register log` and `git register blame`, links for squashed commits, a policy check for CI, comments on pull and merge requests |
| M6, viewer | planned | A local web viewer, and readers for more agents |
| M7, release | planned | Linux and older Git versions, live tests with GitHub and GitLab, manual pages, release files |

The plan for sharing (M4):

- `git register share <remote>` lets you choose what a remote may receive: nothing, the ledger, or the ledger and the redacted transcripts. The default is nothing.
- `git register sync` exchanges records with the remotes you allowed, as Git objects under `refs/register/`. Only records about commits that are published there are sent. With `--dry-run` it lists what would be sent.
- `git register fetch` gets the ledger of a remote without sending anything.
- `git register purge <session>` deletes one session here and on the remotes it was shared to. `git register scrub <session>` redacts a stored session again.
- A session that also worked outside the repository is held back until you allow it.

Neither `purge` nor `scrub` will be able to remove copies that other people, a Git host or a backup already have.

The full order is in [ROADMAP.md](docs/plan/ROADMAP.md).

## Working on it

Start with [AGENTS.md](AGENTS.md). It is written for coding agents and is as useful for people: the layout, the tools and the rules.

- The program is written in Rust and uses no third-party crates.
- `nix develop` gives you every tool at a pinned version.
- `scripts/gate fast` is the check to run before you hand in a change. `scripts/gate full` adds the end-to-end tests, model checking and mutation testing.
- [PRODUCT.md](docs/spec/PRODUCT.md) says what the program must do and what it is not meant to do. [STATUS.md](docs/plan/STATUS.md) says what is accepted.
- [docs/research/](docs/research/gitlab-gitregister.md) describes GitLab's GitRegister, the service that this project is an independent take on.
