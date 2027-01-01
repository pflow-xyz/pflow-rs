#!/usr/bin/env bash
# package-check.sh: can the crates we publish be built from the packages alone?
#
#   scripts/package-check.sh          (make package-check)
#
# The crates are every workspace member without `publish = false`. In a
# throwaway copy of this tree:
#   1. `cargo package` them. cargo builds each from its own .crate, with the
#      others from a local registry overlay, so a file read from outside the
#      package fails here;
#   2. look at what is in each .crate: licence, readme, no Bazel file, size,
#      and that pflow-solidity carries pflow-cel's conformance vectors;
#   3. unpack them and run the tests they ship, outside the repository. Their
#      READMEs' examples are among them;
#   4. build two new projects on them only as unpacked. scripts/package-check/
#      main.rs: Solidity from the ERC-20 net, and every conformance vector
#      through pflow-cel. umbrella.rs: `pflow` as the only dependency, as a
#      reader of its page would add it;
#   5. run the packaged `pflow` command.
#
# It never publishes (scripts/publish-crates.sh does). Network: the crates.io
# index, and the third-party crates cargo has not downloaded yet.
#
# cargo prefers a published release to the overlay's crate of the same version,
# so a version that is already on crates.io cannot be checked. When the tree's
# version is, the copy (never the tree) gets the next free minor version and
# the script says so. PACKAGE_VERSION=x.y.z chooses the copy's version.
#
#   PACKAGE_CHECK_KEEP=1   keep the scratch directory and print where it is
#   PACKAGE_MAX_KB=1024    the largest .crate allowed (crates.io refuses 10 MB)
#
# The build is a cold one of every crate's dependencies, three times over. Run
# it on a build host, not on valoper.
set -euo pipefail

MAX_KB="${PACKAGE_MAX_KB:-1024}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

die() { printf 'package-check: %s\n' "$*" >&2; exit 1; }
say() { printf '\n== %s\n' "$*"; }

CRATES=()
while read -r c; do CRATES+=("$c"); done < <("$ROOT/scripts/publish-crates.sh" --list)
[ "${#CRATES[@]}" -gt 0 ] || die "no crates to publish"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/pflow-package-check.XXXXXX")"
if [ -n "${PACKAGE_CHECK_KEEP:-}" ]; then
    echo "scratch: $WORK (kept)"
else
    trap 'rm -rf "$WORK"' EXIT
fi
TREE="$WORK/tree"
PACKED="$WORK/target/package"
UNPACKED="$WORK/unpacked"
mkdir -p "$TREE" "$UNPACKED"

# ---- the copy ----
# Git's list of files when there is a repository, so an untracked file cannot
# make the check pass; everything but build output otherwise (an rsynced tree).
# tar keeps symlinks as symlinks.
cd "$ROOT"
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    git ls-files -z | tar --null --files-from=- -cf - | tar -xf - -C "$TREE"
else
    tar --exclude=./target --exclude=./.git --exclude='./bazel-*' -cf - . | tar -xf - -C "$TREE"
fi

# ---- the version ----
current="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$TREE/Cargo.toml")"
[ -n "$current" ] || die "no [workspace.package] version in Cargo.toml"

# 0 when crate $1 is on crates.io at version $2.
published() {
    local body code
    body="$WORK/index.json"
    code="$(curl -sS -o "$body" -w '%{http_code}' "https://index.crates.io/pf/lo/$1")" \
        || die "cannot read the crates.io index"
    case "$code" in
        200) grep -qF "\"vers\":\"$2\"" "$body" ;;
        404 | 410 | 451) return 1 ;;
        *) die "crates.io index answered $code for $1" ;;
    esac
}
any_published() {
    local c
    for c in "${CRATES[@]}"; do
        if published "$c" "$1"; then return 0; fi
    done
    return 1
}

version="${PACKAGE_VERSION:-$current}"
if any_published "$version"; then
    [ -z "${PACKAGE_VERSION:-}" ] || die "$version is already on crates.io: choose another PACKAGE_VERSION"
    major="${version%%.*}"
    minor="${version#*.}"
    minor="${minor%%.*}"
    while any_published "$version"; do
        minor=$((minor + 1))
        version="$major.$minor.0"
    done
    echo "$current is already on crates.io, so the copy is checked as $version"
