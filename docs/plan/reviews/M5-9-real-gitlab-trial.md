# Trial: `forge sync` against a real GitLab project

Date: 2026-12-26. By: the architect, with the owner's approval of that day (a private scratch project under the owner's account, made for this and deleted after the trial of `forge comment`). Binary: M5-9 round 2 (`.work/audit-m59`, scratch commit `b973abf`; not on `dev`). Git 2.56.1, `glab` 1.140.0 with the owner's login (through a wrapper that gives only `glab` the real home; gitregister ran with a scratch home). Scripts and logs: `.work/_architect/forge-trial/` (`trial1.py`, `trial1b.py`, `trial1.log`, `trial2.log`, `facts.json`). Made-up data only; no transcript and no ledger was pushed; the `curl` way (a token in the environment) was not tried, because the architect does not handle tokens.

## What was set up

The demo repository (two made-up sessions), pushed to `gitlab.com/nothumanlab/gitregister-forge-trial` (private). Four merge requests, each commit of a branch linked to a session by `gitregister link` before the push:

| Request | Commits | Merged how | What GitLab says of it afterwards |
|---|---|---|---|
| 1 | 2 | merge commit | `merge_commit_sha` set, `squash_commit_sha` null |
| 2 | 2 | squash (project method `merge`) | both set: a squash commit and a merge commit above it |
| 3 | 2 | project method `ff`; rebased by GitLab (`PUT …/rebase`), then fast-forwarded | `sha` is the rebased head, `merge_commit_sha` null, `squash_commit_sha` null |
| 4 | 1 | fast-forward, no rebase needed | `sha` the commit itself, both others null |

And one commit that was never pushed.

## What `forge sync` did

`forge sync --remote gitlab --dry-run <start>..main`, then without `--dry-run`, then again, then `--json`; `show`, `resolve`, `verify`, `log`. Every status 0.

- Request 1: the merge commit got a `derived` link for each of the two sessions, each from its own commit, evidence `forge:gitlab:1`. `show` prints "copied from … through merge request 1 on GitLab".
- Request 2: the squash commit and the merge commit above it each got both sessions, evidence `forge:gitlab:2`.
- Requests 3 and 4: nothing recorded, as specified. The commit of request 4 is the linked commit itself ("has a link already"). The two rebased commits of request 3 are "commits of a merged request that names another commit as its own"; the text names `resolve`, and `resolve <range>` then offers each its origin as a candidate by an equal patch (not written without `--accept-candidates`).
- The commit that was not pushed: "1 commit is not on gitlab.com. Push first, then ask again." No error.
- The dry run wrote no link of a request and said so. The second real run wrote nothing ("6 commits have a link already"). `verify` passes (26 records, 15 ledger commits).

## Facts about GitLab and `glab` seen here

- `glab api --include` prints a first line `HTTP/2.0 <status> <words>` for a success and for a refusal, and ends with 1 for a 404 (its own message goes to standard error). So the worry of the round 2 report (a `glab` that prints no status line) did not come true with this version.
- `GET /user` with a personal login: `id`, `username`, `bot` (false).
- Notes of a merge request: the default order is `created_at` descending, 20 a page; the headers `X-Total`, `X-Total-Pages`, `X-Page`, `X-Next-Page` and `Link` are there. **A system note ("mentioned in commit …") has the same `author.id` as the account that merged**, with `system` true: the rule of D69 that a system note is never ours is needed.
- A note created with `\r\n` line ends, spaces at the end of a line and two line feeds at the end came back with `\n` line ends, **the spaces at the end of the line kept**, and no line feed at the end. Create answers 201 with the note (`id`, `author.id`, `system` false); replace 200; delete 204 with an empty body; a second delete and a replace of a deleted note 404. The two hidden lines came back unchanged. (One test note on request 1, created, replaced and deleted by the trial.)

## Not covered

- GitHub; a GitLab of one's own; `curl` with `GITLAB_TOKEN`; a project access token (whether it may ask `GET /user`, D69); a pipeline; a request with more commits than a page; a request from a fork; the round 3 changes (to be run again with the binary that lands).
- `forge comment` (not built yet); the scratch project is kept, private, until its trial, and deleted then.

## What follows

- For a request that GitLab rebased, the forge knows more than `forge sync` uses: the request's versions (`GET …/merge_requests/:iid/versions`) name the heads it had before the rebase. With the equal patch that would be evidence, not a candidate. M7-5 item 66.
