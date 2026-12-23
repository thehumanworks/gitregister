# M3-6-install: `init` installs the hooks, `uninstall` removes them; `pause`, `resume`, `private`, `allow`

Milestone: M3    Agent: implementer    Depends on: M3-4-events-hooks (both parts; the `hook` command must exist), M2-5b-queries (how a command names a session).

**Two parts.** Part a is pure and depends on nothing open: sections 1 and 2 (the texts and the edits, as functions of strings). It can run first, in a copy of its own. Part b is the commands.

## Goal

After `git register init` in a repository, a commit, a rewrite, a push and the stop of an agent's turn each leave an event, whatever hooks the repository already has, and none of the user's files has a byte changed that `init` did not have to change. After `git register uninstall` the repository's hook files and configuration are as they were.

## Requirements

REQ-INST-001, REQ-INST-002, REQ-INST-004, REQ-PRIV-004 (the parts `pause`, `resume`, `private`, `allow`), REQ-INST-003 (the new checks of `doctor`). ARCHITECTURE §5.9 (all of it is this packet), §7.2 (no write through a symbolic link), §7.5 (output and exit status). DECISIONS D34. `docs/research/agent-hooks.md`.

## Work

### 1. The shell text and the hook files (`core::install::git`, pure)

- One function gives the shell lines for a hook name and the path of the binary: they try that path, then `gitregister` on `PATH`, then do nothing; they print nothing; their status is 0 whatever happens, also under `set -e` and `set -u` and in `sh`, `bash`, `dash`, `zsh` and `ksh`; every name they define begins with `gitregister_`. The path is quoted so that any byte a path can have (spaces, quotes, `$`, a line feed is refused) is safe.
- The same lines as a value for `hook.gitregister-<name>.command`, where Git appends the hook's arguments.
- For `post-rewrite` in a hook file: the lines read standard input, give it to `gitregister`, and give the rest of the script the same bytes. For the other three, `gitregister` gets an empty input and the script's input is untouched.
- Hook file edits as functions from the file's bytes (or none) to a result: *write these bytes*, *unchanged*, or *cannot*, with a reason of a closed set (not a shell script, no line end after the first line, markers damaged: one without the other, or twice). Adding to a file that has our markers replaces what is between them. Removing gives the bytes without the markers and what is between them, and says *delete the file* when only a first line that `init` wrote is left.
- Which of the three ways applies, as a function of what the shell found (is `core.hooksPath` set, what each of the four files is, does Git run configured hooks, what the user asked for with `--hooks` and `--shared-hooks`).

### 2. The agents' files (`core::install::agent`, pure)

- A function from the bytes of a hooks file (Claude Code's `settings.json`, where the hooks are under the key `hooks`; Codex's `hooks.json`: read `docs/research/agent-hooks.md` for its shape and say in the report what you took as its top level) and a provider to: the new bytes, *unchanged*, or *cannot* with a reason of a closed set. It inserts text and changes no other byte. It needs to know where in the text a value starts and ends; if `core::json` cannot say, add a reader of positions beside it, and do not change what `core::json` accepts.
- The inserted text follows the file's own indentation where that can be seen (the indentation of the first key of the object it is added to), and is valid JSON in any case.
- A function that says whether a handler is ours, for every command text that this and any earlier version writes (today: one).
- The removal: our handlers, then what is empty because of that, as text edits again. Removal after insertion gives the input bytes exactly.

### 3. `init` (cli)

- After the store exists: the Git hooks by §5.9, then the agents' hooks unless `--no-agents`; `--agent <name>` (`claude-code`, `codex`; may be given twice) installs for that agent whether or not its directory exists, and creates the directory then.
- The probe for configured hooks is one Git call. The path of the binary is that of the running program, made absolute; when that is not a regular executable file, `PATH` alone is used.
- Output: one line for each thing done, left as it was, or not possible, with the path; for Codex the sentence about `/hooks`; for the configuration way the sentence about Git clients before 2.54. `--json` has the same as data. `--dry-run` prints the same lines in the words of a plan and changes nothing, the store included.
- Status 0 when everything asked for is in place, 1 when something was not possible (the rest is done), 2 for a refusal that stops everything (`core.hooksPath` without `--shared-hooks` when way 3 would be needed: nothing is installed, the store is still created).
- Files are written beside their place and renamed; a hook file keeps its mode, a new one is executable; an agent's file is read again before the rename and left alone if it changed, with a message to run `init` again.

