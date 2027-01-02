#!/usr/bin/env bash
# publish-crates.sh: publish the workspace's crates to crates.io, in order.
#
#   scripts/publish-crates.sh --list      the crates, each after what it needs
#   scripts/publish-crates.sh             what would go up; publishes nothing
#   scripts/publish-crates.sh --publish   publish (after `cargo login`)
#
# The crates are every workspace member without `publish = false`. A crate that
# is already on crates.io at this version is skipped, so a run that stopped can
# be started again. A published version can never be replaced or deleted.
#
# --publish wants a clean tree at the commit tagged v<version>, and
# `make package-check` to have passed on it.
#
# crates.io limits how fast new names arrive: five at once, then one every ten
# minutes. When it says so, this waits and tries again.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

die() { printf 'publish-crates: %s\n' "$*" >&2; exit 1; }

# Name and version of each crate to publish, dependencies first. Dev-dependencies
# count when they carry a version, as cargo then keeps them in the package.
plan() {
    cargo metadata --format-version 1 --no-deps --locked | python3 -I -c '
import json, sys
crates = {p["name"]: p for p in json.load(sys.stdin)["packages"] if p["publish"] is None}
needs = {}
for name, p in crates.items():
    needs[name] = set()
    for d in p["dependencies"]:
        if "path" not in d or (d["kind"] == "dev" and d["req"] == "*"):
            continue
        if d["req"] == "*":
            sys.exit(name + ": its dependency " + d["name"] + " has no version")
        if d["name"] not in crates:
            sys.exit(name + " is published but needs " + d["name"] + ", which is not")
        needs[name].add(d["name"])
done = []
while len(done) < len(crates):
    ready = sorted(n for n in crates if n not in done and needs[n] <= set(done))
    if not ready:
        sys.exit("the crates need each other in a circle")
    done += ready
for n in done:
    print(n, crates[n]["version"])
'
}

on_crates_io() { # name version
    local code body
    body="$(curl -sS -w '\n%{http_code}' "https://index.crates.io/pf/lo/$1")" || die "cannot read the crates.io index"
    code="${body##*$'\n'}"
    case "$code" in
        200) grep -qF "\"vers\":\"$2\"" <<<"$body" ;;
        404 | 410 | 451) return 1 ;;
        *) die "crates.io index answered $code for $1" ;;
    esac
}

order="$(plan)"
case "${1:-}" in
    --list)
        cut -d' ' -f1 <<<"$order"
        exit 0
        ;;
    "") ;;
    --publish)
        version="$(head -n 1 <<<"$order" | cut -d' ' -f2)"
        [ -z "$(git status --porcelain)" ] || die "the tree has changes"
        git tag --points-at HEAD | grep -qx "v$version" || die "this commit is not tagged v$version"
        ;;
    *) die "unknown argument $1" ;;
esac

while read -r name version <&3; do
    if on_crates_io "$name" "$version"; then
        echo "$name $version is on crates.io"
        continue
    fi
    if [ "${1:-}" != --publish ]; then
        echo "$name $version would be published"
        continue
    fi
    log="$(mktemp)"
    until cargo publish --locked -p "$name" 2>&1 | tee "$log"; do
        # It may have gone up and only the wait for the index failed.
        if on_crates_io "$name" "$version"; then break; fi
        grep -qiE 'status 429|published too many' "$log" || die "$name did not publish; fix it and run this again"
        echo "crates.io asks for a pause; trying $name again in two minutes"
        sleep 120
    done
    rm -f "$log"
done 3<<<"$order"