fi
if [ "$version" != "$current" ]; then
    # The workspace's version, and what each path dependency asks for.
    sed -i.bak "/^\[workspace\.package\]/,/^\[/s/^version = \".*\"\$/version = \"$version\"/" "$TREE/Cargo.toml"
    sed -i.bak "/path = \"\.\.\/pflow/s/version = \"[^\"]*\"/version = \"$version\"/" "$TREE"/crates/*/Cargo.toml
    find "$TREE" -name 'Cargo.toml.bak' -delete
fi

# ---- 1. package ----
say "cargo package at $version"
args=()
for c in "${CRATES[@]}"; do args+=(-p "$c"); done
(cd "$TREE" && cargo package --target-dir "$WORK/target" "${args[@]}") 2>&1 | tee "$WORK/package.log"
if grep -E 'manifest has no|does not appear to exist' "$WORK/package.log"; then
    die "a manifest is missing something crates.io shows"
fi

# ---- 2. contents ----
say "contents"
for c in "${CRATES[@]}"; do
    crate="$PACKED/$c-$version.crate"
    [ -f "$crate" ] || die "no $crate"
    tar -xzf "$crate" -C "$UNPACKED"
    dir="$UNPACKED/$c-$version"
    kb=$(($(wc -c <"$crate") / 1024))
    raw=$(($(find "$dir" -type f -exec cat {} + | wc -c) / 1024))
    files=$(tar -tzf "$crate" | wc -l)
    printf '%-20s %5d KB packed, %5d KB unpacked, %3d files\n' "$c" "$kb" "$raw" "$files"
    [ "$kb" -le "$MAX_KB" ] || die "$c is $kb KB packed, over $MAX_KB KB"
    cmp "$ROOT/LICENSE" "$dir/LICENSE" || die "$c does not carry the licence"
    [ -s "$dir/README.md" ] || die "$c has no README.md"
    [ -z "$(find "$dir" -name 'BUILD*')" ] || die "$c carries a Bazel file"
    [ -z "$(find "$dir" -type l)" ] || die "$c carries a symlink"
done
cmp "$UNPACKED/pflow-solidity-$version/testdata/conformance.json" \
    "$UNPACKED/pflow-cel-$version/testdata/conformance.json" \
    || die "pflow-solidity's and pflow-cel's conformance vectors differ"

patches() { # $1 = the unpacked crates, relative to the manifest
    printf '\n[patch.crates-io]\n'
    local c
    for c in "${CRATES[@]}"; do printf '%s = { path = "%s%s-%s" }\n' "$c" "$1" "$c" "$version"; done
}

# ---- 3. the packaged tests ----
# Optimised, because the seeded walks are slow otherwise; overflow checks and
# debug assertions stay on, as in an ordinary `cargo test`.
{
    printf '[workspace]\nresolver = "2"\nmembers = ["pflow-*"]\n'
    printf '\n[profile.test]\nopt-level = 2\noverflow-checks = true\ndebug-assertions = true\n'
    patches ""
} >"$UNPACKED/Cargo.toml"
packaged_tests() { cd "$UNPACKED" && cargo test --workspace --target-dir "$WORK/target-tests"; }

# ---- 4. a new project ----
new="$WORK/new-project"
mkdir -p "$new/src" "$new/out"
cp "$ROOT/scripts/package-check/main.rs" "$new/src/main.rs"
{
    printf '[package]\nname = "new-project"\nversion = "0.0.0"\nedition = "2021"\npublish = false\n'
    printf '\n[workspace]\n\n[dependencies]\nserde_json = "1"\n'
    for c in pflow-core pflow-metamodel pflow-tokenmodel pflow-solidity pflow-cel; do
        printf '%s = "=%s"\n' "$c" "$version"
    done
    patches "../unpacked/"
} >"$new/Cargo.toml"
# ---- and one on the umbrella crate alone ----
umbrella="$WORK/umbrella"
mkdir -p "$umbrella/src"
cp "$ROOT/scripts/package-check/umbrella.rs" "$umbrella/src/main.rs"
{
    printf '[package]\nname = "umbrella"\nversion = "0.0.0"\nedition = "2021"\npublish = false\n'
    printf '\n[workspace]\n\n[dependencies]\npflow = "=%s"\n' "$version"
    patches "../unpacked/"
} >"$umbrella/Cargo.toml"

new_project() {
    cd "$1"
    cargo build --target-dir "$WORK/target-new" || return 1
    # A pflow crate with a source came from the registry, not from the packages.
    if grep -A2 '^name = "pflow' Cargo.lock | grep '^source'; then
        echo "the new project took a pflow crate from crates.io"
        return 1
    fi
    "$WORK/target-new/debug/$2" out
}

# The command, built from its package, on its README's example.
command_line() {
    cd "$WORK"
    cargo build -p pflow-cli --manifest-path "$UNPACKED/Cargo.toml" --target-dir "$WORK/target-new" || return 1
    local pflow="$WORK/target-new/debug/pflow"
    "$pflow" create sir --output sir.json || return 1
    "$pflow" validate sir.json >validate.json || return 1
    grep -q '"valid": true' validate.json || return 1
    "$pflow" simulate sir.json --time 100 --output results.json || return 1
    "$pflow" plot results.json --output plot.svg || return 1
    grep -q '<svg' plot.svg || return 1
    [ "$("$pflow" version)" = "pflow-rs version $version" ]
}

# Neither needs the other: run both, wait for both, report both.
say "the tests the packages ship, and new projects on the packages"
(packaged_tests) >"$WORK/tests.log" 2>&1 &
tests_pid=$!
{ (new_project "$new" new-project) && (new_project "$umbrella" umbrella) && (command_line) \
    && echo "pflow: create, validate, simulate and plot run"; } >"$WORK/new.log" 2>&1 &
new_pid=$!
failed=""
if wait "$tests_pid"; then
    grep '^test result' "$WORK/tests.log" | awk '{p += $4; i += $8} END {print "packaged tests: " p " passed, 0 failed, " i " ignored"}'
else
    cat "$WORK/tests.log"
    failed="$failed the packaged tests failed;"
fi
if wait "$new_pid"; then
    grep -E '^(solidity|pflow|umbrella)[^ ]*:|pflow-cel agrees' "$WORK/new.log"
else
    cat "$WORK/new.log"
    failed="$failed a new project failed;"
fi
[ -z "$failed" ] || die "$failed"

say "ok: ${#CRATES[@]} crates at $version package, and build and run from the packages"
