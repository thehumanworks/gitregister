# GitLab GitRegister: research record

Compiled 2026-12-22 from public traces only. The GitRegister repository (`gitlab-org/gitregister`) is private: its API and web pages answer 404 to a signed-out reader, so no README, source, design doc or work item of that project was read. Everything below comes from a public Helm chart, merge requests (MRs) in other GitLab projects, one epic, one rollout issue, deployment configuration and a job advertisement.

Conventions:

- Text in double quotes is quoted from the linked source.
- "(inferred)" marks a statement that is our conclusion, not a quoted or observed fact.
- `[wi-N]` links point at the private GitRegister tracker. They are cited by public pages, but they answer 404 signed out; only their numbers and the surrounding public text are known.
- Code quoted from unmerged MRs describes a proposal at the time of the MR. It may differ from what the server does today.

## 1. Summary

**What it is.** A Rust service, `gitregister-server`, described by its chart as "gitregister-server, the GitRegister ledger and transcript store" ([chart]). It stores transcripts of AI coding-agent sessions and links them to the Git commits the sessions produced ([mr-272258], [mr-282894]). The job advertisement for the team puts it as: "Gitregister keeps agent session records alongside the repository so people can reliably find out what an agent did as usage grows." ([job])

**Problem statement.** "Every change a coding agent makes arrives as an ordinary commit. The reviewer sees the diff, not the prompts, tool calls and decisions behind it. GitLab is where that review happens, so GitLab should show the session next to the code it produced, on any surface that knows the commit: merge request, commit, blob, pipeline, incident." ([epic])

**Shape.**

- A server with a Postgres "ledger" and an object store for blobs ([chart], [caproni]).
- No permission model of its own: "GitRegister stores agent sessions and keeps no permissions of its own: GitLab decides who may read or write a project's sessions and says so in a token that lasts at most 5 minutes." ([mr-272258])
- Clients are "capture hooks" and a "push hook" that upload transcripts ([epic], [mr-272258]). Their code and documentation are not public.
- A viewer inside the GitLab web application renders a session in a drawer ([epic]).

**Status.** Pre-production. Only a staging tenant exists: "Only gstg exists so far; the production tenant is added with the rollout." ([runbooks]); "there is no gprd cluster yet" ([argo-5153]). Both feature flags that gate token minting are listed as disabled by default in GitLab 19.7 ([flags], [rollout]).

**Who builds it.** The job advertisement names the GitLab Ecosystem team in the Git group and a sibling Rust service, Gitmeter, for usage measurement and billing ([job]). Most public MRs are by `tskorupa-gl` (Tomasz Skorupa), who is also the DRI of the rollout issue ([rollout]). The viewer work is by `zcuddy` ([mr-257646]); the commit-linking proof of concept is by `ghinfey` ([mr-282894]). The operations catalogue entry says "owning team still to be decided" ([runbooks]).

**Earlier name.** Probably `gitledger` (inferred): [mr-257646] links `gitlab-org/gitledger` MRs 4 and 5 for "Tomasz's local capture server", and the chart mentions a source path `ledger/src/server/infra.rs` ([chart]).

**Licence.** None stated in any public artefact; the chart has no licence file ([chart]).

### Timeline (2026)

| Date | Event | Source |
| --- | --- | --- |
| 24 Sep | Viewer POC MR opened; first public trace | [mr-257646] |
| 7 Oct | Viewer epic created (closed since) | [epic] |
| 10-16 Nov | Per-commit capability endpoint proposed, then closed | [mr-269605] |
| 18 Nov | Token audience MR opened; rollout issue opened | [mr-272258], [rollout] |
| 24 Nov | `token_exchange` repository tokens merged (the pattern GitRegister follows) | [mr-264836] |
| 25 Nov | Local development fragment merged | [caproni] |
| 7 Dec | Agent transcript permissions merged | [mr-277427] |
| 9 Dec | `gitlab-gitregister` token audience merged | [mr-272258] |
| 10 Dec | Workhorse proxy, delete action and runbooks MRs closed unmerged | [mr-277169], [mr-276588], [runbooks] |
| 15-18 Dec | Chart 0.1.0, 0.2.0, 0.3.0 published | [chart] |
| 16 Dec | Staging deployment merged; commit-linking POC and links-only token MRs opened | [argo-5153], [mr-282894], [mr-282624] |
| 17 Dec | Spec that `token_exchange` refuses `links` merged | [mr-282491] |
| 22 Dec | Staging configuration moved to chart 0.3.0 | [argo-5234] |

## 2. Sources

| Source | State | What it gave us |
| --- | --- | --- |
| Helm chart 0.1.0-0.3.0, `oci://registry.gitlab.com/gitlab-org/gitregister-helm-charts/charts/gitregister` ([chart]) | Public, anonymous pull | Architecture, subcommands, environment variables, limits, probes, deployment values |
| [mr-272258] "Add the gitlab-gitregister token_exchange audience" | Merged 9 Dec | Auth model, claims, roles, flags, humans-only rule, push-hook hint |
| [mr-277427] "Add agent transcript permissions" | Merged 7 Dec | The three permissions and who holds them |
| [mr-278823] "Cover more gitlab-gitregister refusals in the token exchange spec" | Merged 9 Dec | Refusal cases (Git access denied, archived, composite identity, default scope) |
| [mr-282491] "Spec that gitregister token exchange refuses links" | Merged 17 Dec | The `links` action and its refusal for users |
| [mr-264836] "Let token_exchange mint repository tokens" | Merged 24 Nov | The `gitlab-repositories` audience pattern that GitRegister copies |
| [mr-282624] "Mint links-only gitlab-gitregister tokens in process" | Open | In-process `links` token, claims example |
| [mr-282894] "Draft: [POC] Link commits to Duo sessions through Gitregister" | Open draft, "Not for merge" | Link write and lookup API, lineage handling, caching, hooks |
| [mr-279313] "Link MCP tool calls to a glab session through an attribution-only header" | Open | Adjacent AI Governance session attribution (not GitRegister) |
| [mr-277169] "Proxy /api/gitregister/ to GitRegister through Workhorse" | Closed | Planned public route, example paths, streaming reads |
| [mr-276588] "Let gitlab-gitregister tokens carry the delete action" | Closed | Delete design |
| [mr-269605] "Add gitregister capability endpoint" | Closed | The abandoned per-commit capability design |
| [mr-257646] "Draft: Open agent sessions from every surface, with server-decided tiers (POC)" | Closed | AgentSession contract v1 fixture, read API, tier model |
| [router] cells/http-router MR 1524 | Closed | Route snapshot refresh for the capability endpoint; nothing else |
| [runbooks] runbooks MR 12325 "Draft: Add the gitregister service" | Closed | Metric names, SLIs, service catalogue entry |
| [caproni] gitlab-caproni MR 249 "feat: add gitregister fragment" | Merged 25 Nov | Local stack: Postgres + RustFS, `GITREGISTER_URL`, plain puts |
| [epic] epic 23968 "Agent session viewer in the monolith behind agent_session_directive" | Closed | Problem statement, viewer features, list of private GitRegister MRs |
| [rollout] work item 641003, feature flag rollout | Open | Flag semantics, rollout warning, missing access checks |
| [argo-5153], [argo-5234], [argo-5232] argocd apps MRs | Merged, merged, open | Staging-only deployment, chart version in use, proxy plan |
| [flags] feature flag list in the GitLab docs | Public docs | Both flags "Disabled by default in 19.7" |
| [job] job advertisement | Public | One-sentence purpose, team, Rust, Gitmeter |
| Work item 642809 (commit-linking design) | 404 signed out | Nothing; only cited by [mr-282894] |

