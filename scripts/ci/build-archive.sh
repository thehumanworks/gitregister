#!/usr/bin/env bash
# REQ-TOOL-003, REQ-INST-005: build and package both commands on the target host.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${1:?usage: build-archive.sh OUTPUT-DIRECTORY}
mkdir -p "$out"
metadata=$(cargo metadata --no-deps --format-version 1 --locked --offline)
version=$(jq -er '.packages[] | select(.name == "gitregister") | .version' <<<"$metadata")
target_dir=$(jq -er '.target_directory' <<<"$metadata")
tag=v$version
if [[ ${GITHUB_REF_TYPE:-} == tag ]]; then
    tag=${GITHUB_REF_NAME:?missing tag name}
    number=${tag#"v$version-preview."}
    if [[ $tag != "v$version" && ( $number == "$tag" || ! $number =~ ^[1-9][0-9]*$ ) ]]; then
        echo "Expected v$version or v$version-preview.N for this checkout." >&2
        exit 2
    fi
fi

case "$(uname -s)-$(uname -m)" in
    Linux-x86_64)  platform=linux-x64; target=x86_64-unknown-linux-musl ;;
    Linux-aarch64) platform=linux-arm64; target=aarch64-unknown-linux-musl ;;
    Darwin-x86_64) platform=darwin-x64; target=x86_64-apple-darwin ;;
    Darwin-arm64)  platform=darwin-arm64; target=aarch64-apple-darwin ;;
    *) echo "Use an arm64 or x86-64 macOS or Linux host." >&2; exit 2 ;;
esac

# Rust includes the linker and static C runtime for these Linux targets.
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
GITREGISTER_REV=$(git rev-parse HEAD)
export GITREGISTER_REV
if [[ -n $(git status --porcelain -- Cargo.toml Cargo.lock crates) ]]; then
    echo "Build from a clean checkout so the version identifies the source." >&2
    exit 2
fi
cargo build --release --locked --offline -p gitregister --bins --target "$target"

bin="$target_dir/$target/release"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
prefix="$work/gitregister"
mkdir -p "$prefix/bin"
install -m 755 "$bin/gitregister" "$bin/git-register" "$prefix/bin/"
"$bin/gitregister-man" "$prefix/share/man/man1"
for command in gitregister git-register; do
    test "$("$prefix/bin/$command" --version)" = "gitregister $version ($GITREGISTER_REV)"
    if [[ $platform == linux-* ]]; then
        headers=$(readelf -l "$prefix/bin/$command")
        if [[ $headers == *INTERP* ]]; then
            echo "Expected a static Linux executable for $command." >&2
            exit 1
        fi
    fi
done
archive="$out/gitregister-$tag-$platform.tar.gz"
COPYFILE_DISABLE=1 tar -czf "$archive" -C "$work" gitregister
echo "Built $archive at $GITREGISTER_REV"
