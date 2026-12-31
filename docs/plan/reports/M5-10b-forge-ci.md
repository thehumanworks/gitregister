# M5-10b · Pull and merge request pipelines

REQ-FORGE-004 · [Architecture §5.11](../../spec/ARCHITECTURE.md) · [Comment model, R4](MODEL-comment.md)

Copy [the Actions workflow](../../ci/github-actions.yml) to
`.github/workflows/gitregister.yml` or include [the GitLab job](../../ci/gitlab-ci.yml)
in `.gitlab-ci.yml`. Both need an isolated, disposable Linux runner labelled
or tagged `gitregister`. Install a trusted build of Gitregister and configure
the team's public verification keys on the runner in advance. Neither job
builds the submitted code or installs a tool from it.

## Ordering and permissions

GitHub permits “at most one running job or workflow in a concurrency group at
any time”. The group includes the request number. A new pending job can
replace an older pending job. Leave the writer that's already running alone.
[GitHub concurrency](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)

GitLab's resource group makes the job “mutually exclusive across different
pipelines for the same project”. Use the request IID, which is unique within
that project. `interruptible: false` also protects the running job against
automatic cancellation. It does not serialize jobs on its own.
[GitLab resource groups](https://docs.gitlab.com/ci/yaml/#resource_group)
and [interruptible](https://docs.gitlab.com/ci/yaml/#interruptible)

Both jobs fetch the ledger **inside** that group before computing the comment.
Serializing writes alone allows an old ledger read to arrive last. A code
push can reach the forge before its links. Retry that job after sharing the
links. A policy violation still posts the summary and fails the job. A failed
fetch or verification, or an incomplete check, stops before the write.
A failed comment fails the job.

## What leaves the runner

| Step | Destination and data | Credential |
|---|---|---|
| Actions checkout | GitHub supplies the pinned [checkout action](https://github.com/actions/checkout/commit/3d3c42e5aac5ba805825da76410c181273ba90b1) and fetches full repository history. The [action](https://github.com/actions/checkout) retains credentials for the following Git reads and cleans up afterwards. | Built-in [GITHUB_TOKEN](https://docs.github.com/en/actions/security-for-github-actions/security-guides/automatic-token-authentication), contents read and pull requests write |
| GitLab checkout | The runner clones full project history without submodules using the [runner checkout settings](https://docs.gitlab.com/ci/runners/configure_runners/#git-strategy). | [CI_JOB_TOKEN](https://docs.gitlab.com/ci/jobs/ci_job_token/) for Git transport |
| Both fetch and check | Git asks origin for refs and objects, including missing shared transcripts on demand. The remote learns the requested object and ref IDs. No transcript is uploaded. | Same checkout credentials |
| Verify | Local objects and the runner's configured signing trust. Configure offline verification on the runner. | Public trust material only |
| GitHub comment | GitHub's API receives the repository, request and commit IDs, link metadata and digests, including the Markdown summary. It can create, update and remove the bot's comments. No prompts, transcript text or titles are included. | GITHUB_TOKEN with [PR write permission](https://docs.github.com/en/rest/issues/comments#create-an-issue-comment) |
| GitLab comment | The same metadata goes to this server's [merge request notes API](https://docs.gitlab.com/api/notes/#create-new-merge-request-note). | Masked GITLAB_TOKEN, a [project access token](https://docs.gitlab.com/user/project/settings/project_access_tokens/#rotate-a-project-access-token) with api scope and permission to comment. Rotate it so that the bot identity stays the same. The job token is insufficient. |

For [forked pull requests](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflows-in-forked-repositories),
GitHub normally supplies a read-only token. The repository comparison always
skips the write for forks. On GitLab the source project, request project and
job project must match. The [predefined variables](https://docs.gitlab.com/ci/variables/predefined_variables/)
provide the diff base and, for merged results, the actual source SHA.
The checkout's synthetic merge commit must not be checked as a submitted commit.

A source project check cannot make an untrusted workflow safe. Review changes
to CI files before granting any secrets to a job. Do not use a persistent
runner or run jobs from untrusted forks on a privileged machine.
[GitLab variable security](https://docs.gitlab.com/ci/variables/#cicd-variable-security)
and [GitHub secure use](https://docs.github.com/en/actions/reference/security/secure-use)

## Evidence

- `python3 -I scripts/qa/pipelines.py` passed in the locked Nix toolchain.
  It checked the YAML, ran actionlint and ShellCheck, and ran the actual
  shell text against a stand-in for Git for 28 outcomes. This includes fork
  and merged-result paths, and failures of each command.
- `crates/cli/tests/pipelines.rs` passes the command arguments through the
  product parser. See the integration checklist for the run against the
  combined checkout and the repository gate.
- No live workflow ran, no token was sent and no comment was posted. Live
  forge trials are outside this packet.
