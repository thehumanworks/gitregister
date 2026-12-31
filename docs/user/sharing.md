# Share records with a remote

Use this example only with a disposable `origin` that already has the branch from [getting started](getting-started.md). These steps send real records. Treat the destination like a repository containing sensitive material.

**Before sharing**, inspect the transcript and every fetch and push URL. A purge removes a session’s content from participating registers. A scrub replaces or removes affected snapshots. Neither can erase someone else’s independent copy, cached forge data, logs or backups. Rotate any published secret immediately, then [remove the old copies](deleting.md).

```console
$ git register share origin --json | jq -r '.level'
none
$ git register allow my-agent:docs_01
my-agent:docs_01 may be shared when sharing is on, also if it would be held back by itself. 'git register private my-agent:docs_01' takes that back.
$ git register export HEAD~1..HEAD --format agent-trace | jq -r '.vcs.revision'
<id>
$ git register share origin ledger --json | jq -r '.level'
ledger
$ git register sync origin --dry-run --json | jq -r '.isDryRun'
true
```

| Level | What this clone may send |
| --- | --- |
| `none` | No new shares. Previously published data remains. Deletion requests can still travel. |
| `ledger` | Eligible links, withdrawals and session metadata, including identifiers, evidence and times. No transcript text. |
| `all` | The ledger and eligible redacted transcripts. Review tool output, paths and personal data first. |

`share` records permission locally. Run it without a level to inspect the destinations. If a URL changes, review it and grant permission again before syncing. The example explicitly allows one previously private session. This can override protection for a session that also touched another repository or has pending work.

## Exchange records

```console
$ git register sync origin --json | jq -r '.remotes[0].level'
ledger
$ git register fetch origin --json | jq -r '.remotes[0].remote'
origin
$ git register verify --full --json | jq -r '.structure.result'
pass
```

`fetch` reads the remote ledger without publishing. Use `git register transcript my-agent:docs_01 --fetch` in another clone to ask for a missing transcript. The example shared only the ledger, so that remote cannot supply the transcript.

`sync` also publishes according to the agreed level. Only commits reachable on the remote’s branches or tags count as published. For a separate records remote, use `share` with `--commits origin` to select the code remote. Pending unpublished work can hold back an entire session’s transcript. A session that crossed repository boundaries is held back by default.

The sharing level, `private`, `allow` and the view of pending work belong to this clone. A colleague can pass records on to other remotes. Even a second clone of yours may share a transcript that mentions work your first clone has yet to push. A withdrawal still goes to a remote that already has the link, even for a private session. Neither `private` nor changing the level to `none` stops an ongoing push or takes back existing copies.

If a ref changes during transfer, the remote can either serve the commit just advertised or refuse its ID. Gitregister checks what it received before keeping a transcript on demand. Retry after the remote settles. A moved ref can also leave unreachable objects from an ordinary fetch or sync in the local Git store until the next removal. The commands read and publish the checked references. A missing ref alone cannot establish physical erasure.

## Signing and automatic sync

Set `register.sign` to `true` to sign published ledger commits with your Git signing setup. Otherwise the default follows `commit.gpgsign`. Configure trusted signers for verification. Use `git register verify --full --require-signed` to inspect the entire history under that trust policy. A local `register.origin.signedFrom` naming a full ledger commit ID exempts that commit and its ancestors for this remote.

After choosing a level, set `register.origin.auto` to `true` to request
background sync after a push. If you installed hooks with an older
version, rerun `git register init` so the pre-push hook receives Git's
list of updates. A background sync waits for Git and checks that the
code remote shows a proposed branch or tag at its new object ID.

A dry run, a rejected push or an unchanged branch cannot start a sync
on the strength of older commits. If Git only deleted refs, the ref
moved again, the push and fetch addresses differ, or the check failed,
records can still be waiting. A simultaneous push of exactly the same
change counts as an update. Check `git register status` and run
`git register sync origin` when you want to send pending records.
If a pipeline started before the records arrived, rerun the job.

## A replaced ledger

Stop and investigate an unexpected history change with the remote owner. If the new history is intentional, inspect `git register sync origin --accept` before using it. To restore a lost ledger from this clone, first check what this clone is entitled to send. Then use `git register sync origin --restore` only after agreeing on the history with collaborators. A mixed-scope session blocks restoration in a clone whose user has not allowed it. Often only its owner can restore it safely. Check for known deletions before and after restoring.