Not found: any package named `gitregister` or `git-register` on npm, PyPI, crates.io or RubyGems, and no discussion on Hacker News (searches run for this record; no URL to cite). Unrelated projects share the name, for example GitHub repositories called `gitregister`; nothing links them to GitLab (inferred).

## 3. Architecture

| Part | What is known | Source |
| --- | --- | --- |
| Server | One binary, `gitregister-server`, image `registry.gitlab.com/gitlab-org/gitregister/gitregister-server` (private registry) | [chart] |
| Language | Rust; the chart mentions `sqlx` and `ledger/src/server/infra.rs` | [job], [chart] |
| Ledger | PostgreSQL, reached through `GITREGISTER_DATABASE_URL` or a LabKit infrastructure file | [chart] |
| Blobs | Object storage: Google Cloud Storage or any S3-compatible store | [chart], [caproni] |
| API listener | `GITREGISTER_LISTEN`, default `0.0.0.0:7788` | [chart] |
| Probe and metrics listener | `GITREGISTER_PROBE_LISTEN`, default `0.0.0.0:9090`: `/-/liveness`, `/-/readiness`, `/metrics` | [chart] |
| Authorisation | Verifies a GitLab-issued JWT itself; holds no permissions | [mr-272258], [mr-277169] |

**Postgres ledger.** Migrations are embedded in the image: the `wait-for-migrations` init container "holds each pod until the database has every migration its image embeds" ([chart]). `migrate` can first create the server's runtime database role when given `GITREGISTER_RUNTIME_DATABASE_URL` and an owner role that may create roles ([chart]). TLS to Postgres: "sqlx checks the certificate only under `verify-ca` or `verify-full`, so `sslrootcert` with `sslmode=require` verifies nothing" ([chart]). The table schema is not public.

**Object store.** On GKE, "set `GITREGISTER_GCS_BUCKET` in `environment` and annotate the ServiceAccount for Workload Identity, and the server uses Application Default Credentials" ([chart]). For S3, the endpoint and bucket come from `GITREGISTER_S3_ENDPOINT` and `GITREGISTER_S3_BUCKET`, with `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY` from a Secret ([chart]). The local stack uses RustFS, and its documentation says "The server does plain puts, so any S3-compatible store works (ADR-0006)." ([caproni]) The object key layout is not public.

**Limits.** "Under cgroup v2 the server derives `GITREGISTER_LIMIT_INFLIGHT_BYTES` and `GITREGISTER_LIMIT_CONNECTIONS` from the memory limit; below 128Mi the budget cannot hold one largest blob: from about 88Mi set `GITREGISTER_LIMIT_INFLIGHT_BYTES=33554432`, or lower `GITREGISTER_LIMIT_BLOB_BYTES` in the server and in every client's hook, which must not exceed it" ([chart]). The largest blob is therefore 32 MiB by default (inferred from the 33554432 figure). The server admits requests against a byte budget for bodies in flight and a connection cap, both sized from the container's memory (inferred from the same text).

**Probes.** Startup and liveness probes call `/-/liveness`; readiness calls `/-/readiness`; all on port 9090 ([chart]).

**Metrics.** From the closed runbooks MR ([runbooks]):

| Metric | Labels used | Meaning there |
| --- | --- | --- |
| `gitregister_http_requests_total` | `route`, `method`, `status` | Request rate; errors are `status` matching `5..` |
| `gitregister_http_request_duration_seconds_bucket` | same | Apdex: satisfied 1 s, tolerated 5 s |
| `gitregister_store_operations_total` | `operation`, `result` | Object store operations; errors are `result="error"` |
| `gitregister_store_operation_duration_seconds_bucket` | same | Apdex: satisfied 1 s, tolerated 5 s |

The service catalogue entry has tier `sv`, severity `s4` indicators, tenant `gitregister-gstg`, and notes "Staging only; logs are not in Kibana yet" and "No GitLab service depends on it yet" ([runbooks]).

**Topology around it.** GitLab (Rails) reaches the server at `GITREGISTER_URL` ([caproni], [mr-282894]). A public route `/api/gitregister/` through Workhorse was proposed so that clients call the GitLab host and "Rails is not consulted: GitRegister verifies the caller's `gitlab-gitregister` token itself" ([mr-277169]). That MR closed; an open deployment MR still describes the plan ([argo-5232]). `GITREGISTER_CORS_ORIGINS` exists for browser callers ([chart]).

## 4. Commands and configuration

### Subcommands

| Invocation | Behaviour | Source |
| --- | --- | --- |
| `gitregister-server` (no arguments) | Serve the API | [chart] |
| `gitregister-server migrate` | Apply migrations; with `migrate.provision`, create the runtime role first | [chart] |
| `gitregister-server wait-for-migrations` | Block until "the database has every migration its image embeds"; exits non-zero after the timeout | [chart] |
| `gitregister-server sweep` | Removes deleted repositories' rows and objects; not available yet: "The subcommand arrives with [work item 52]; leave this off until it is merged." | [chart], [wi-52] |

No command-line flags are documented; configuration is by environment variable ([chart]).

### Environment variables

| Variable | Default or example | Purpose | Source |
| --- | --- | --- | --- |
| `GITREGISTER_LISTEN` | `0.0.0.0:7788` | API listener | [chart] |
| `GITREGISTER_PROBE_LISTEN` | `0.0.0.0:9090` | Probes and Prometheus metrics | [chart] |
| `GITREGISTER_DATABASE_URL` | a `postgresql://` URL | Ledger database; read first. "Without it, it reads the LabKit file `/etc/labkit/infrastructure.yaml`" | [chart] |
| `GITREGISTER_RUNTIME_DATABASE_URL` | set on the migrate Job | The role `migrate` creates for the server | [chart] |
| `GITREGISTER_GCS_BUCKET` | none | Google Cloud Storage bucket; credentials from Application Default Credentials | [chart] |
| `GITREGISTER_S3_ENDPOINT` | none | S3-compatible endpoint | [chart], [caproni] |
| `GITREGISTER_S3_BUCKET` | none | S3 bucket | [chart], [caproni] |
| `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` | from a Secret | S3 credentials | [chart] |
| `GITREGISTER_GITLAB_URL` | none | GitLab address and token issuer | [chart] |
| `GITREGISTER_GITLAB_API_URL` | defaults to the URL above | GitLab API address when it differs | [chart] |
| `GITREGISTER_CORS_ORIGINS` | none | Browser origins allowed to call the API | [chart] |
| `GITREGISTER_TOKEN_JWKS_FILE` | `/etc/gitregister/jwks/jwks.json` in the example | Verify tokens against a mounted key set instead of fetching it | [chart] |
| `GITREGISTER_LIMIT_BLOB_BYTES` | 32 MiB (inferred) | Largest blob; every client hook's limit "must not exceed it" | [chart] |
| `GITREGISTER_LIMIT_INFLIGHT_BYTES` | derived from the cgroup v2 memory limit | Budget for request bodies in flight | [chart] |
| `GITREGISTER_LIMIT_CONNECTIONS` | derived from the cgroup v2 memory limit | Connection cap | [chart] |
| `GITREGISTER_MIGRATION_WAIT_TIMEOUT_SECS` | 300 (`waitForMigrations.timeoutSeconds`) | Timeout of `wait-for-migrations` | [chart] |

