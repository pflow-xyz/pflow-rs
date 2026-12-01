#!/usr/bin/env bash
# Fails unless Cargo.toml's [workspace.package] version is rust.bzl's
# WORKSPACE_VERSION (what Bazel gives CARGO_PKG_VERSION).
set -euo pipefail
cargo="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$1")"
bzl="$(sed -n 's/^WORKSPACE_VERSION = "\(.*\)"/\1/p' "$2")"
if [ -z "$cargo" ] || [ "$cargo" != "$bzl" ]; then
  echo "Cargo.toml [workspace.package] version is '$cargo', bazel/rust.bzl WORKSPACE_VERSION is '$bzl': make them equal" >&2
  exit 1
fi
echo "version $cargo"
