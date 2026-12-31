# Record a session with a commit

## Install the binary preview

Install both `gitregister` and `git-register` with the manual pages. You need Git 2.34 or later. Choose one method. This preview has [open acceptance checks](../plan/COMPLETION.md). Use synthetic sessions for evaluation. The program reports the Cargo version `0.1.0` and the build commit. The preview label identifies this distribution.

### Packslip

With [Packslip](https://packslip.dev/docs/install/) installed, request the preview explicitly.

```sh
packslip install github.com/thehumanworks/gitregister --version 0.1.0-preview.2
export PATH="$HOME/.local/bin:$PATH"
git register --version
```

Packslip verifies the manifest and exports both commands. Run `git --version` to check the Git requirement if Packslip cannot detect it. Built-in help works with `git register help show`.

Packslip leaves the manual pages in the installation directory. To use `git register show --help` through Git, run the following with `realpath` available. To make this persistent, save the `PATH` export above and the first two lines below in your shell profile.

```sh
prefix=$(dirname "$(dirname "$(realpath "$(command -v git-register)")")")
export MANPATH="$prefix/share/man:${MANPATH:-}"
git register show --help
```

### Nix

This flake contains the install instructions and hashes. Nix fetches the prebuilt files for your system. With flakes enabled, run directly or add the commands to your profile.

```sh
package='https://github.com/thehumanworks/gitregister/releases/download/v0.1.0-preview.2/gitregister-v0.1.0-preview.2-nix.tar.gz'
nix run "$package" -- --version
nix profile add "$package"
```

Older Nix versions use `nix profile install` in place of `nix profile add`.

The main repository also exposes these binaries as `nix run github:thehumanworks/gitregister#gitregister-bin -- --version`. The release flake above avoids downloading the project tree.

### Download a native archive

| System | Arm64 | x86-64 |
|---|---|---|
| macOS | [Apple silicon](https://github.com/thehumanworks/gitregister/releases/download/v0.1.0-preview.2/gitregister-v0.1.0-preview.2-darwin-arm64.tar.gz) | [Intel](https://github.com/thehumanworks/gitregister/releases/download/v0.1.0-preview.2/gitregister-v0.1.0-preview.2-darwin-x64.tar.gz) |
| Linux | [Arm64](https://github.com/thehumanworks/gitregister/releases/download/v0.1.0-preview.2/gitregister-v0.1.0-preview.2-linux-arm64.tar.gz) | [x86-64](https://github.com/thehumanworks/gitregister/releases/download/v0.1.0-preview.2/gitregister-v0.1.0-preview.2-linux-x64.tar.gz) |

Check the download against [SHA256SUMS](https://github.com/thehumanworks/gitregister/releases/download/v0.1.0-preview.2/SHA256SUMS). Extract the archive into `~/.local/opt` so that `~/.local/opt/gitregister/bin` contains both executables. Run these commands and save the two exports in your shell profile to keep them.

```sh
export PATH="$HOME/.local/opt/gitregister/bin:$PATH"
export MANPATH="$HOME/.local/opt/gitregister/share/man:${MANPATH:-}"
gitregister --version
git register help show
```

The Linux executables are static. The macOS builds have no Apple Developer ID signature or notarization. The signed [Packslip bundle](https://github.com/thehumanworks/gitregister/releases/download/v0.1.0-preview.2/packslip.sigstore.json) verifies the native archives. Nix checks the unpacked contents against the hashes in the flake.

## Build from source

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
