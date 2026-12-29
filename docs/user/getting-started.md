# Record a session with a commit

From a checkout of gitregister, run `nix profile install .` to install both command names and the manual pages. To try it without installing, run `nix run . -- --version`.

With a stable Rust toolchain, run `cargo install --path crates/cli --locked --offline` from the same checkout. Put Cargo’s bin directory on your `PATH`. For manuals, run `gitregister-man ~/.local/share/man/man1` and include `~/.local/share/man` in your manual search path.

You need Git 2.34 or later. Both `git register` and `gitregister` call the same program. Git handles `git register --help` through the manual system. The built-in help also works with no pages installed.

```console
$ git register help show | head -n 1
Usage: git register show <commit>... [<options>]
```

## Try a local example

Use a disposable repository with two commits. In the first, create `readme.txt` with one line containing `one`. In the second, append a line containing `two`. The [history example](reading-history.md) depends on how short that line is. The guide uses `jq` to select short answers. Omit `--json` and its pipe for the ordinary text.

```console
$ git register init --no-agents --json | jq -r '.store.result'
created
```

This creates a private register inside the repository’s Git directory and installs Git hooks. It leaves the settings of your agents alone. For automatic capture, review `git register init --dry-run` first, then run `git register init` to install the [agent hooks](agents.md) too. A commit made during a recorded session can then carry a link to it. Finish the agent’s turn before looking up the commit.

To see a link without running an agent, save these two lines as `demo.jsonl`. Keep transcript files out of the commit.

```jsonl
{"gitregister":"transcript","v":1,"provider":"my-agent","session":"docs_01"}
{"kind":"prompt","at":1767571200,"text":"Add a second line to the readme."}
```

```console
$ git register import demo.jsonl --json | jq -r '.session'
my-agent:docs_01
$ git register link HEAD my-agent:docs_01 --json | jq -r '.result'
linked
$ git register show HEAD --json | jq -r '.commits[0].sessions[0].links[0].kind'
manual
$ git register sessions --json | jq -r '.sessions[0].key'
my-agent:docs_01
$ git register transcript my-agent:docs_01 --json | jq -r '.transcript[0].text'
Add a second line to the readme.
```

The key combines the provider and its session ID. A manual link says a person associated the session with the commit. It cannot tell which lines the agent wrote.

Continue with [what is recorded](what-is-recorded.md), [reading history](reading-history.md), [sharing](sharing.md) or [deleting records](deleting.md). Check [compatibility](compatibility.md) before relying on a server. The [reference](reference.md) lists settings and [troubleshooting](troubleshooting.md) explains failed checks.
