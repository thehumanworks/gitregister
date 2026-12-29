# Read the history of a change

These examples use the repository and manual link from [getting started](getting-started.md). Here `<id>` stands for the full ID of its second commit.

```console
$ git register log -n 1 --json | jq -r '.commits[0].id'
<id>
$ git register blame readme.txt --json | jq -r '.path'
readme.txt
$ git register why readme.txt:2 --json | jq -r '.result'
candidate
$ git register stats HEAD~1..HEAD --json | jq -r '.commits.linked'
1
$ git register export HEAD~1..HEAD --format agent-trace | jq -r '.vcs.revision'
```

Use `git register log --agent-only` to narrow a long history. Inspect a commit with `git register show HEAD`. The link kind tells you what was observed. An agent marker or a matching commit command can link a session as `agent`. File edits can link it as `assisted`. Rewrites and derived commits can inherit links.

A replacement ref or an entry in `.git/info/grafts` can make ordinary Git show a different parent for a commit. Gitregister follows the original history so that the same commit has the same parents in another clone. It includes changes to submodule commits even if your Git configuration hides them.

Large commit messages can make Git itself use substantial memory while resolving a range. A measurement that includes child processes can report Git's peak. For example, with 40 commits whose first paragraphs were 4 MB each, Git 2.56.1 used about 212 MB to resolve `HEAD~39..HEAD`. Gitregister used about 14 MB in the [same trial](../plan/tasks/M7-5-hardening.md) (item 105).

`blame` associates each line with its commit and sessions. `why` looks for the tool call and prompt behind a line. Here, the only line from the second commit is `two`. It is too short to establish an exact match. The linked session is a candidate, and its transcript contains a prompt but no recorded edit. Treat a candidate as a lead. A shared commit or a matching file is insufficient to prove authorship.

`exact` means a writing call contains the text. A tool can include the old text as well as the new, put the contents of a moved file under the old name, or include a shorter line inside a longer one. Check the patch before relying on the match. When a line and its neighbours give too little text, `why` can stop before opening the transcript. That answer tells you nothing about the condition of the transcript.

To distinguish similar paths, `why` checks the tree of the blamed commit and the tree where the search began. Both can miss an identically named file committed and removed before the blamed commit. During a merge the starting tree for a working copy is `HEAD`. To check the other side, run `git register why MERGE_HEAD path/to/file:12` with the path and line from that side.

`stats` counts commits, including those with only a named session. The last command prints no revision. [The previous step](what-is-recorded.md) marked the only session private, so Gitregister reports the omission on standard error and leaves it out of the export. [Sharing](sharing.md) shows the same command after explicit consent. Agent Trace records include identifiers and line ranges. Review that metadata before sending it elsewhere.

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

Fetch collaborators’ links first. Run `git register forge sync main..HEAD --dry-run` to preview links through merged requests. A dry run asks the same questions of the forge as a write. Both handle waiting hook events first, which can record local links. A dry run adds no request links.

The command skips commits that already have a link. It derives links from the request’s recorded commits when the forge identifies a merge or squash. It reports missing or incomplete evidence and leaves withdrawn pairs alone. For a rebase it can attribute the last commit from the last commit of the request. Check the others with `git register resolve`.

For a private host use `git config --local register.origin.forge gitlab` or `github` with the right remote and product. A remote-specific setting wins over `register.forge`. Within a key the repository setting comes last and can override a user-level `none`. Only repository settings can select a product. Check the destination before giving a client access to that host.

### What a comment shares

Preview with `git register forge comment 42 --dry-run`. This reads the request and comments. Omitting `--dry-run` can create or replace the posting account’s comment and delete duplicates. The account needs permission to read, write and delete its comments. A missing permission can look like a missing comment. See the [GitHub](../ci/github-actions.yml) and [GitLab](../ci/gitlab-ci.yml) examples for job permissions and how to run one job at a time per request.

The preview shows exactly what would be posted.

- Each row names a commit and the sessions associated with it. The comment distinguishes a recorded link from a session mentioned only in a commit message.
- A session can show its provider, model, session and capture identifiers, link kind and time, capture state and commands to inspect it. A session held back here can still show its identifier under a commit. Titles, prompts and transcript text stay out.
- Hidden lines identify the comment and carry the format, fingerprints of the commit list and text, and a record count. Records of a newer format can inflate that count even for a held session. A clone with a lower count may leave the comment alone. Update Gitregister before retrying.

Making a session private does not edit earlier comments. Run the preview and then the update from that clone for **each affected request**. Gitregister has no list of all of them. The update removes details it can establish were local to this clone. Previously shared details can stay. Check any comment IDs reported and delete the affected comments on the forge if necessary. Earlier versions may remain in edit history or copies.

Another clone with the session can still post the provider and model. Even under one account, two clones with different private marks can leave the last writer’s text. Agree on one posting clone before turning on a pipeline.

## Read locally in a browser

```console
$ git register serve -h | head -n 1
Usage: git register serve [<options>]
```

Run `git register serve` and open the printed address with `127.0.0.1`. The address includes a key. Anyone who obtains it and can reach that listener can read the sessions. Keep it out of logs and screenshots. Stop the command when you finish.
