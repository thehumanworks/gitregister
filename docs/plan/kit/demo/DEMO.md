# A ten-minute walk through Gitregister

## Run it from the repository

```sh
git rev-parse HEAD
scripts/demo
```

The script builds both command names with Cargo and exercises them through Git. With a Nix build, use the exact binaries it installed. The optional page directory must be new.

```sh
nix build --no-update-lock-file
scripts/demo ./result/bin --page ./walk-through
```

Open `walk-through/index.html` locally. Keep `transcript.html` beside it. The terminal excerpts come from the checked run, including the revision reported by a clean Nix build. There are no external fonts, API calls or scripts in the page. The example uses a temporary directory, separate homes, synthetic Claude Code events and a bare Git remote. No live agent, account, forge or token is needed. The viewer only listens on loopback. The client used by `forge comment --dry-run` serves local responses and refuses writes.

## Show it by hand

For an interactive session, start a subshell. In the source checkout after a build, run the following commands. The fixture needs a new or empty directory. It gives the demo its own Git settings and leaves your repositories alone.

```sh
nix develop --no-update-lock-file
demo=$(mktemp -d)
python3 -I docs/plan/kit/demo/setup_demo.py "$PWD/result/bin/gitregister" "$demo"
. "$demo/env.sh"
private=claude-code:3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b
shared=claude-code:8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d
```

### Follow the evidence

```sh
git log --oneline
git register log
git register show HEAD~1
git register sessions
git register why cache.py:7
git register blame cache.py
git register transcript "$shared"
```

The bug fix and expiry change have agent sessions. The most recent commit updates the README by hand. The expiry commit was amended. Look at the evidence that survived the amend and the `[REDACTED:gitlab-token]` marker in the transcript. The hook inputs and test output are invented. The installed hooks, commits, captures and rewrite are real.

For the viewer run `git register serve`, open the printed loopback address privately and stop the viewer with Ctrl-C. The address contains a key for this run.

### Share the links first

```sh
git register private "$private"
git register private "$shared.a1b2c3d4e5f60718"
git push -q origin main
git register share origin ledger
git register sync origin
git clone -q --no-local "$demo/remote.git" "$demo/teammate"
cd "$demo/teammate"
git register init --no-agents
git register fetch origin
git register show HEAD~1
git register transcript "$private" --fetch
git register transcript "$shared" --fetch
```

Both transcript requests should fail. Only the expiry session's link reached the other clone. The author kept the bug fix and the sub-agent private.

### Let the expiry transcript travel

```sh
cd "$demo/tinycache"
git register allow "$shared"
git register share origin all
git register sync origin --dry-run
git register sync origin
git ls-remote origin 'refs/register/sessions/*'
cd "$demo/teammate"
git register fetch origin
git register transcript "$private" --fetch
git register transcript "$shared" --fetch
git register check --policy linked --policy transcripts HEAD~2..HEAD~1
git register verify --full
```

`all` sends every eligible session. The private request should still fail. The second should print the redacted transcript. The automated run compares the exact bytes in the two stores and checks that the private transcript blob is absent from the bare remote.

The transcript policy reads the fetched copy. The content row in `verify --full` checks local session heads, so it says “not checked” in this clone. The structure and history rows should both pass.

### Preview a comment and remove the shared copy

The automated example runs `git register forge comment 7 --remote demo --dry-run` with a read-only GitLab stand-in. The page shows its output. It checks for the public session ID and refuses prompt text or a private session ID. There is no live merge request.

```sh
cd "$demo/tinycache"
git register purge "$shared" --dry-run
git register purge "$shared"
cd "$demo/teammate"
git register sync origin
git register transcript "$shared" --fetch
exit
```

The last request should fail after the teammate learns of the deletion. The source log, copies that people exported and unreachable objects retained by a server may still exist. Exit returns to the original shell. Only the manual walk leaves a directory to inspect.
