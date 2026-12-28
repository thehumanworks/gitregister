PACKET: M7-5e-forge-address
STATUS: done
REQS: REQ-FORGE-005, REQ-NFR-006

## What changed

- `crates/core/src/forge.rs`, `address` (point 1): one slash too many before the host of an `https` or `http` address is passed over, as `curl` does. Two or more give no host, and so does an empty host with ssh or Git's own protocol. `server_host`, which reads `GITHUB_SERVER_URL`, still takes no such address: Git is never given that one, and it says who gets `GITHUB_TOKEN`.
- `crates/core/src/forge.rs`, `Servers::with_port` and `address_in` (point 2): when a remote whose address has no web port is on the pipeline's GitLab server, and the pipeline names another port than the usual ones, the project is at that host with that port. `gitlab.com` and `github.com` never get one.
- Tests: `crates/core/tests/forge.rs`, `forge_comment.rs`, `tests/e2e/tests/forge.rs`.
- Nothing in `crates/cli` or `crates/host` had to change. They take the host from `Project`.

## What Git does (tried with 2.56.1 and 2.34.8 against a local server)

| Address | Git | gitregister before | now |
|---|---|---|---|
| `http:///<host>/g/p` (and `https:///`) | reaches the host | no host | this host and project |
| `http:////<host>/g/p` (and `https:////`) | refuses: "Unsupported number of slashes" | no host | no host |
| `ssh:///<host>/g/p` | starts ssh with an empty host | no host | no host |
| `git:///<host>/g/p` | looks up an empty name | no host | no host |

With `https:///` only the attempt to connect to the right host was seen, because the local server had no TLS.

## What reads the host of the project, and what it does now

All of this is about a remote with ssh in a pipeline whose `CI_SERVER_PORT` is not 443 or 80. Everywhere else nothing changes.

- **`curl`**: asks `https://<host>:<port>/api/v4/…`, and `GITLAB_TOKEN` goes there. Before, it went to the usual port.
- **`glab`**: gets `--hostname <host>:<port>`, as it did already for a remote of the web with a port. I did not try a real `glab`; the tests use the stand-in.
- **The count of hosts for `register.forge`**: the remote counts as `<host>:<port>`. Beside `https://<host>/…` these are two servers, so `register.forge` is refused there, as for two addresses of the web. This can only refuse more than before. Outside the pipeline the count is as before.
- **The number of the merge request (`forge comment`)**: still found, because host and port are compared with the same server.
- **Sentences and the text of the answer**: name `<host>:<port>`, which is who was asked.
- **`GITHUB_SERVER_URL` with the same host and port**: both name the server then, so it is not known, by the rule that exists. Before, only the host was compared and it was taken for the GitLab.

## Evidence

- gate: `scripts/gate fast`: `RESULT: PASS`, on the tree with both packets.
- end-to-end tests on the final code, all passed: `forge` 34, `forge_comment` 43, `export` 16.
- tests of `core`, all passed: `forge` 16, `forge_comment` 43, `forge_comment_properties` 26.
- tests that failed with the code from before:
  - point 1: `the_url_of_the_remote_says_which_forge_it_is`, `an_address_without_a_host_or_a_project_is_refused`, and end to end `an_address_with_a_slash_too_many_is_read_as_git_reads_it`
  - point 2: `a_remote_with_ssh_is_asked_at_the_port_of_the_pipeline` (in `core` and end to end, with `glab` and with `curl`) and `the_port_of_a_pipeline_of_gitlab_counts`
  - both: the property `a_token_goes_only_to_a_host_that_somebody_named`. It now makes addresses with three and four slashes, and pipelines with and without a port, also ones that claim `gitlab.com:8443` or `github.com:8443`.
- **One expectation of an existing test was changed.** `an_address_without_a_host_or_a_project_is_refused` had `https:///o/r` as an address without a host. Git reads it as the host `o`, so it is now "no path o". Addresses that Git does refuse took its place in the list.
- The first version of the property was itself wrong for a host that both kinds of pipeline name, and failed with the new code. I put its old rule for that case back; the product code did not change for it.
- mutation check in `forge.rs`, each line broken alone and put back; every one failed a test:
  - a public host gets the port of the pipeline; an address of the web gets it; a remote on any other host gets the pipeline's server; the count of hosts without the port: `a_remote_with_ssh_is_asked_at_the_port_of_the_pipeline` and the property
  - the host with its port not marked as one of the web: the same two and `the_port_of_a_pipeline_of_gitlab_counts`
  - every slash taken away: `an_address_without_a_host_or_a_project_is_refused` and the property
  - the slash taken away for ssh too: `an_address_without_a_host_or_a_project_is_refused`
  - `GITHUB_SERVER_URL` with three slashes taken: `the_server_of_a_pipeline_is_known`
- The builds ran with `CARGO_INCREMENTAL=0` and without debug information, as for M7-5f.

## Sentences for ARCHITECTURE section 5.11

- After "The URL that is read is the one Git fetches from": "One slash too many after `https://` or `http://` is passed over, as `curl` and so Git does; with two or more, and with an empty host in the other protocols, Git reaches nothing and there is no host."
- In place of "an address of ssh says nothing of a port and stands for the host with the usual one": "an address of ssh says nothing of a port. It stands for the pipeline's GitLab server with its port when it is on that host, and else for the host with the usual port."
- In place of "a remote with ssh has no web port, so for it the host alone decides": "a remote with ssh has no web port, so for it the host alone decides, and its API is asked at the pipeline's port. A public host never gets a port from the environment."

## Not done / known gaps

none

## Needs a decision

none

## Out-of-scope observations

- Git does not take a protocol in capital letters (`HTTP://…`: "'remote-HTTP' is not a git command"), and `address` does. No harm: such a remote does not work with Git at all.