### 4. `uninstall` (cli)

- Removes the hook lines and files and the configuration keys, of both ways, whatever `init` chose. `--agents` also removes the agents' handlers; without it the output names the files that still have them. `--delete-data` removes `<git common dir>/register` after taking the lock, and says how many sessions and links went. Without it the store, the state and the queue stay, and the output says where they are.
- Safe to run twice, and in a repository where `init` never ran.

### 5. `pause`, `resume`, `private`, `allow` (cli)

- By §5.9. Each says what is now the case, also when nothing changed. `private` and `allow` name the session the way the query commands do and refuse an unknown one with status 1.
- `status` shows *paused* (if it does not yet) and `sessions`/`show` show a session's sharing state when it is not the default: add that only where the output types of M2-5b have a place for it; otherwise say so in the report.

### 6. `doctor` (cli)

The checks of §5.9, each one line with a fix: way and state of each Git hook; `core.hooksPath` set while own files are installed; the binary missing at the recorded path; hooks of an agent that is found but not installed; Codex trust cannot be seen.

## Files

- `crates/core/src/install/` (new), its `mod` line, `crates/core/tests/install/`.
- `crates/cli/src/`: `init`, new `uninstall`, `pause`, `private` modules, `doctor/`, the command table and help; `crates/cli/tests/cli/`.
- `crates/host/src/`: only what is missing for a file outside the repository (read, write beside and rename, mode, is it a symbolic link) and for the user's home and the two environment variables; say what you added. The fake host gets the same.
- Nothing in `docs/spec`, `scripts`, `verification`.

## Acceptance

- **Real Git, real shells.** Tests in a `mktemp -d` repository with the Git of the dev shell, for each of the three ways: a commit, an amend, a rebase of three commits, a push to a bare repository beside it, each leaves the events it should (count and kind), and for `post-rewrite` the pairs are complete.
- **Somebody's hooks keep working.** With an existing hook for each of the four names that writes its arguments, its standard input and a line to a file and exits with a chosen status: after `init` (way 2, and way 3 with shebangs of `sh`, `bash`, `dash` and `zsh` where the dev shell has them; say which it does not have) the hook still gets the same arguments and the same input bytes, and its status still decides (`prepare-commit-msg` and `pre-push` exiting 1 stop the operation; exiting 0 lets it through). The same with `set -eu` as the script's second line.
- **Binary gone.** With the binary removed after `init`: every operation above succeeds and prints nothing from us, in each way.
- **Byte for byte.** `init` then `uninstall` leaves every hook file and `.git/config` with the bytes they had (compare whole files; for `config`, compare `git config --list --local`, and say if Git leaves an empty section behind). `init` twice equals `init` once. A property test for section 1 and one for section 2: for generated files, insertion changes no byte outside the inserted text and removal gives the input back.
- **Edited since.** The user adds lines before and after our markers, and adds a handler of their own to the agent's file, after `init`: `uninstall` (with `--agents`) removes only ours.
- **Agents' files.** With `HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` pointing into a temporary directory (never the real ones): no file, an empty object, a file with other settings and other hooks in three styles of indentation, a file with a byte order mark, with CRLF line ends, not JSON, `hooks` an array, a symbolic link, a read-only file. Each gives the result §5.9 says, and where the file is changed it still parses and every byte outside the insertion is the same.
- **A session hook fires.** A handler as `init` wrote it, run by `sh -c` with the JSON a `Stop` hook gets on standard input, in a repository with a store: one `session` event. In a directory that is no repository, and in a repository without a store: nothing, status 0, no output.
- **Footprint.** After each command the working tree, the index and the refs of the code repository are unchanged, and of its configuration only `hook.gitregister-*`.
- `--dry-run` changes nothing anywhere (compare the directory trees).
- `scripts/gate fast` green; the mutation check on `core::install` with every survivor killed or explained.
- The report: which way your own tests chose in which case; what you saw Git do with configured hooks that the documentation does not say (order, input, failure); every decision where this packet was silent.

## Out of scope

- A real Claude Code or Codex run (M3-8, with the owner's word). Windows. Git before 2.54 as a test target (M7; way 3 is tested by forcing it with `--hooks files`).
- `register.exclude` (already in `core::capture`; the drain reads it). What `private` means for something a remote already has (M4, M6).
- The man pages (M7).
