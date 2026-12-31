# What is recorded

```console
$ git register status --json | jq -r '.capture.isPaused'
false
```

Run `git register status` to see the store, hooks, waiting work and last failure. Linked worktrees share the private bare repository under `.git/register/store.git`. Your normal branch history stays separate. The ledger stores links, evidence, times, provider details and snapshot metadata. The session refs hold the redacted transcripts, including prompts, tool arguments, results and responses present in the source.

The hooks queue events. A background process records them and later commands also try to finish queued work. A failure there leaves the commit or push free to finish. A query reporting an unread queue may still lack records.

## Check what redaction finds

```console
$ git register redact --check demo.jsonl
Nothing would be redacted.
```

This example uses the [sample file](getting-started.md). The check reports kinds, line numbers and sizes. An exit status of 1 means it found matches. A clean result cannot guarantee the file is safe to share.

Detectors cover private keys, GitHub and GitLab tokens, Anthropic and OpenAI keys, Stripe keys, AWS access keys and nearby secret keys, Slack tokens, Google API keys, JWTs, authorization headers, passwords in URLs, sensitive assignments, and npm, PyPI and Hugging Face tokens. Add values with `register.redact.literal` or name environment variables with `register.redact.env`. Prefer the latter to writing a sensitive value into Git configuration. Make sure the capturing process has the variable.

Redaction happens before storing a transcript. It leaves the original agent file unchanged. A secret in a path, a commit message or an unfamiliar format can still be exposed. Exclude sessions by pathspec with `register.exclude`. For something already recorded, see [deleting records](deleting.md).

## Pause capture

```console
$ git register pause | cut -d: -f1
Capture is paused
$ git register status --json | jq -r '.capture.isPaused'
true
$ git register resume | cut -d, -f1
Capture is on again
$ git register scan --dry-run --json | jq -r '.isDryRun'
true
```

A capture already running can finish. Existing records stay and queued work waits. Explicit imports and manual links still work. Resuming does not recreate missing events. Review the dry run before using `git register scan` to find missed sessions. Its default starting point is the first initialization here. Use `--since all` to look further back.

## Keep one session local

```console
$ git register private my-agent:docs_01
my-agent:docs_01 is private: neither its transcript nor its links are shared from this clone. 'git register allow my-agent:docs_01' takes that back.
```

This affects future [sharing](sharing.md) from this clone. It cannot cancel an ongoing push or recall a published copy.

An optional `Agent-Session` trailer names a session in a commit message. Enable it with `register.trailer`. The message and the session key in it travel with the commit even when no register records are shared. A name alone does not create a link.
