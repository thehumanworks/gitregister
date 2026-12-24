# M4-0-transport-spike: what plain Git does for the transport of DECISIONS D18

Milestone: M4    Agent: acceptance-tester    Depends on: none (no product code is read or needed)

## Goal

Before any sharing code is written, tests in `tests/e2e` state, with real Git and nothing of gitregister but the test helpers, each behaviour of Git that ARCHITECTURE 5.5 "Transport" and DECISIONS D18 rely on. A behaviour that does not hold is the result of this packet as much as one that does: the test then states what Git does instead, and the report says so first.

## Requirements

- REQ-SYNC-009 (transport in the code repository, with the user's own configuration), REQ-SYNC-005 (a refusal is seen as one), REQ-SYNC-006 (mirror pushes), REQ-NFR-009 (shallow and partial clones).

## Design

Fixed: the commands are the ones of ARCHITECTURE 5.5 "Transport" and 7.1, with exactly those options and environment variables. Two clones (`a`, `b`) of one bare remote; beside each clone a bare "store" repository of its own, made with `git init --bare` (the object format of the code repository), as `<git dir>/register/store.git`. Register objects (a small tree and parentless commits) are made in the store with plumbing.

Yours to choose: the helpers, how the facts are asserted. Use the sandbox helpers of `tests/e2e/src` (a scratch `HOME`, no system or global configuration). No network: remotes are paths, `file://` URLs, and `ext::` where it helps.

## The facts to state (one test each, named after the fact)

1. **Fetch writes only to the store.** With `GIT_OBJECT_DIRECTORY` the store's objects, `GIT_ALTERNATE_OBJECT_DIRECTORIES` the code repository's, `fetch --no-write-fetch-head --no-tags --no-recurse-submodules --refmap= <remote> <full ref name>`: afterwards the code repository has the same refs, the same `FETCH_HEAD` (none), the same object count and the same files under `.git` outside `register/` as before (compare a listing with sizes and times that Git would change), and cannot read the fetched commit; the store can.
2. **Push through an alternate.** With `GIT_ALTERNATE_OBJECT_DIRECTORIES` the store's objects, `push <remote> <commit ID>:refs/register/ledger` sends a commit that only the store has. The code repository gains no object and no ref.
3. **A session ref is a compare-and-swap**, with `--force-with-lease=<ref>:<expected>`: create (expected empty) succeeds once and is refused the second time; replace with the right old value succeeds, with a stale one is refused; delete with the right old value succeeds, with a stale one is refused. In each refusal: the exit status, and what `--porcelain` prints, so that the product can tell "the remote moved" from another refusal. `receive.denyNonFastForwards` on the remote does not stop the replacement of a ref outside `refs/heads/`; `receive.denyDeletes` and its effect on the deletion (state what happens).
4. **The ledger push is refused when the remote moved**: a plain push of a commit that does not descend from the remote's value is refused as non-fast-forward, told apart from a hook's refusal (`pre-receive` exit 1 on the remote) and from a remote that does not exist, again by status and porcelain output.
5. **Two clones race.** `a` and `b` push different ledgers from the same old value at once (start both, many rounds): exactly one wins each round; the loser fetches, makes a merge commit and wins the next.
6. **The user's configuration applies**: `url.<base>.insteadOf`, `pushInsteadOf`, `remote.<name>.pushurl` with two URLs (both receive, and what happens when the second refuses), an `includeIf "gitdir:…"` file that changes the URL, a per-worktree configuration (`extensions.worktreeConfig`) in a linked worktree. `git remote get-url --all` and `--push --all` show what will be used.
7. **Hooks are off for these commands**: with `-c core.hooksPath=<empty directory>` a `pre-push` hook of the code repository does not run for the register push, and the `reference-transaction` hook does not either. State also what does run on the remote side.
8. **A linked worktree**: the same commands from a linked worktree find the store under the common directory and behave the same.
9. **A partial clone and a shallow clone** (`--filter=blob:none`, `--depth 1`) as the code repository: the fetch into the store does not trigger a lazy fetch of code objects and does not change `shallow`; a push through the alternate works. State whether the store needs `extensions.partialClone` to stay unset.
10. **`ls-remote`** of `refs/register/ledger`, `refs/heads/*` and `refs/tags/*` in one call, peeled tags included: the output shape, and the exit status with `--exit-code` when the ledger is not there.
11. **`push --mirror --dry-run --porcelain`** from the code repository lists the register refs of the remote for deletion; what `pre-push` receives on standard input for them.
12. **SHA-256**: facts 1 to 3 again with `--object-format=sha256` repositories.
13. **Old Git**: the dev shell has one Git. If `GITREGISTER_TEST_OLD_GIT` names another `git` program, every test runs with it too; say in the report which facts you could not run on Git 2.34 for lack of one (the architect adds it to the flake).

## Files

May create or change: `tests/e2e/tests/transport_spike.rs`, `tests/e2e/src/**` (helpers; do not change what existing tests rely on).
Must not change: anything else. Do not read `crates/`.

## Acceptance

1. `nix develop -c cargo test -p register-e2e --test transport_spike` passes, three times in a row; the race test is not flaky at 50 rounds.
2. No test depends on the network, the user's configuration or the time of day.
3. `scripts/gate fast` passes.
4. The report has a table: fact, holds or not, the exact command line, the status and output that the product has to recognise. Anything that surprised you comes first.

## Out of scope

Any product code; `share`, `sync`, `fetch` themselves (M4-2); http(s) and ssh servers.
