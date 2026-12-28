# gitregister: a ten-minute walk-through

Everything runs in a scratch directory with its own HOME. The two sessions are invented; nothing of yours is read.

## Before

    nix build                                   # in the gitregister repository; the binary is ./result/bin/gitregister
    python3 -I docs/plan/kit/demo/setup_demo.py ./result/bin/gitregister ~/gr-demo      # about a minute
    . ~/gr-demo/env.sh                          # the demo's HOME and PATH; you are now in the repository `tinycache`

## 1. Which commits did an agent work on? (1 min)

    git log --oneline
    gitregister log                             # the same commits, each with its sessions; `-` is a commit by hand
    gitregister show HEAD~1                     # why: the session edited a file of the commit; the link followed an amend

Say: nobody typed anything to get this. `gitregister init` installed Git hooks and the agent's hooks; the agent worked and committed.

## 2. What did the agent do? (2 min)

    gitregister sessions                        # two sessions and a sub-agent's, under its parent
    gitregister transcript claude-code:8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d | less
    gitregister blame cache.py                  # line by line: the commit and its sessions
    gitregister why cache.py:7                  # one line: the commit, the session, the tool call and the prompt behind it

Point at `[REDACTED:gitlab-token]`: the agent printed a remote URL with a token; it was replaced before anything was written.

## 3. In the browser (2 min)

    gitregister serve                           # prints an address on 127.0.0.1 with the key of this run; open it

Commits, a commit's sessions, the parent session with "started 1 session", search inside a transcript. Stop with Ctrl-C.

## 4. Sharing is a choice (3 min)

    gitregister sync origin                     # nothing is sent: this remote was never shared
    gitregister share origin all                # says what goes there and who can read it
    gitregister private claude-code:3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b
    gitregister sync origin --dry-run           # what would go, what is held back and why
    git push -q origin main
    gitregister sync origin
    git ls-remote origin                        # ordinary refs under refs/register/ on an ordinary remote

A teammate:

    git clone -q ~/gr-demo/remote.git ~/gr-demo/teammate && cd ~/gr-demo/teammate
    gitregister init
    gitregister sync origin
    gitregister show HEAD~1                     # the same answer in a clone that never saw the session

## 5. Can it be believed? (1 min)

    cd ~/gr-demo/tinycache
    gitregister verify                          # structure, history, content
    gitregister status
    gitregister doctor

## What to say is not there yet

The merge request comment, `check` for CI, deletion (`purge`) and fetching a transcript on demand in the teammate's
clone. Sharing is tested with remotes on local paths only.
