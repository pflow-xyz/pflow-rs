#!/usr/bin/env bash
# Runs `forge test` on a Foundry project laid out from Bazel inputs, offline,
# with the pinned solc (MODULE.bazel): nothing is downloaded, nothing outside
# $TEST_TMPDIR is written. Used by //backends/solidity (docs/bazel.md).
#
#   forge_test.sh FORGE SOLC [--generate BIN] [--build-contracts DIR] DEST=SRC...
#
# DEST=SRC copies a runfile (file or directory) to DEST inside the project.
# --generate runs BIN with the project directory as its one argument first
# (pflow-solidity's `verify` example writes its own project that way).
# --build-contracts also runs `forge build --contracts DIR` before the tests.
set -euo pipefail

forge="$(realpath "$1")"
solc="$(realpath "$2")"
shift 2

project="${TEST_TMPDIR:?run under bazel test}/project"
rm -rf "$project"
mkdir -p "$project"

generate=""
build_contracts=""
while [ $# -gt 0 ]; do
  case "$1" in
    --generate) generate="$2"; shift 2 ;;
    --build-contracts) build_contracts="$2"; shift 2 ;;
    *=*)
      dest="${1%%=*}"
      src="${1#*=}"
      mkdir -p "$project/$(dirname "$dest")"
      cp -RL "$src" "$project/$dest"
      shift ;;
    *) echo "forge_test.sh: bad argument $1" >&2; exit 2 ;;
  esac
done

if [ -n "$generate" ]; then
  "$generate" "$project"
fi

# A clean HOME so forge reads no ~/.foundry config and writes no cache there;
# FOUNDRY_SOLC overrides the toml's solc_version with the pinned binary.
export HOME="$TEST_TMPDIR/home"
mkdir -p "$HOME"
export FOUNDRY_OFFLINE=true
export FOUNDRY_SOLC="$solc"
export NO_COLOR=1

if [ -n "$build_contracts" ]; then
  "$forge" build --root "$project" --contracts "$build_contracts"
fi
exec "$forge" test --root "$project"
