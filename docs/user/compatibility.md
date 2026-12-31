# Compatibility and evidence

Gitregister needs Git 2.34 or later. Tests use isolated repositories, synthetic sessions and local remotes. A test of one Git server cannot establish another server’s rules for custom refs. Ask the repository administrator about `refs/register/` before sharing.

## Systems

[Preview v0.1.0-preview.2](https://github.com/thehumanworks/gitregister/releases/tag/v0.1.0-preview.2) was built and tested on
[four GitHub-hosted runners](https://github.com/thehumanworks/gitregister/actions/runs/52983429203). Each runner extracted
the native archive outside the source tree, checked both command names
and Git help, and initialized GitRegister in a disposable repository.
On Linux x86-64 we also [installed the public preview](../plan/reports/M7-6-release.md#published-files-and-installation-checks)
with Packslip and Nix in clean containers. Live forge trials remain open.

| System | What this run exercised |
| --- | --- |
| Linux x86-64, kernel 6.18.64, overlayfs | Local Git 2.34.8 and 2.56.1, process and file-lock trials. The [Linux report](../plan/reports/M7-4-linux.md) separates the package, test and verification results. |
| Linux arm64 | Native archive and installation checks on Ubuntu 24.04 Arm64. |
| macOS arm64 | Native archive and installation checks on macOS 15. |
| macOS x86-64 | Native archive and installation checks on macOS 15 Intel. The binary flake works independently of the pinned Nixpkgs, which no longer supplies an Intel macOS SDK. |

On this Linux filesystem, releasing a lock immediately after starting a child let another file handle acquire it on the first try in all 24,000 trials. This checks lock inheritance on one filesystem. It says nothing about persistence after a power failure or locks on network mounts.

## Git versions

| Version | Local Git transport | Evidence |
| --- | --- | --- |
| Git 2.34.8 | tested | [Transport trial, “On Git 2.34.8”](../plan/reports/M4-0-transport-spike.md) and the tests below |
| Git 2.56.1 | tested | [Transport trial, facts 1–5](../plan/reports/M4-0-transport-spike.md) and the tests below |
| Other Git builds | not tested here | No claim of a particular result on another build |

## Operations under `refs/register/`

The numbered references identify the tests. An untested operation has no recorded trial for that transport or host.

| Transport and host | Create | Fetch | Concurrent update | Replace | Delete |
| --- | --- | --- | --- | --- | --- |
| Local bare repository over `file://` | tested 1, 2 | tested 1 | tested 3 | tested 2 | tested 2 |
| Local bare repository over a path | tested 4 | tested 4 | not tested | not tested | not tested |
| SSH command with a local stand-in | tested 5 | tested 5 | not tested | not tested | not tested |
| SSH to a live server | not tested | not tested | not tested | not tested | not tested |
| HTTPS to a live server | not tested | not tested | not tested | not tested | not tested |
| Live GitHub repository | not tested | not tested | not tested | not tested | not tested |
| Live GitLab repository | not tested | not tested | not tested | not tested | not tested |

1. [Transport scenes](../../tests/e2e/tests/transport.rs), `scene_two_clones_reach_the_remote_by_every_url`. One clone pushes a ledger ref and another reads it. The scene covers both SHA-1 and SHA-256 repositories.
2. [Transport trial tests](../../tests/e2e/tests/transport_spike.rs), `fact_03_a_session_ref_is_a_compare_and_swap`. A session ref is created, replaced and deleted with expected previous values.
3. [Transport trial tests](../../tests/e2e/tests/transport_spike.rs), `fact_05_one_of_two_ledger_pushes_wins_and_the_other_merges`. Concurrent writers race on the same ledger.
4. [Transport scenes](../../tests/e2e/tests/transport.rs), `over_a_path_a_level_says_what_goes` and `scene_two_clones_reach_the_remote_by_every_url`.
5. [Transport scenes](../../tests/e2e/tests/transport.rs), `over_ssh_a_level_says_what_goes` and `over_ssh_a_second_clone_reads`. The helper runs local Git programs. It cannot exercise a real server’s login, permissions or retention.

The [forge lookup](../../tests/e2e/tests/forge.rs) and [comment](../../tests/e2e/tests/forge_comment.rs) tests use simulated API responses. The [comment trial](../plan/reports/M5-10a-forge-comment.md) describes the local setup. No live GitHub or GitLab API result is implied.
