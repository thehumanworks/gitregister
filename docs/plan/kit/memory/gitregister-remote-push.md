---
name: gitregister-remote-push
description: Push gitregister to both remotes every time - GitLab dev (glab inside the Nix dev shell), then the same commit to GitHub main (host gh login)
metadata:
  type: reference
---

The remote `origin` of /Users/tomas/experiments/gitregister is a private GitLab project (added by the user on 2026-12-23; branch `dev` tracks `origin/dev`). Plain `git push` fails there with "could not read Username": the credentials are in the `glab` login, and `glab` exists only in the Nix dev shell. A push that works:

`nix develop -c git -c credential.helper= -c credential.helper='!glab auth git-credential' push origin dev`

On 2026-12-23 the user said, after I had asked before each push: "Don't ask. Just push and report back once the complete tool is implemented." So for this project: push `dev` to `origin` after each accepted packet without asking, and do not stop to report milestones; report when the whole tool (all milestones of `docs/plan/ROADMAP.md`) is done. On 2026-12-28 the user added the remote `gh` (private GitHub repository) and said its `main` "must be in sync with gitlab dev", then: "yes, push to both every time and record it". So every push to `origin` is followed, without asking, by:

`git -c credential.helper= -c credential.helper='!gh auth git-credential' push gh dev:refs/heads/main`

My reading: this covers `dev`/`main` on `origin` and `main` on `gh`, without force, not other outward actions (live tests against GitHub or GitLab test repositories still need the user). See [[gitregister-roles]].

Later on 2026-12-28 the user asked for the brain handoffs and "anything else a agent would need" on the remote: `.agents/brain/` and `docs/plan/kit/` are tracked since then, and the tags and the `wip/pause-1228-*` branches are on both remotes. The user then set the limit: "i only want whats needed to continue the work" - no branches of landed work, no old scripts or logs. Read a new brain file for private content, then commit it with the handoff. Never commit keys, transcripts or the build machine's address.

Also from the user on 2026-12-28: in an environment without a GitLab login the GitHub push is enough, "just needs that transparency with the user": say that GitLab was not pushed and which commit it lacks. My reading: the next session with both logins fast-forwards `dev` to `gh/main` and pushes it to GitLab first.
