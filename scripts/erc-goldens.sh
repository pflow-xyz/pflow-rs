#!/usr/bin/env bash
#
# erc-goldens.sh — the Go reference outputs the ERC schemas and the Solidity
# generator are held to, and the lock that keeps them honest.
#
# Unlike go-pflow.lock (files copied byte-identical from go-pflow), these
# files do not exist upstream: they are written by the two small Go programs
# in scripts/erc-goldens/{go-pflow,bitwrap}/main.go, run inside a temporary
# worktree of each public repo at a committed revision:
#
#   go-pflow   github.com/pflow-xyz/go-pflow   codegen/solidity + examples/erc
#   bitwrap    github.com/stackdump/bitwrap-io solidity/ + erc/
#
# Each writes <Name>.schema.json (the schema as Go marshals it) and
# <Name>.sol (solidity.Generate); bitwrap also <Name>.production.sol
# (GenerateProduction). Schema JSON lands in
# crates/pflow-tokenmodel/tests/fixtures/erc/<origin>/ and Solidity in
# crates/pflow-solidity/tests/fixtures/<origin>/ (when that crate exists).
#
#   ./scripts/erc-goldens.sh check   every file still matches erc-goldens.lock
#                                    (offline, no Go, no checkouts)
#   ./scripts/erc-goldens.sh sync    regenerate from GO_PFLOW (default
#                                    ../go-pflow) and BITWRAP (default
#                                    ../bitwrap-io); needs `go`; refuses a
#                                    dirty checkout; runs each generator 3
#                                    times and refuses output that differs
#                                    between runs (Go map order).
#
# bitwrap's Combined.sol is NOT a golden: its parameter order comes from Go
# map iteration and changes run to run. sync drops it (the schema JSON is
# deterministic and kept).
#
# A failing check is never fixed by re-running sync (ROADMAP.md ground
# rule 1): re-sync only after a deliberate, understood upstream change.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOCK="$REPO_ROOT/erc-goldens.lock"
GO_PFLOW="${GO_PFLOW:-$REPO_ROOT/../go-pflow}"
BITWRAP="${BITWRAP:-$REPO_ROOT/../bitwrap-io}"
SCHEMA_DIR="crates/pflow-tokenmodel/tests/fixtures/erc"
SOL_DIR="crates/pflow-solidity/tests/fixtures"

die() { printf '%s\n' "$*" >&2; exit 1; }
sha() { sha256sum "$1" | cut -d' ' -f1; }

cmd="${1:-check}"

case "$cmd" in
check)
    [[ -f "$LOCK" ]] || die "erc-goldens.sh: no $LOCK"
    fail=0
    while read -r want path; do
        f="$REPO_ROOT/$path"
        [[ -f "$f" ]] || { echo "MISSING $path"; fail=1; continue; }
        got="$(sha "$f")"
        [[ "$got" == "$want" ]] || { echo "STALE $path (want $want, got $got)"; fail=1; }
    done < <(grep -vE '^\s*(#|$)' "$LOCK")
    [[ $fail -eq 0 ]] && echo "erc-goldens: all files match erc-goldens.lock"
    exit $fail
    ;;
sync)
    command -v go >/dev/null || die "erc-goldens.sh: sync needs go on PATH"
    tmp="$(mktemp -d)"
    trap 'git -C "$GO_PFLOW" worktree remove --force "$tmp/gp" 2>/dev/null || true; git -C "$BITWRAP" worktree remove --force "$tmp/bw" 2>/dev/null || true; rm -rf "$tmp"' EXIT

    run() { # origin checkout worktree gen-subdir copy-erc-sources
        local origin="$1" src="$2" wt="$3" sub="$4" copy_erc="$5"
        [[ -d "$src/.git" || -f "$src/.git" ]] || die "erc-goldens.sh: no git checkout at $src"
        git -C "$src" diff --quiet && git -C "$src" diff --cached --quiet \
            || die "erc-goldens.sh: $src has uncommitted changes"
        git -C "$src" worktree add -q --detach "$wt" HEAD
        mkdir -p "$wt/cmd/erc-goldens"
        cp "$REPO_ROOT/scripts/erc-goldens/$sub/main.go" "$wt/cmd/erc-goldens/"
        if [[ "$copy_erc" == yes ]]; then
            for f in "$wt"/examples/erc/*.go; do
                [[ "$(basename "$f")" == main.go ]] || cp "$f" "$wt/cmd/erc-goldens/"
            done
        fi
        for i in 1 2 3; do
            (cd "$wt" && GOFLAGS=-mod=mod go run ./cmd/erc-goldens "$tmp/$origin.$i") >/dev/null
        done
        rm -f "$tmp/$origin".*/Combined.sol "$tmp/$origin".*/Combined.production.sol
        diff -r "$tmp/$origin.1" "$tmp/$origin.2" >/dev/null && diff -r "$tmp/$origin.1" "$tmp/$origin.3" >/dev/null \
            || die "erc-goldens.sh: $origin output differs between runs"
        mkdir -p "$REPO_ROOT/$SCHEMA_DIR/$origin"
        cp "$tmp/$origin.1"/*.schema.json "$REPO_ROOT/$SCHEMA_DIR/$origin/"
        if [[ -d "$REPO_ROOT/crates/pflow-solidity" ]]; then
            mkdir -p "$REPO_ROOT/$SOL_DIR/$origin"
            cp "$tmp/$origin.1"/*.sol "$REPO_ROOT/$SOL_DIR/$origin/"
        fi
        git -C "$src" rev-parse HEAD
    }
    gp_commit="$(run go-pflow "$GO_PFLOW" "$tmp/gp" go-pflow yes)"
    bw_commit="$(run bitwrap "$BITWRAP" "$tmp/bw" bitwrap no)"

    {
        echo "# erc-goldens.lock — Go reference outputs for the ERC schemas and the"
        echo "# Solidity generator. Written by ./scripts/erc-goldens.sh sync; DO NOT"
        echo "# HAND-EDIT a listed file (see the script's header)."
        echo "#"
        echo "# source: github.com/pflow-xyz/go-pflow @ $gp_commit"
        echo "# source: github.com/stackdump/bitwrap-io @ $bw_commit"
        echo "#"
        echo "# <sha256>  <path in this repo>"
        (cd "$REPO_ROOT" && find "$SCHEMA_DIR" $( [[ -d "$SOL_DIR" ]] && echo "$SOL_DIR/go-pflow $SOL_DIR/bitwrap" ) \
            -type f \( -name '*.schema.json' -o -name '*.sol' \) | LC_ALL=C sort | while read -r p; do
            echo "$(sha "$p")  $p"
        done)
    } > "$LOCK"
    echo "erc-goldens: wrote $LOCK"
    ;;
*)
    die "usage: erc-goldens.sh check|sync"
    ;;
esac
