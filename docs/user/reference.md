# Command reference

`git register help --all` lists every command. Use `git register help show` for one command. Most queries support `--json`. A session can be named by its key or a unique prefix of at least eight characters of its ID. Prefer the full key in scripts.

## Bundled agent skills

List the available skills without installing anything:

```console
$ git register skills list
gitregister        Recover intent behind a line or commit from local sessions
gitregister-setup  Diagnose capture and preview setup
```

Use `git register skills load <name>` to read a skill before installing it. Installing a skill does not enable capture.

## Exit status

| Status | Meaning |
| --- | --- |
| 0 | The command succeeded or the check passed. |
| 1 | A verdict was negative, such as a failed policy or a redaction finding. Installation and removal can also report incomplete work. |
| 2 | The command could not complete the request. Read standard error or the `error` member of the JSON document. |

Use the status of the command itself in a pipeline. A successful output filter does not prove the check passed. Hooks let the user’s operation finish even if recording failed.

## Configuration in the code repository

Use `git config --local` to keep repository decisions local. Replace `<remote>` with a name such as `origin`. Use `--add` for additional values of a repeatable setting.

| Key | Effect |
| --- | --- |
| `register.<remote>.share` | Outgoing level. Defaults to `none`. Use `git register share` so consent includes the URLs. |
| `register.<remote>.commits` | Remote whose branches and tags determine publication. Defaults to this same remote. |
| `register.<remote>.fetch` | Include this remote in ordinary fetches. Enabled by sharing or an explicit successful fetch. |
| `register.<remote>.auto` | Request background sync after a push. Off by default. |
| `register.<remote>.signedFrom` | Full ID of a ledger commit. Skip that commit and its ancestors when checking signatures for this remote. |
| `register.sign` | Sign published ledger commits. Defaults to `commit.gpgsign`. |
| `register.trailer` | Request an `Agent-Session` trailer. Off by default. |
| `register.check.agent` | Additional agent email address for the linked policy. Repeatable. |
| `register.maxTranscriptBytes` | Default 134217728 bytes. Allowed range 1 to 267386880. Oversize files are refused. |
| `register.redact.literal` | Extra literal to remove. Repeatable. Stored in Git configuration. |
| `register.redact.env` | Environment variable whose value to remove. Repeatable. |
| `register.exclude` | Pathspec for sessions to exclude. Repeatable. |
| `register.strict` | Treat scan read errors as failures. Hooks still let commits proceed. Policy checks already fail closed. |
| `register.forge` | Choose `github`, `gitlab` or `none` instead of automatic detection. |
| `register.<remote>.forge` | Override the forge for one remote. |

## Environment

- `PATH` locates Git, both command names, credential helpers, signing programs, and optional tools such as `zstd`. `HOME` supplies default user configuration. `TMPDIR` selects the temporary directory. `NO_COLOR` and `TERM` affect terminal output.
- `CLAUDE_CONFIG_DIR` and `CODEX_HOME` select agent directories. The agent can supply markers including `CLAUDECODE`, `CLAUDE_CODE_SESSION_ID` or `CODEX_THREAD_ID`. Do not set these manually to claim a link.
- Keep any variables named in `register.redact.env` available to the processes that capture and scrub sessions.
- Forge operations prefer `gh` or `glab`. The `curl` fallback uses `GH_TOKEN` or `GITHUB_TOKEN` on GitHub and `GH_ENTERPRISE_TOKEN` or `GITHUB_ENTERPRISE_TOKEN` for an enterprise host. `GITHUB_SERVER_URL` constrains where a workflow token can go. On GitLab use `GITLAB_TOKEN`. A `CI_JOB_TOKEN` is insufficient. Supply tokens through the job’s secret mechanism.
- A job can identify its request through `GITHUB_REF` and `GITHUB_REPOSITORY` or `CI_MERGE_REQUEST_IID`, `CI_MERGE_REQUEST_PROJECT_PATH`, `CI_SERVER_HOST` and `CI_SERVER_PORT`. See the [pipeline examples](../ci/).
- `GITREGISTER_REV` is build metadata. Setting it after installation cannot change the reported revision. `GITREGISTER_OWN_GIT` is an internal guard against recursive hooks. Leave it unset.

## Files

The root is `register/` under the common Git directory. In a normal checkout this is `.git/register/`. Linked worktrees share it.

| Path | Purpose |
| --- | --- |
| `store.git/` | Private bare Git repository containing ledger and session refs. |
| `events/` | Events queued by hooks. |
| `lock` | Advisory lock for changes to the store. |
| `log`, `log.1` | Recent failures and the previous log. |
| `signing/` | Temporary state while a writer waits for a signature. |
| `state/sessions/`, `state/facts/` | What hooks reported and the evidence used to link sessions. |
| `state/captured/` | Source path and capture information. |
| `state/sharing/` | Per-session decisions made by `private` and `allow`. |
| `state/remotes/<remote>/` | Last trusted ledger head, consented destinations and the last remote error. |
| `state/purging/` | Outstanding deletion and scrub work. |
| `state/drafts/` | Empty markers for interrupted writes, so a later purge or scrub can finish cleanup. |
| `state/tried`, `state/packed` | Retry counts and packing state. |
| `state/index/`, `state/verified` | Lookup data and the last successful verification. |
| `state/paused`, `state/since` | Capture pause and the default start time of a scan. |

## Hook entry points and removal

Git and agents invoke `hook`. It records events for `drain` to process in the background. Use `status` and `repair` for diagnostics.

```console
$ git register hook -h | head -n 1
Usage: git register hook <name> [<arg>...]
$ git register drain
$ git register uninstall -h | head -n 1
Usage: git register uninstall [<options>]
```

`git register uninstall` removes the repository integration. Agent settings shared with other repositories stay unless you ask for `--agents`. The register stays unless you ask for `--delete-data`. Deleting local data cannot recall published copies.
