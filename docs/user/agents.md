# Record sessions from your agents

Review `git register init --dry-run` before installing hooks with `git register init`. Git hooks belong to a repository. Settings in your home directory can serve other repositories too. Run `git register doctor` in the repository to check both.

## Claude Code

Gitregister reads Claude Code session files. The installer looks for `settings.json` under `CLAUDE_CONFIG_DIR` or `~/.claude`. Review changes to existing hooks. Finish a turn, then inspect the commit with `git register show HEAD`. A matching file edit can explain a link even when you made the commit yourself.

## Codex

Review the installed hooks in Codex with `/hooks`. **Codex runs them only after your review.** The settings live in `hooks.json` under `CODEX_HOME` or `~/.codex`. A Git commit made by Codex can still identify its session from the thread marker without the agent hooks. Work without a commit may need a scan. A sandbox that disallows writes under `.git` can also block recording. See [troubleshooting](troubleshooting.md).

## Antigravity

The user hook file is `~/.gemini/config/hooks.json`. Import a transcript from its original conversation directory when handling it manually. The conversation ID comes from the enclosing folder above `.system_generated/logs/`. Moving the log alone loses that information.

## Pi

Run `git register init --agent pi` and use `/reload` in any open Pi session. The extension lives in `~/.pi/agent/extensions/gitregister.js` by default. For a missed session, use `git register import <file>`. The scan command searches Claude Code and Codex only. See [Recording Pi sessions](../pi.md) for custom directories and commit attribution.

## Cursor and Grok Build

Use a transcript you are entitled to read. Keep the original private. Convert the available prompt and response text into JSON Lines, one JSON object per line, starting with a header. Use real session identifiers and Unix timestamps in seconds for your own entries. Omit information you cannot establish. In particular, an editor transcript need not contain tool results or reliable times. Do not infer them. Loading another agent’s hooks does not establish that the session came from that agent.

Save this invented example as `cursor.jsonl`.

```jsonl
{"gitregister":"transcript","v":1,"provider":"cursor","session":"example_01"}
{"kind":"prompt","at":1767571200,"text":"List the missing headings."}
{"kind":"response","at":1767571210,"text":"The guide needs an installation heading."}
```

```console
$ git register import cursor.jsonl --json | jq -r '.session'
cursor:example_01
```

## OpenCode

Gitregister does not read OpenCode’s SQLite database. If you have a readable copy of a conversation, convert it to the same format. Save this example as `opencode.jsonl`.

```jsonl
{"gitregister":"transcript","v":1,"provider":"opencode","session":"example_02"}
{"kind":"prompt","at":1767571300,"text":"Review the installation example."}
{"kind":"response","at":1767571310,"text":"The example uses the local checkout."}
```

```console
$ git register import opencode.jsonl --json | jq -r '.session'
opencode:example_02
$ git register transcript opencode:example_02 --json | jq -r '.transcript[1].text'
The example uses the local checkout.
```

Importing records a conversation. Associate a commit with it using `git register link HEAD opencode:example_02` only when the relationship is correct. See [the generic format](../spec/FORMATS.md) for optional metadata and tool entries, and [the adapter research](../research/more-agents.md) for the limits of the source formats.
