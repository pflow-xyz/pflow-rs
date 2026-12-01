#!/usr/bin/env bash
# Runs a compiled test binary (its first argument) with the rest of the
# arguments, under the environment the test target set. Lets one rust_test
# binary serve many per-net targets (//backends/cel), each with its own data
# and env, instead of compiling the same test source once per net.
set -euo pipefail
bin="$1"
shift
exec "$bin" "$@"