Variables on the GitLab (Rails) side, in unmerged code:

| Variable | Purpose | Source |
| --- | --- | --- |
| `GITREGISTER_URL` | Base URL Rails calls; the viewer POC defaulted to `http://127.0.0.1:7788` | [mr-257646], [mr-282894], [caproni] |
| `GITREGISTER_RESOLVE_AT_READ` | POC switch: resolve lineage at read time (default) or rely on links copied at merge time | [mr-282894] |

Workhorse configuration proposed in the closed proxy MR: a `[gitregister]` section naming the listener, "the way `[gitway]` does for `/api/repository/`" ([mr-277169]).

## 5. HTTP API

No API specification is public. The endpoints below are reconstructed from client code in GitLab MRs, most of it unmerged, so each row says where it was seen. GitRegister "serves its API at the root" ([mr-277169]).

| Endpoint | Request | Response | Seen in |
| --- | --- | --- | --- |
| `GET /agent_sessions/{id}` | Session UUID in the path; the September client sent no token | AgentSession contract v1 JSON (section 7) | [mr-257646] |
| `GET /commits/{sha}` | Commit SHA in the path; no token in the September client | JSON object with `sessionIds`, an array of strings | [mr-257646] |
| `POST /commits/{sha}/sessions` | Bearer token with `write`; body `{"client_ref": "...", "link_only": true}` | 204 for a new link; 409 with `already_linked` in the body for a repeat | [mr-282894] |
| `POST /commits/sessions/lookup` | Bearer token (`read` in the POC; `links` planned); body `{"shas": [...]}` | `{"commits": [{"sha": "...", "sessions": [{"client_ref": "..."}]}]}` | [mr-282894], [mr-282491] |
| `/commits`, `/blobs/<id>`, `/repository` | Unknown methods and bodies | Unknown | [mr-277169] (path examples only) |
| `GET /-/liveness`, `GET /-/readiness`, `GET /metrics` | Port 9090 | Probe status; Prometheus text | [chart] |

Notes:

- The two `GET` routes come from "Tomasz's local capture server", which "serves the AgentSession contract for a Claude Code session" ([mr-257646]). Whether they exist in the same form on the current server is unknown.
- Transcript upload is presumably a write to `/blobs/<id>` plus a record under `/commits` (inferred from the path examples in [mr-277169] and the blob limit in [chart]); no request body for a transcript upload is public.
- "transcript reads stream, so a slow client should slow GitRegister down, not fill NGINX's buffers" ([mr-277169]).
- Planned public mapping: `/api/gitregister/commits -> /commits`, `/api/gitregister/blobs/abc -> /blobs/abc`, `/api/gitregister/repository -> /repository`; the proxy matches the cleaned path, so `/api/v4/../gitregister/commits` cannot slip past the prefix check, and "GitRegister's response is never handed to send-data, sendfile or the error pages, so its errors reach the client unchanged" ([mr-277169]).
- Status codes other than 204, 409 and 5xx handling are not public. The lookup client treats any non-success below 500 as "no links" ([mr-282894]).

### Writing a link (client code that defines the behaviour)

Excerpt from `ee/lib/ai/duo_workflows/gitregister_link.rb` in [mr-282894]:

```ruby
# POC: writes a `link_only` link for a commit, by default under the
# session's project as the session's user. Gitregister answers 204 for a
# new link and 409 already_linked for a repeat, which is success here.
TIMEOUT_SECONDS = 5
def write(sha)
  response = Gitlab::HTTP.post(
    "#{ENV['GITREGISTER_URL']}/commits/#{sha}/sessions",
    headers: { 'Authorization' => "Bearer #{token}", 'Content-Type' => 'application/json' },
    body: { client_ref: "#{GitregisterLookup::CLIENT_REF_PREFIX}#{workflow.id}", link_only: true }.to_json,
    timeout: TIMEOUT_SECONDS,
    allow_local_requests: true
  )
  return response.code if response.success? || already_linked?(response)
  raise Error, "gitregister #{response.code}: #{response.body.to_s.truncate(200)}"
end
# @note A repeat of the same (repository, author, client_ref, sha) is refused; the first link stands.
def already_linked?(response)
  response.code == 409 && response.body.to_s.include?('already_linked')
end
```

The token is minted in process for the `gitlab-gitregister` audience with `AgentTranscripts.build(project, %w[write])`; the token's subject is the link's author ([mr-282894]). The request carries no repository: the repository comes from the token's `project` claim (inferred from the uniqueness tuple and the request shape).

### Looking up links (client code that defines the behaviour)

Excerpt (constants, then the body of `lookup`) from `ee/lib/ai/duo_workflows/gitregister_lookup.rb` in [mr-282894]:

```ruby
CLIENT_REF_PREFIX = 'duo:'
SHAS_PER_REQUEST = 500
TIMEOUT_SECONDS = 3
CACHE_TTL = 5.minutes
# A timed-out batch is cached empty briefly so one slow Gitregister answer
# costs one blank page, not one per viewer.
TIMEOUT_CACHE_TTL = 30.seconds
# Opens after half of 5+ calls fail inside a minute; stays open for a minute.
CIRCUIT_OPTIONS = {
  exceptions: [Unavailable, *::Gitlab::HTTP::HTTP_ERRORS],
  volume_threshold: 5, error_threshold: 50, sleep_window: 60, time_window: 60
}.freeze
response = Gitlab::HTTP.post(
  "#{ENV['GITREGISTER_URL']}/commits/sessions/lookup",
  headers: { 'Authorization' => "Bearer #{token}", 'Content-Type' => 'application/json' },
  body: { shas: shas }.to_json,
  timeout: TIMEOUT_SECONDS,
  allow_local_requests: true
)
raise Unavailable, "gitregister #{response.code}" if response.code >= 500
next [] unless response.success?
Gitlab::Json::SafeParser.parse(response.body).fetch('commits', [])
```

Each entry is read as `entry['sha']` and `entry['sessions'][]['client_ref']`; only references that start with `duo:` followed by 1-19 digits are kept ([mr-282894]). The 500-SHA batch size is the client's choice; the server's own limit is unknown.

