# Remove a link or a transcript

**Rotate a leaked credential first.** Invalidate it at the issuer and check recent use. Then stop capture and sharing in affected clones while you identify every copy. If the secret also entered ordinary Git history, logs or a posted comment, address each of those separately.

## Correct a link

In the [sample repository](getting-started.md), withdraw the manual link and inspect its history.

```console
$ git register unlink HEAD my-agent:docs_01 --json | jq -r '.result'
withdrawn
$ git register show HEAD --all --json | jq -r '.commits[0].sessions[0].withdrawn'
true
```

The transcript stays. A later observation by a hook cannot bring this link back. An explicit `git register link HEAD my-agent:docs_01` can. A withdrawal can still travel to a remote that has the link even if you make the session private.

## Replace sensitive text

Add a redaction rule in every clone still capturing the session. Review what the local operation would do.

```console
$ git register scrub my-agent:docs_01 --dry-run --json | jq -r '.isDryRun'
true
```

Run `git register scrub my-agent:docs_01` to check each current snapshot again. A clean snapshot stays. A changed one gets a replacement. Missing content can be fetched. A snapshot nobody can supply may be removed. Check the results for each snapshot and rerun the command to finish pending work. Remotes can lose the old copy even where sharing is off. Only destinations allowed to receive transcripts get replacements.

## Remove the entire session’s content

```console
$ git register purge my-agent:docs_01 --dry-run --json | jq -r '.wasKnown'
true
```

The preview contacts no remote. For a real deletion, run `git register purge my-agent:docs_01`. A purge travels with the session ID and time and can affect other people’s clones. It keeps a permanent deletion record, called a tombstone. Even a session key never captured here can be purged. Confirm the key before proceeding.

A client that learns of the purge hides the content, removes its local copy by the next sync and stops uploading it. A purge leaves ledger history, including identifiers. Neither purge nor scrub changes the source file kept by an agent. Copies may survive on other machines, in unpruned Git packs, caches, forge storage and backups. Ask the people who control those copies to remove them.

Check `git register status` for pending deletions. Retry the purge or run `git register sync origin` for each affected remote. An ordinary fetch sends no deletion request. Only use `--give-up origin` if you accept that a remote may keep the content. Removing the remote from Git does not finish the job.

### After upgrading a clone that already received a purge

An older build could report `purged` while keeping the objects from an
interrupted capture. This happened when cleanup had already removed
the only temporary ref for that session. Upgrading cannot reconstruct
that missing ref. If this may have happened, confirm the full session
key and the intended deletion, then repeat `git register purge <session>`
in the affected clone. This orders deletion on the relevant remotes
too. A fetch alone cannot repeat that order.

### When the file system has no locks

A purge can hide a session and remove its refs while some bytes still remain. After stopping all Git and Gitregister activity in **every worktree**, run `git register repair --nothing-running` in the affected clone. Recheck `git register status` and any remaining steps. Never give that assurance while a writer, fetch or garbage collection might still be running.

A new clone can first hear of a purge at the same instant it captures the same session. Without file locking, objects can remain even without a pending-deletion entry. If that overlap was possible, use the same repair procedure. Also check the original logs and copies outside Gitregister.

## Check again after races and recovery

| What can still happen | What to do |
| --- | --- |
| A sync stops after pushing but before recording what it sent. | Check the destination and rerun a sync with permission to update it. Retry any pending purge. |
| A clone read the old ledger and pushed after everyone else last checked. | Bring that clone up to date. Sync the affected remote again from a clone that knows the tombstone. |
| A server finishes applying a push after its sender checked the result. | Wait for the transfer to settle. Inspect the server again and sync with permission to remove the late ref. |
| A lost ledger is restored by a clone that missed the purge. | Recover the tombstone from a clone that saw it or repeat the purge. Sync again and check each affected destination. |

The server administrator may need to act if you can no longer change the refs. A successful command cannot certify erasure outside the participating registers.
