#!/usr/bin/env bash
# check-version.sh: the workspace has one version, and it follows the git tags.
#
#   scripts/check-version.sh
#
# 1. Cargo.toml's [workspace.package] version, MODULE.bazel's module version,
#    bazel/rust.bzl's WORKSPACE_VERSION and mcp.json's version are the same.
# 2. A commit tagged vX.Y.Z has version X.Y.Z.
# 3. Any other commit has the version of the newest vX.Y.Z tag, or the next
#    patch, minor or major after it. v0.12.0 was tagged with Cargo at 0.3.0;
#    this is what stops that.
#
# Tags come from this clone, or from `origin` when the clone has none (CI
# checks out without them). To release: set the version here, run this, commit,
# then tag that commit.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
module=$(sed -n '/^module(/,/^)/s/^ *version = "\(.*\)",/\1/p' MODULE.bazel)
bzl=$(sed -n 's/^WORKSPACE_VERSION = "\(.*\)"/\1/p' bazel/rust.bzl)
mcp=$(python3 -c 'import json; print(json.load(open("mcp.json"))["version"])')
if ! [[ $cargo =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
  echo "check-version: Cargo.toml's workspace version is '$cargo', want X.Y.Z" >&2
  exit 1
fi
if [ "$module" != "$cargo" ] || [ "$bzl" != "$cargo" ] || [ "$mcp" != "$cargo" ]; then
  echo "check-version: Cargo.toml says $cargo, MODULE.bazel '$module', bazel/rust.bzl '$bzl', mcp.json '$mcp': make them equal" >&2
  exit 1
fi

release='^v[0-9]+\.[0-9]+\.[0-9]+$'
here=$(git tag --points-at HEAD | grep -E "$release" || true)
if [ -n "$here" ]; then
  if ! grep -qx "v$cargo" <<<"$here"; then
    echo "check-version: this commit is tagged $here, but its version is $cargo" >&2
    exit 1
  fi
  echo "version $cargo, tagged v$cargo"
  exit 0
fi

tags=$(git tag -l 'v*' | grep -E "$release" || true)
if [ -z "$tags" ]; then
  tags=$(git ls-remote --tags --refs origin 'v*' | sed 's|.*refs/tags/||' | grep -E "$release" || true)
fi
latest=$(sort -V <<<"$tags" | tail -1)
if [ -z "$latest" ]; then
  echo "check-version: no vX.Y.Z tag here or on origin" >&2
  exit 1
fi
IFS=. read -r major minor patch <<<"${latest#v}"
for next in "$major.$minor.$patch" "$major.$minor.$((patch + 1))" "$major.$((minor + 1)).0" "$((major + 1)).0.0"; do
  if [ "$cargo" = "$next" ]; then
    echo "version $cargo, newest tag $latest"
    exit 0
  fi
done
echo "check-version: the version is $cargo, but the newest tag is $latest: want that version or the next patch, minor or major" >&2
exit 1