## 6. Auth and permissions

### Token exchange

A client asks GitLab, not GitRegister, for a token ([mr-272258]):

```shell
curl --request POST --header "PRIVATE-TOKEN: <write_repository token>" \
  --data "audience=gitlab-gitregister&resource=<group/project>&scope=write" \
  "http://gdk.test:3000/api/v4/token_exchange"
```

| Aspect | Value | Source |
| --- | --- | --- |
| Endpoint | `POST /api/v4/token_exchange` | [mr-272258] |
| `audience` | `gitlab-gitregister` | [mr-272258] |
| `resource` | `gid://gitlab/Project/<id>` or the project's full path; the path "Follows redirects, so a renamed project's old path still works." | [mr-272258] |
| Why by path | "The push hook knows its remote by path, and a token that can push may not look up the ID." | [mr-272258] |
| `scope` | `read`, `write` or both; default `read` | [mr-272258], [mr-278823] |
| Lifetime | `max_ttl: 5.minutes.to_i` | [mr-272258] |
| Verification | GitRegister checks the token itself, against GitLab's keys or `GITREGISTER_TOKEN_JWKS_FILE` | [mr-277169], [chart] |
| Pattern | Follows the `gitlab-repositories` audience and gitway's ADR-005 | [mr-264836], [mr-277169] |

### Claims

