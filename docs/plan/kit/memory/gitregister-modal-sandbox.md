---
name: gitregister-modal-sandbox
description: "Do not use Modal for gitregister (user stopped it for budget, 2026-12-25); remote builds go to the user's NixOS Beelink through scripts/remote"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 98af8b21-13e7-471e-80ce-1043731aaa8a
  modified: 2026-12-25T20:19:39.854Z
---

On 2026-12-25 the user first asked to move gitregister's builds off the Mac Studio onto a Modal sandbox, and about two hours later wrote "stop using modal as I've had to budget it" and "if you need to run this elsewhere run it in my nixos beelink ideally".

- Do not run anything on Modal for this project unless the user says so again. Nothing is left there: with the user's yes (2026-12-25) I terminated every sandbox, deleted the three images and stopped the app `gitregister-dev`, and removed the ssh key and settings that I had made for it.
- The build machine is now the Beelink: NixOS, x86-64, 8 cores, 13 GB RAM (small: one heavy run at a time), Nix with the build sandbox on, `cores = 2`, `max-jobs = 1`, user not trusted. Reach it by Tailscale: `ssh -F ~/.config/gitregister/remote-ssh-config gitregister-build` (the address and user are in that file on the owner's Mac; the user's own key). It is also the Rex host `beelink-nixos`. Trees go to `~/gitregister-w/<name>` there.
- In the repository: `scripts/remote -- <command>` copies the tree it is called from, runs the command there, brings changed files back; without the config file it runs locally.
- The user's private key was not copied anywhere (they asked for Modal; I declined, since a private key is a credential that I do not move to another machine). Commits and pushes go out from the Mac.

**Why:** Modal cost money that the user had to budget; before that, four agents plus acceptance runs had loaded the Mac to two restarts.
**How to apply:** keep agents on the Mac at a modest number (about four plus one acceptance run); use the Beelink for one Linux run at a time (acceptance, the Linux gate); never start Modal resources for this project. What passes on the Beelink is Linux only. Related: [[gitregister-remote-push]], [[gitregister-roles]].
