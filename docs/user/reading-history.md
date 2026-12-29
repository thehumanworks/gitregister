# Read the history of a change

These examples use the repository and manual link from [getting started](getting-started.md). Here `<id>` stands for the full ID of its second commit.

```console
$ git register log -n 1 --json | jq -r '.commits[0].id'
<id>
$ git register blame readme.txt --json | jq -r '.path'
readme.txt
$ git register why readme.txt:2 --json | jq -r '.result'
unavailable
$ git register stats HEAD~1..HEAD --json | jq -r '.commits.linked'
1
$ git register export HEAD~1..HEAD --format agent-trace | jq -r '.vcs.revision'
<id>
```

Use `git register log --agent-only` to narrow a long history. Inspect a commit with `git register show HEAD`. The link kind tells you what was observed. An agent marker or a matching commit command can link a session as `agent`. File edits can link it as `assisted`. Rewrites and derived commits can inherit links.

A replacement ref or an entry in `.git/info/grafts` can make ordinary Git show a different parent for a commit. Gitregister follows the original history so that the same commit has the same parents in another clone. It includes changes to submodule commits even if your Git configuration hides them.

`blame` associates each line with its commit and sessions. `why` looks for the tool call and prompt behind a line. The example has a prompt but no recorded edit, so the line has no explanation. Treat a candidate as a lead. A shared commit or a matching file is insufficient to prove authorship.

`exact` means a writing call contains the text. A tool can include the old text as well as the new, put the contents of a moved file under the old name, or include a shorter line inside a longer one. Check the patch before relying on the match. When a line and its neighbours give too little text, `why` can stop before opening the transcript. That answer tells you nothing about the condition of the transcript.

To distinguish similar paths, `why` checks the tree of the blamed commit and the tree where the search began. Both can miss an identically named file committed and removed before the blamed commit. During a merge the starting tree for a working copy is `HEAD`. To check the other side, run `git register why MERGE_HEAD path/to/file:12` with the path and line from that side.

`stats` counts commits, including those with only a named session. The Agent Trace export emits one JSON record per linked commit. It includes identifiers and line ranges. Review that metadata before sending it elsewhere.

## Repair a missing link

```console
$ git register resolve HEAD --json | jq -r '.isWritten'
false
$ git register check --policy linked --policy transcripts HEAD~1..HEAD --json | jq -r '.result'
holds
```

Inspect `resolve` before adding `--write`. It can record sessions named by a commit. An equal patch alone gives a candidate. Add `--accept-candidates` with `--write` only if every proposed match is appropriate. After a squash, `git register resolve HEAD --from main..topic --write` states which range contributed the sessions.

`check` reads all commits in a range. A single revision includes its history. Use `HEAD^!` to check only the tip. A pipeline first runs `git register fetch origin` to get a ledger.

- `linked` checks marks in messages and known agent addresses. It cannot spot an unmarked agent commit or prove who wrote the changes.
- `transcripts` verifies each current snapshot of each linked session. It cannot establish what the agent actually did. Add `--fetch` to look for missing content on enabled remotes.
- `signed` asks Git to check the signatures on published ledger histories held here. Keys and local trust matter. A signature cannot validate the truth of a record or cover unpublished links.

A violation gives status 1. An incomplete check with no violation gives 2. Only a complete passing check gives 0.

## Pull requests and merge requests

```console
$ git register forge -h | head -n 1
Usage: git register forge <what> [<target>] [<options>]
```

Use `git register forge sync main..HEAD --dry-run` to look for commits produced by a merged request. Even a dry run can ask the forge. Fetch collaborators’ links first. Review `git register forge comment 42 --dry-run` before omitting `--dry-run` to publish a comment. The comment can disclose session identifiers and commit associations. See the [GitHub](../ci/github-actions.yml) and [GitLab](../ci/gitlab-ci.yml) examples for job permissions and serialization.

Making a session private does not edit earlier comments. Update the comment on **each** affected pull or merge request separately. Use its number in the preview, inspect the proposed changes and then run the command for that request. Gitregister has no list of all the requests that mention a session.

## Read locally in a browser

```console
$ git register serve -h | head -n 1
Usage: git register serve [<options>]
```

Run `git register serve` and open the printed address with `127.0.0.1`. The address includes a key. Anyone who obtains it and can reach that listener can read the sessions. Keep it out of logs and screenshots. Stop the command when you finish.
