#!/usr/bin/env bash
# REQ-TOOL-002, REQ-INST-005: package the verified native trees for Nix.
# Run from a checkout with the release tag and the downloaded workflow artifacts.
set -euo pipefail
tag=${1:?usage: nix-archives.sh TAG ARTIFACT-DIRECTORY}
dist=$(cd "${2:?missing artifact directory}" && pwd)
cd "$(dirname "$0")/../.."
if [[ ! $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-preview\.[1-9][0-9]*)?$ ]]; then
    echo "Expected a version tag such as v0.1.0-preview.1." >&2
    exit 2
fi
revision=$(git rev-parse --verify "refs/tags/$tag^{commit}")
project=github.com/thehumanworks/gitregister
platforms=(linux-x64 linux-arm64 darwin-x64 darwin-arm64)
args=()
for platform in "${platforms[@]}"; do
    args+=(--artifact "$dist/gitregister-$tag-$platform.tar.gz")
done
packslip verify "$dist/packslip.sigstore.json" "${args[@]}" --json \
    --issuer https://token.actions.githubusercontent.com \
    --identity "https://$project/.github/workflows/binaries.yml@refs/tags/$tag" |
    jq -e --arg project "$project" --arg version "${tag#v}" '
        .project == $project and .version == $version and
        .artifact_count == 4 and (.checked_artifacts | length) == 4
    ' >/dev/null

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/gitregister-nix"
for platform in "${platforms[@]}"; do
    case $platform in
        linux-x64) system=x86_64-linux ;;
        linux-arm64) system=aarch64-linux ;;
        darwin-x64) system=x86_64-darwin ;;
        darwin-arm64) system=aarch64-darwin ;;
    esac
    mkdir "$work/$system"
    tar -xzf "$dist/gitregister-$tag-$platform.tar.gz" -C "$work/$system"
    tree="$work/$system/gitregister"
    test -x "$tree/bin/gitregister"
    test -x "$tree/bin/git-register"
    test -s "$tree/share/man/man1/git-register.1"
    # nix-store --dump writes a NAR on both Ubuntu's Nix and newer versions.
    nix-store --dump "$tree" | xz --threads=1 -c > "$work/gitregister-$tag-$system.nar.xz"
    hash=$(nix --extra-experimental-features nix-command hash path --sri "$tree")
    jq -n --arg system "$system" --arg hash "$hash" '{($system): $hash}' >> "$work/hashes"
done
jq -sS --arg version "${tag#v}" --arg revision "$revision" \
    '{version: $version, revision: $revision, hashes: add}' "$work/hashes" > "$work/gitregister-nix/release.json"
cp nix/binary/{flake,packages}.nix "$work/gitregister-nix/"
# Normalize file metadata when regenerating the flake on another runner.
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --mode='u=rwX,go=rX' \
    -C "$work" -cf - gitregister-nix | gzip -n > "$work/gitregister-$tag-nix.tar.gz"
cp "$work/"*.nar.xz "$work/"*.tar.gz "$dist/"
cp "$work/gitregister-nix/release.json" nix/binary/