Decoded example from [mr-282624] (a `links` token; a user's token has `read` and/or `write` in `actions`):

```ruby
{"aud"=>["gitlab-gitregister"], "sub"=>"gid://gitlab/User/1",
 "authorization_details"=>[{"type"=>"gitlab_agent_transcripts", "actions"=>["links"], "project"=>"gid://gitlab/Project/2"}]}
```

The claim builder is one line: `{ type: 'gitlab_agent_transcripts', actions: actions, project: project.to_global_id.to_s }` ([mr-272258]). The request uses RFC 8693 parameter names and the claim is an RFC 9396 `authorization_details` entry (inferred from the parameter and claim names).

### Audience definition

Excerpt from `ee/lib/authn/token_exchange/audience.rb` in [mr-272258] (one comment omitted):

```ruby
new(
  name: 'gitlab-gitregister',
  max_ttl: 5.minutes.to_i,
  enabled: ->(user) { Feature.enabled?(:gitregister_token_exchange, user) },
  # Authorship for headless callers is undecided: https://gitlab.com/gitlab-org/gitregister/-/work_items/29
  humans_only: true,
  resource: Resource.new(
    model: ::Project,
    enabled_for: ->(project) { Feature.enabled?(:gitregister_token_exchange_project, project) },
    # The push hook knows its remote by path, and a token that can push may not look up the ID.
    by_full_path: true,
    read_ability: :read_project,
    global_ability: :access_git,
    actions: {
      'read' => { ability: :read_agent_transcript, scopes: [] },
      'write' => { ability: :create_agent_transcript, scopes: %i[write_repository] }
    },
    default_actions: %w[read],
    authorization_details: AuthorizationDetails::AgentTranscripts
  )
)
```

### Actions and roles

| Action | GitLab permission | Who | Credential scope | State | Source |
| --- | --- | --- | --- | --- | --- |
| `write` | `create_agent_transcript` | Developer and above | `write_repository` (or `api`); "a push credential is enough to mint one" | Merged, flagged off | [mr-272258], [mr-277427] |
| `read` | `read_agent_transcript` | Owner, auditor, security manager | `api` | Merged, flagged off | [mr-272258], [mr-277427] |
| `delete` | `delete_agent_transcript` | Owner ("Only a caller who may remove the project gets it") | not shipped | Permission merged; token action closed unmerged | [mr-277427], [mr-276588] |
| `links` | none for users | GitLab itself, in process, for a signed-in user who can read the project's code | none; `token_exchange` answers `400 Unknown scope: links` | Spec merged; minting class open | [mr-282491], [mr-282624] |

- "A read token covers every transcript recorded for the project." ([mr-272258]) "Reading starts narrow because a read covers every transcript in the project, and it can widen later." ([mr-277427])
- A `links` token "reads commit-to-session links without transcripts"; "GitLab never hands this token to a user" ([mr-282491], [mr-282624]).
- "As with pushes, archived projects and projects pending deletion refuse recording and deleting transcripts, and a project with its repository turned off refuses all three." ([mr-277427])

### Refusals

| Case | Answer | Source |
| --- | --- | --- |
| User flag off | Answers "like an unknown audience" | [rollout] |
| Project flag off | `400` with `invalid_target` | [mr-272258], [rollout] |
| Missing or hidden project | `400` with `invalid_target` | [mr-272258] |
| `scope=read` without the role or the `api` scope | `403` | [mr-272258] |
| No `scope`, caller is a Developer | Refused, because the default is `read`; an Owner gets a read-only token | [mr-278823] |
| Bot or service account | `403`, "This audience does not accept bots or service accounts." | [mr-272258] |
| Composite identity ("a Duo agent acting for a user") | Refused | [mr-278823] |
| Caller denied Git access | Refused | [mr-278823] |
| Write to an archived project | Refused | [mr-278823] |
| `scope=links`, alone or with `read` | `400 Unknown scope: links` | [mr-282491] |

### Humans only

"Only human users may mint: bots and service accounts are refused until authorship for headless callers is decided." ([mr-272258]) The open question is tracked in [wi-29]. A session, job token, CI/CD ID token or granular token "grants nothing" for resource audiences ([mr-272258]), so a CI job cannot mint one with its job token (inferred from that comment).

### Feature flags

| Flag | Actor | Default | Source |
| --- | --- | --- | --- |
| `gitregister_token_exchange` | The requesting user | Off; "Disabled by default in 19.7" | [mr-272258], [flags] |
| `gitregister_token_exchange_project` | The project the token is for | Off; enabled "only for named projects" | [mr-272258], [rollout] |

"A token is minted only when both are on." ([rollout]) "Turning off either flag stops minting." ([rollout])

Known gap, quoted from the rollout issue: "Minting does not yet run every access check Git over HTTP runs, such as the group's SSO session for Git activity and the enabled Git protocols" and "Do not enable the project flag globally or by percentage until that work item is closed." ([rollout], [wi-61])

### The abandoned capability design

Before the audience, a per-commit capability was proposed and closed ([mr-269605]):

| Aspect | Value |
| --- | --- |
| Endpoint | `POST /projects/:id/repository/commits/:sha/gitregister_capability`, answering `{token, expires_at}` |
| Who | "issues a short-lived token for gitregister to the user who made the commit" |
| Token | RS256 JWT "Signed with the OIDC key so the kid matches /oauth/discovery/keys" |
| Constants | `AUDIENCE = 'gitregister'`, `TTL = 60.seconds` |
| Payload | `{iss, aud, sub: reader.id, author: author.id, scope: {shas: [...]}, iat, exp, jti}` |
| Flag | `gitregister_capabilities` (type `wip`), default off; rate limited |
| Tracker | [wi-14] |

What changed between the two designs: scope moved from a list of commit SHAs to a whole project, the subject from "reader and commit author" to the requesting user, and lifetime from 60 seconds to 5 minutes (inferred by comparing [mr-269605] with [mr-272258]). The route snapshot refresh for it was also closed ([router]).

## 7. Data model

The storage schema is private. What follows is the visible surface.

### Links

- A link joins one commit SHA to one session reference under a repository, written by an authenticated author. The uniqueness tuple is "(repository, author, client_ref, sha)"; a repeat "is refused; the first link stands" ([mr-282894]).
- `client_ref` is a client-chosen reference. GitLab's own writer uses `duo:<workflow id>` ([mr-282894]). The reference of a session captured by the push hook is not shown anywhere public.
- `link_only: true` writes a link with no transcript ([mr-282894]). The transcript of a Duo session stays in GitLab; GitRegister only knows the link (inferred).
- Sessions and commits are many to many: the lookup returns several sessions per SHA, and one workflow is linked to several SHAs ([mr-282894]).
- "Links live under the repository the input was pushed to: the fork, for a fork MR." ([mr-282894])
- "a Gitregister link is authenticated, not validated, so it may name a session of another project" ([mr-282894]). Readers filter such links themselves.
- Copying a link to a rewritten commit as another user creates "a second Gitregister session for the same Duo session, hence dedupe by client_ref" ([mr-282894]). So a link-only record is itself a session row (inferred).

### AgentSession contract v1

The read model the viewer consumes. "The viewer reads contract v1 and never asks where the session came from." ([epic]) The fixture `ee/spec/fixtures/agent_session_demo/gitregister_agent_session.json` in [mr-257646], complete:

```json
{
  "contractVersion": 1,
  "id": "0198d000-0000-7000-8000-000000000001",
  "title": "Issue #1: add a Clear completed action",
  "status": "finished",
  "statusLabel": "Finished",
  "provider": {
    "kind": "claude-code",
    "label": "Claude Code",
    "agent": "Claude Code",
    "model": "claude-fable-5-1",
    "client": "cli",
    "version": "2.1.284"
  },
  "actor": null,
  "startedAt": "2026-09-29T17:38:17.950Z",
  "endedAt": "2026-09-29T17:39:13.009Z",
  "summary": null,
  "links": [
    { "type": "commit", "ref": "__SHA__", "title": null, "url": null }
  ],
  "metrics": { "steps": 3, "tokens": 37043, "costUsd": null, "activeDurationMs": 55059 },
  "transcript": [
    {
      "id": "64c12d0f-4612-4099-9024-6b1f6219670a",
      "kind": "prompt",
      "at": "2026-09-29T17:38:18.655Z",
      "actor": null,
      "text": "Pick up issue #1 and open a merge request.",
      "tool": null,
      "subType": null
    },
    {
      "id": "1a8b7a71-0f43-4e6b-9d0e-2b6a3a2b0c11",
      "kind": "tool",
      "at": "2026-09-29T17:38:23.100Z",
      "actor": null,
      "text": "",
      "tool": {
        "name": "Bash",
        "args": { "command": "glab issue view 1" },
        "summary": "glab issue view 1",
        "result": "title: Add a \"Clear completed\" action",
        "status": "success"
      },
      "subType": null
    },
    {
      "id": "d7c0f3c2-6f58-4c2a-8f7a-0a7c1b9d2e33",
      "kind": "response",
      "at": "2026-09-29T17:39:12.000Z",
      "actor": null,
      "text": "Merge request opened.",
      "tool": null,
      "subType": null
    }
  ],
  "access": { "level": "full", "reason": "local", "transcriptAvailable": true, "redacted": [] },
  "origin": { "adapter": "gitregister", "nativeId": "0198d000-0000-7000-8000-000000000001", "url": null }
}
```

Field notes, all from [mr-257646]:

| Field | Notes |
| --- | --- |
| `id` | A UUID; the route accepts "UUID-or-numeric" ids, numeric ones being Duo workflows. The sample has the UUID version 7 layout (inferred from its digits) |
| `provider` | `kind`, `label`, `agent`, `model`, `client`, `version`; a second fixture is a Cursor IDE session |
| `actor` | `null` from GitRegister. GitLab overlays `{name, username, avatarUrl, url, ai}` taken from the author of the first linked commit |
| `links` | Entries `{type, ref, title, url}`; `type` is `commit` from the server, and GitLab adds `mergeRequest` entries |
| `metrics` | `steps`, `tokens`, `costUsd`, `activeDurationMs` |
| `transcript[]` | `id`, `kind`, `at`, `actor`, `text`, `tool`, `subType` |
| `transcript[].kind` | `prompt`, `tool`, `response` in the fixture; GitLab's Duo mapping also emits `step` |
| `transcript[].tool` | `name`, `args`, `summary`, `result`, `status`; statuses in the Duo mapping are `pending`, `success`, `failure`, `cancelled`, `unknown` |
| `access` | `level`, `reason`, `transcriptAvailable`, `redacted`. "The server's own `access` block is discarded." GitLab recomputes it |
| `origin` | `adapter`, `nativeId`, `url` |
| missing | "That contract carries no remote URL", so the session does not say which repository or project it belongs to |

### Access tiers in the viewer POC

A demonstration policy on the GitLab side, not GitRegister's authorisation: "This is a **demo policy for the prototype**, not the product's authorisation model." ([mr-257646])

| Viewer | Level | `access.reason` |
| --- | --- | --- |
| Has `read_duo_workflow` on the workflow | `full` | `read_duo_workflow` |
| Is the fixture's actor | `full` | `session_owner` |
| Has `read_agent_artifacts` on the project (Owner, Auditor, custom roles; Ultimate) | `full` | `read_agent_artifacts` |
| Any other member who can read the project | `summary` | `project_member` |
| Everyone else, unknown id, flag off, wrong environment | 404 | |

- "The server decides the tier and redacts before the JSON leaves. The client can only narrow what it shows, never widen it." ([mr-257646])
- `Redaction.apply` "is the one place that empties `transcript` and writes `access: { level, reason, transcriptAvailable, redacted }`"; at summary level `transcript` is `[]` and `redacted` is `["transcript"]` ([mr-257646]).
- "404 for 'forbidden' mirrors the GraphQL resolver's `WORKFLOW_NOT_FOUND`, so the endpoint never confirms that a session exists." ([mr-257646])
- The client computes `effectiveTier = min(requested, access.level)`, "But that is defence in depth; the guarantee is that a summary viewer's response contains zero transcript entries on the wire" ([mr-257646]).
- Project hint: because the contract carries no remote URL, "the surface sends the project it is showing as `?project=`. The endpoint accepts it only when that project contains one of the session's commits"; "A fork sharing the commit could satisfy the hint, so this is a demo mechanism until sessions carry a project." ([mr-257646])

This tier model and the merged token model disagree: the POC lets a session's owner and ordinary members see something, while the merged `read` action is limited to Owner, auditor and security manager (inferred by comparing [mr-257646] with [mr-272258]).

## 8. Client side

Known:

- The backend list in the epic starts with "capture hooks https://gitlab.com/gitlab-org/gitregister/-/merge_requests/2" ([epic]). The first captured agent was Claude Code: the epic shows "A captured Claude Code session (source **Claude Code · Command line**, tokens and cost reported) rendered by the same drawer from a real commit trailer, served by the gitregister stack" ([epic]).
- A push hook mints a write token: "Mint a write token the way the push hook does: with a personal access token that has only the `write_repository` scope, on a project where you are a Developer or above, named by its full path" ([mr-272258]).
- The hook has its own blob size limit, which must not exceed the server's ([chart]).
- Externally captured sessions were found through a commit trailer: "`Commit#agent_session_id` returns the id from an `Agent-Session:` (or `Duo-Session:`) trailer and GraphQL exposes it as `agentSessionId`" ([mr-257646]).
- An install runbook existed at `gitlab-org/gitledger` MR 5 ([mr-257646]); private.

Unknown: the hook's name and language, how it is installed, which agents it captures besides Claude Code, where it buffers transcripts before a push, whether it redacts secrets, what it does offline or when the upload fails, and whether it blocks the push. The epic mentions "design docs for storage, linking, auth and scanning" ([epic]), so some scanning is designed, but nothing about it is public.

## 9. Commit linking and lineage (POC)

All of this section is from [mr-282894], an open draft marked "Not for merge" that implements the proposal of the non-public work item 642809. It links GitLab Duo sessions, not externally captured ones.

**Write path.**

1. Session start installs two Git hooks in the agent's sandbox through `core.hooksPath`. `commit-msg` adds `Co-authored-by: GitLab Duo <duo@gitlab.com>` and `Duo-Session: <workflow id>` trailers. `post-commit` reports the new SHA with `curl -fsS --max-time 5` and `|| true`: "Never blocks or fails the commit".
2. The report goes to GitLab, not GitRegister: `POST /api/v4/ai/duo_workflows/workflows/:id/commits` with `commit_sha` (40 or 64 hex digits), answering 202 with an `outcome` of `accepted` or `no_gitregister`. The caller must be the session's user or its service account, and "A session-bound token may only report for its own session".
3. `LinkWorker` writes the link once the commit exists in the project repository. "The SHA may not be pushed yet when the session reports it, so the job re-enqueues itself until the commit is in the project's repository, then gives up." Waits: `WAIT_FOR_PUSH = [1.minute, 5.minutes, 15.minutes, 1.hour, 6.hours]`.
4. If the commit's MR merged in the last 24 hours, the worker re-runs merge-result linking, because "A link can land after its MR merged".

**The trailer.** "the link is written server-side; the trailer is kept as a human-readable marker only; its value is the bare id". Before the POC the trailer held the session URL, and `Commit#has_agent_session?` exposed only a boolean ([mr-257646]). The existing trailer reader sits behind the `commit_agent_sessions` flag ([mr-282894]).

**History rewrites.** A link names an exact SHA, so each rewrite needs handling:

| Operation | Handling in the POC |
| --- | --- |
| Squash, merge commit, fast-forward | `LinkMergeResultWorker` copies the links of the MR's input commits onto `squash_commit_sha`, `merge_commit_sha`, `merged_commit_sha` |
| Rebase on merge, merge train | The same worker also covers commits in `p_generated_ref_commits`: "Commits rewritten by auto-rebase or a merge train exist in no diff" |
| Rebase from the MR page | `RebaseService` pairs old and new SHAs: "Positional pairing when the rebase kept every commit, patch-id otherwise (one Gitaly call per commit, so bounded)"; `MAX_PAIRED_COMMITS = 50` |
| Cherry-pick in GitLab | "the pick has one source and one result, so the link copy is a straight (source sha to new sha) write" |
| Amend in the agent sandbox | The `post-commit` hook fires again: "Amends report the new SHA too" |
| Fork MR | Read under the source project, written under the target; foreign sessions accepted only inside the page's fork network |
| Outage | `BackfillMergeLinksWorker` re-runs merge linking for MRs merged after a time; "Each run is idempotent (existing links answer 409 already_linked)" |
| Rebase, amend or filter on a developer machine | No handling visible (inferred) |

**Read path.** Two strategies, switched by `GITREGISTER_RESOLVE_AT_READ`:

- Resolve at read time (default): `CommitSessionsResolver` expands each requested SHA to "the SHA itself, plus the input commits of a merged MR it is the squash/merge/ff result of, or that rewrote it on merge", then looks each up under the repository it was pushed to.
- Exact-SHA only, "relying on LinkMergeResultWorker having written the result commits' links".

Afterwards `CommitSessionsFinder` drops sessions the viewer may not read (`read_duo_workflow`) and sessions claimed from an unrelated project.

**Failure behaviour.**

- Readers fail open: "a page never errors on Gitregister"; "any error yields no ids".
- Writers that "must not mistake 'unavailable' for 'no links' pass `fail_open: false`" and let Sidekiq retry (`retry: 5`).
- Cache key `gitregister_links:<project_id>:<sha>`, 5 minute TTL; "Negative results are cached too, else every unlinked commit is a request per page"; a timed-out batch is cached empty for 30 seconds; writers expire the key after a link.
- Circuit breaker `GitregisterLookup`: "Opens after half of 5+ calls fail inside a minute; stays open for a minute."

**Related.** An attribution-only header for MCP calls, `X-Gitlab-Agent-Session-Id`, ties tool calls to a `glab` session in the AI Governance feature; it is a different system from GitRegister ([mr-279313]). A session blame surface is tracked in GitLab work item 629586 ([mr-257646]).

## 10. Viewer

Epic 23968 (closed) defines the viewer; scope is "the plugin and the viewer. Not here: wiring each surface to call it (one follow-up per surface), the Duo side panel, and the server." ([epic])

| Feature | Description | Tracker |
| --- | --- | --- |
| Entry point | "One Vue plugin, `this.$agentSession.show(id, options)`, that opens a native drawer" | [epic] |
| Metadata block | "session id, user, status, started, last updated, agent, model, token cost, AI work time, steps" | [wi-7] |
| Log | The transcript, entry by entry | [wi-9] |
| Find in log | "matches highlighted in place, the active match stronger, a `1 of 4` counter and previous/next stepping" | [wi-10] |
| Kind filter | "multi-select, defaulting to **All types**"; a "Tool calls" filter is shown combined with find | [wi-9] |
| Loading skeleton | "attribute grid, then prompt, tool lines and response" | [wi-6] |
| Maximised | "taking the content column" | [wi-8] |
| Links | "the commits and merge requests it touched" plus a summary | [epic] |
| Tiers | "the session owner and audit roles see the transcript, project members a summary, everyone else nothing" | [epic] |
| Gating | "EE only, behind `agent_session_directive`" | [epic] |

- Needed from the backend: "a same-origin `GET <path>/:id` returning contract v1, with the path published on `gon`" ([epic]).
- The POC route `GET /-/agent_sessions/:id` exists in development and test only, behind `agent_session_mfe` ([mr-257646]).
- Surfaces sketched: the MR Sessions widget, note actions, a vulnerability row whose badge "opens the session that produced the fix", and "A blob view where selecting a line range lists the sessions that produced it" ([mr-257646]).
- Finding recorded there: "The MR page has no discovery surface for a summary viewer today", because the widget and note serialiser gate the session id on `read_duo_workflow` ([mr-257646]).
- Design target: the `new-scm` UX prototype; reference build: the native `GlDrawer` from MR 259746 and the port in MR 257285 ([epic]).

## 11. Deployment

**Chart.** `oci://registry.gitlab.com/gitlab-org/gitregister-helm-charts/charts/gitregister`, versions 0.1.0, 0.2.0 (adds `migrate.provision` and `database.vaultVersion`) and 0.3.0 (adds `service.loadBalancerSourceRanges`); `appVersion` equals the chart version; `kubeVersion >=1.23.0-0` ([chart]). Branch builds are versioned `0.0.0-<branch slug>` and go to the private registry; the chart "replaces the one Fairway generated" ([chart]). The Git repository of the charts project is empty; the charts live in its registry ([chart]).

**Objects.** "a Deployment and Service named `gitregister-server`, a ServiceAccount, a PodDisruptionBudget, a Job that runs the database migrations, and optionally an HPA, an Ingress, a metrics Service with a ServiceMonitor, and a CronJob for `gitregister-server sweep`" ([chart]).

| Value | Default | Note |
| --- | --- | --- |
| `replicas`, `autoscaling` | 1 replica; autoscaling off, 2-10 replicas at 80% CPU when on | |
| `resources` | requests 50m / 64Mi, limits 500m / 256Mi | Same for migrate, wait and sweep containers |
| `tmpSizeLimit` | 128Mi | `/tmp` is an emptyDir; the root filesystem is read-only |
| `probes` | startup: timeout 2, period 5, failures 30; liveness: 2, 10, 3; readiness: 2, 5, 2 | Startup and liveness on `/-/liveness`, readiness on `/-/readiness` |
| `terminationGracePeriodSeconds` | 60 | |
| `podSecurityContext`, `securityContext` | non-root, uid and gid 65532, `RuntimeDefault` seccomp, no privilege escalation, all capabilities dropped | |
| `service.type` | `ClusterIP` | "The Service exposes port 7788 only." |
| `metricsService`, `serviceMonitor` | off; scrape interval 30s | Port 9090 |
| `pdb` | on, `maxUnavailable: 1` | |
| `ingress` | off | |
| `migrate`, `waitForMigrations` | migrate on, `backoffLimit: 2`, `provision: false`; wait on, 300 s | Job `gitregister-migrate-<hash>`; init container |
| `sweep` | off, `subcommandAvailable: false`, schedule `0 * * * *` | Waiting on [wi-52] |

All values above are from [chart].

**Migrations.** The Job runs "in the same sync as the Deployment. It is not a hook: a PreSync hook blocks the first install, because the ServiceAccount and Secret it needs do not exist yet." New pods "stay in `Init` and the old pods keep serving" until the Job succeeds ([chart]).

**Secrets.** "The chart creates no Secrets." It references a database URL secret, an optional owner-role secret for the migrate Job, a LabKit Postgres secret, S3 credentials and image pull secrets by name ([chart]).

**Where it runs.** GitLab.com staging only ([argo-5153], [runbooks]); the staging configuration uses chart 0.3.0 since 22 Dec ([argo-5234]).

**Local development.** An opt-in fragment "deploys `gitregister-server` into its own `gitregister` namespace, with a Postgres database and an S3-compatible object store (RustFS). A Job applies the database migrations on every deploy, before the server rolls out. GitLab reaches it in-cluster through `GITREGISTER_URL`." "The chart and image are private, so the guide covers the registry login and pull secret they need." ([caproni], [wi-43])

## 12. Roadmap and open work items

The tracker is private; these numbers appear on public pages. Current state unknown.

| Work item | Topic | Cited by |
| --- | --- | --- |
| [wi-3] | Gaps between the demo and a product | [epic] |
| [wi-6], [wi-7], [wi-8], [wi-9], [wi-10] | Viewer: skeleton, metadata, maximised, log and kind filter, find in log | [epic] |
| [wi-14] | Per-commit capability (abandoned design) | [mr-269605] |
| [wi-29] | Token audience; authorship for headless callers | [mr-272258], [rollout] |
| [wi-35] | Referenced by the audience MR; topic not stated | [mr-272258] |
| [wi-36] | Client inside GitLab: "the in-process links client, per-commit caching and `read_duo_workflow` filtering" | [mr-282491] |
| [wi-41] | Delete | [mr-276588] |
| [wi-43] | Local development background | [caproni] |
| [wi-52] | `sweep` subcommand | [chart] |
| [wi-59] | Monitoring | [runbooks] |
| [wi-60] | Proxy route through Workhorse | [mr-277169] |
| [wi-61] | Access checks that minting skips | [mr-272258], [rollout] |
| [wi-84] | Links-only tokens | [mr-282491], [mr-282624] |

Other open threads: the storage decision ADR (GitLab work item 630783) and the micro-frontend platform epic 22314 ([epic], [mr-257646]); production rollout ("the production tenant is added with the rollout", [runbooks]); cleanup of the user flag, and of the project flag only once [wi-61] closes ([rollout]).

## 13. Known limitations and gaps

This list is the baseline to improve on. Each item is one sentence and its source.

- **L1. One forge.** Identity, permissions and tokens all come from a GitLab instance (`GITREGISTER_GITLAB_URL` is the "token issuer"), and no public artefact mentions GitHub or any other host ([chart], [mr-272258]) (the absence is inferred).
- **L2. Heavy footprint.** Any use needs a running server, a PostgreSQL database and an object store ([chart], [caproni]).
- **L3. No local or offline mode.** Upload needs a token that GitLab mints and that lives at most 5 minutes, so nothing works without the instance ([mr-272258]) (inferred).
- **L4. Humans only.** "bots and service accounts are refused until authorship for headless callers is decided", which excludes CI and autonomous agents ([mr-272258]).
- **L5. Composite identities refused.** "a composite identity (a Duo agent acting for a user) is refused" ([mr-278823]).
- **L6. All-or-nothing reads.** "A read token covers every transcript recorded for the project"; there is no per-session, per-author or per-commit read scope ([mr-272258]).
- **L7. Authors cannot read their own uploads.** Write is Developer and above, but read is Owner, auditor and security manager only ([mr-272258], [mr-277427]).
- **L8. No summary tier in the shipped model.** The two-tier read exists only as a development-only "demo policy for the prototype" ([mr-257646]).
- **L9. No deletion.** The token action for delete closed unmerged, so a leaked secret in a transcript cannot be removed through the public design ([mr-276588]).
- **L10. No garbage collection yet.** `sweep`, which removes deleted repositories' rows and objects, is not available as of chart 0.3.0 ([chart]).
- **L11. No retention policy visible.** No setting for expiry or retention appears in the chart ([chart]) (inferred from absence).
- **L12. Links are not validated.** "a Gitregister link is authenticated, not validated, so it may name a session of another project" ([mr-282894]).
- **L13. Links break on rewrite.** A link names an exact SHA, so squash, rebase, merge train and cherry-pick each need separate copying code in Rails ([mr-282894]).
- **L14. Lineage only for rewrites GitLab performs.** Nothing visible handles a rebase, amend or filter done on a developer machine ([mr-282894]) (inferred).
- **L15. Bounded and heuristic rebase pairing.** Pairing is positional or by patch-id and is skipped above 50 commits ([mr-282894]).
- **L16. Lineage is a proof of concept.** The whole commit-linking design is an open draft marked "Not for merge" ([mr-282894]).
- **L17. First write wins.** A repeat of the same tuple is refused with 409 and "the first link stands"; no update is shown ([mr-282894]).
- **L18. Sessions carry no repository.** "That contract carries no remote URL", so the viewer needs a project hint that "A fork sharing the commit could satisfy" ([mr-257646]).
- **L19. Token minting skips Git access checks.** It does not run "the group's SSO session for Git activity and the enabled Git protocols" ([rollout]).
- **L20. Eventual visibility.** Lookups are cached for 5 minutes including negatives, and readers fail open, so a link can be missing from a page without an error ([mr-282894]).
- **L21. Only Duo references are read back.** GitLab's lookup keeps `client_ref` values of the form `duo:<digits>` and drops the rest ([mr-282894]).
- **L22. No public route.** The Workhorse proxy closed unmerged, so clients have no documented way to reach the server through the GitLab host ([mr-277169], [argo-5232]).
- **L23. Not in production.** Staging tenant only, with both flags off by default ([runbooks], [flags]).
- **L24. Viewer not shipped for these sessions.** The endpoint that serves a GitRegister session to the drawer is routed in development and test only ([mr-257646]).
- **L25. Blob size cap tied to pod memory.** One blob is at most 32 MiB by default and "below 128Mi the budget cannot hold one largest blob" ([chart]) (the 32 MiB figure is inferred).
- **L26. No integrity evidence visible.** Contract v1 has no content hash, signature or chain field, and no public text describes tamper evidence ([mr-257646]) (inferred from the fixture).
- **L27. The commit holds no durable pointer.** The trailer is "a human-readable marker only", so a clone taken off the instance cannot find its sessions ([mr-282894]) (the consequence is inferred).
- **L28. Closed and unlicensed.** Source, API specification, client hook and tracker are private and no licence is stated ([chart]).
- **L29. Capture coverage unknown and narrow in evidence.** Only a Claude Code session and a Cursor fixture appear in public material ([mr-257646], [epic]).
- **L30. Operational ownership open.** "owning team still to be decided", and logs are not yet searchable ([runbooks]).

## 14. Unknowns

Not public, and not to be guessed:

1. The Postgres schema, the object key layout, and whether blobs are content addressed.
2. The upload protocol for transcripts: endpoints, bodies, chunking, compression, idempotency and the meaning of `/blobs/<id>` and `/repository`.
3. The raw stored format, and how it relates to contract v1 (which looks like a read model).
4. The client: hook names, installation, supported agents, buffering, retry, behaviour when offline, and whether a failed upload blocks a push.
5. Secret scanning and redaction: designed ("scanning" design doc), behaviour unknown.
6. Retention, deletion semantics and what `sweep` treats as a deleted repository.
7. Encryption at rest and any integrity mechanism.
8. Server-side limits other than blob size, in-flight bytes and connections; rate limits; pagination.
9. Error body format and the full set of status codes.
10. How a session spanning several repositories is recorded.
11. How `author` in the uniqueness tuple is derived (the token subject is our inference).
12. ADR numbering and content beyond the one citation "ADR-0006" ([caproni]).
13. Whether the flags are enabled for any user or project today ([rollout]).
14. Plans for self-managed GitLab, pricing tier, and any support for other forges.

<!-- Sources -->

[chart]: https://gitlab.com/gitlab-org/gitregister-helm-charts
[job]: https://job-boards.greenhouse.io/gitlab/jobs/8976624002
[epic]: https://gitlab.com/groups/gitlab-org/-/epics/23968
[rollout]: https://gitlab.com/gitlab-org/gitlab/-/work_items/641003
[flags]: https://docs.gitlab.com/administration/feature_flags/list/
[caproni]: https://gitlab.com/gitlab-org/gitlab-caproni/-/merge_requests/249
[runbooks]: https://gitlab.com/gitlab-com/runbooks/-/merge_requests/12325
[router]: https://gitlab.com/gitlab-org/cells/http-router/-/merge_requests/1524
[argo-5153]: https://gitlab.com/gitlab-com/gl-infra/argocd/apps/-/merge_requests/5153
[argo-5232]: https://gitlab.com/gitlab-com/gl-infra/argocd/apps/-/merge_requests/5232
[argo-5234]: https://gitlab.com/gitlab-com/gl-infra/argocd/apps/-/merge_requests/5234
[mr-257646]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/257646
[mr-264836]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/264836
[mr-269605]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/269605
[mr-272258]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/272258
[mr-276588]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/276588
[mr-277169]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/277169
[mr-277427]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/277427
[mr-278823]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/278823
[mr-279313]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/279313
[mr-282491]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/282491
[mr-282624]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/282624
[mr-282894]: https://gitlab.com/gitlab-org/gitlab/-/merge_requests/282894
[wi-3]: https://gitlab.com/gitlab-org/gitregister/-/work_items/3
[wi-6]: https://gitlab.com/gitlab-org/gitregister/-/work_items/6
[wi-7]: https://gitlab.com/gitlab-org/gitregister/-/work_items/7
[wi-8]: https://gitlab.com/gitlab-org/gitregister/-/work_items/8
[wi-9]: https://gitlab.com/gitlab-org/gitregister/-/work_items/9
[wi-10]: https://gitlab.com/gitlab-org/gitregister/-/work_items/10
[wi-14]: https://gitlab.com/gitlab-org/gitregister/-/work_items/14
[wi-29]: https://gitlab.com/gitlab-org/gitregister/-/work_items/29
[wi-35]: https://gitlab.com/gitlab-org/gitregister/-/work_items/35
[wi-36]: https://gitlab.com/gitlab-org/gitregister/-/work_items/36
[wi-41]: https://gitlab.com/gitlab-org/gitregister/-/work_items/41
[wi-43]: https://gitlab.com/gitlab-org/gitregister/-/work_items/43
[wi-52]: https://gitlab.com/gitlab-org/gitregister/-/work_items/52
[wi-59]: https://gitlab.com/gitlab-org/gitregister/-/work_items/59
[wi-60]: https://gitlab.com/gitlab-org/gitregister/-/work_items/60
[wi-61]: https://gitlab.com/gitlab-org/gitregister/-/work_items/61
[wi-84]: https://gitlab.com/gitlab-org/gitregister/-/work_items/84
