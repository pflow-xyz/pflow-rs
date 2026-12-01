# Bazel in pflow-rs

Part 2 of the design in go-pflow's `docs/bazel.md` (the naming, the data flow,
the ontology target, `make verify` as the wrapper). This page says what is
built here and what is not yet.

Cargo stays primary: Cargo.toml and Cargo.lock are the source of truth,
`cargo test --workspace` and the CI jobs that run it are unchanged, and nothing
here builds only under Bazel. Bazel adds hermetic per-target builds and tests,
one per canonical standard x backend, so a change to one standard re-verifies
only what depends on it and the rest comes from cache.

## Setup

- `MODULE.bazel`: rules_rust 0.75.0, Rust 1.99.1 (pflow-cosmwasm's and
  pflow-solana's `rust-toolchain.toml`; the same line in every Rust repo of the
  graph, so actions share remote-cache keys), Bazel 7.6.1 (`.bazelversion`, as
  go-pflow). Third-party crates come from Cargo.lock through crate_universe
  (`crate.from_cargo`, every workspace member listed, as it requires) into
  the hub `@pflow_rs_crates`. `cargo-bazel-lock.json` (its `lockfile`) is the
  rendered resolution: rules_rust 0.75 requires one of a crate_universe in a
  non-root module, so it is what lets a module that `bazel_dep`s pflow_rs
  build this repo's Rust targets (below, "Downstream"). rules_rust's digest
  does not cover Cargo.lock, so `make bazel-lock-check` (CI's first `bazel`
  step) repins (`make bazel-repin`: `CARGO_BAZEL_REPIN=1 bazel mod tidy`,
  deterministic and host-independent) and fails on any change; after a
  Cargo.lock or member Cargo.toml change, run `make bazel-repin` and commit
  `cargo-bazel-lock.json`. `MODULE.bazel.lock` records the other extensions
  (with a lockfile, rules_rust reports the crate extension reproducible, so
  it is not in it), and CI runs with `--lockfile_mode=error`. Any local
  `bazel` run refreshes it; commit it.
- `.bazelrc`: Bzlmod only, a per-repo disk cache, `--config=remote` for
  `bazel.stackdump.com` (read-only unless CI pushes), and `--config=gir`, the
  resource cap for a shared laptop (6 jobs, 40% of RAM, half the cores). A
  gitignored `user.bazelrc` turns it on per machine:

      startup --host_jvm_args=-Xmx2g
      build --config=gir

- `bazel/rust.bzl`: `workspace_crate` (library + unit tests),
  `integration_test` (one `tests/<name>.rs`, as cargo builds it),
  `example_binary`. Tests read fixtures through `env!("CARGO_MANIFEST_DIR")`;
  the macros set it to the package path, relative to the test's runfiles root,
  where the declared `data` is. `WORKSPACE_VERSION` is Cargo's
  `[workspace.package] version` (rules_rust's `CARGO_PKG_VERSION`, which the
  contract manifests carry), held equal by `//bazel:version_test`.

## Covered

BUILD files exist for pflow-core and pflow-metamodel (library and unit tests;
metamodel's integration tests need pflow-parser), and for pflow-tokenmodel,
pflow-cel, pflow-solidity and pflow-contract-manifest, with every integration
test but `pflow-solidity/tests/forge.rs` (its Foundry run is
`//backends/solidity:erc_examples_test`, with the pinned forge). The other 23
workspace crates are listed in MODULE.bazel for crate_universe but have no
targets yet; cargo covers them. `pflow-solidity/tests/standards.rs`'s forge
test skips under Bazel (no forge on PATH) because the per-standard targets
below run the same project.

## The matrix

`standards/standards.bzl` holds the 14 names of `standards::all()`
(`STANDARDS`), the 12 legacy nets the vectors keep (`LEGACY_NETS`, as in
go-pflow's `cel/conformance.bzl`) and the OpenZeppelin differential's 4
(`DIFFERENTIAL`). Every matrix target is tagged `std:<Name>` and
`backend:<backend>`.

| Label | What |
|---|---|
| `//standards:<Name>` | that standard's slice of `crates/pflow-tokenmodel/testdata/standards.json` (format, version, the entry; `:split`, by `examples/standards_split.rs`) |
| `//standards:all`, `:standards_json` | every slice; the whole dump |
| `//standards:<Name>_verify` | every backend's targets for it here |
| `//backends/cel:<Name>_conformance` | pflow-cel on that net's slice of `conformance.json` (`:split`, by `pflow-cel/examples/conformance_split.rs`); legacy nets as `:<slug>_conformance` (`go_pflow_ERC20Token`) |
| `//backends/solidity:<Name>_codegen` | `src/<Name>.sol`, `test/<Name>Harness.sol`, `test/<Name>.conformance.t.sol` (+ `.differential.t.sol`), from `//standards:<Name>` and its vectors slice (`pflow-solidity/examples/emit_standard.rs`) |
| `//backends/solidity:<Name>_conformance` | `forge test` on a project of just those files: the contract against its vectors |
| `//backends/solidity:<Name>_test` | `forge test`: the OpenZeppelin 5.1.0 differential (Ownable, AccessControl, AccessControlEnumerable, ERC20, ERC721, ERC1155) |
| `//backends/solidity:views_test`, `:wrappers_test` | the cross-standard OpenZeppelin tests, over only the contracts they import |
| `//backends/solidity:erc_examples_test` | the ERC example contracts and their harness tests (`make verify-solidity`'s first half) |
| `//crates/pflow-cel:conformance_fresh` | the committed `conformance.json` is what `gen_conformance` writes (the CI step `gen_conformance \| cmp`) |
| `//manifests:all` | the committed contract manifests, for the ontology's contract graph |

Both splits fail the build when `standards.bzl` and the file differ, and both
files are held to `standards::all()` by cargo's own tests
(`dump_is_committed`, `conformance_fresh`), so a new standard cannot go
unverified here: add it to `STANDARDS`. `emit_standard` fails when the
standards slice it is given is not what `standards::all()` gives for that id,
and when `DIFFERENTIAL` and `differential::covered()` differ.

What keeps the targets independent:

- A slice holds only its net (no `about`, no other net), so editing one
  standard changes one slice.
- `//backends/cel:<Name>_conformance` runs one compiled
  `//crates/pflow-cel:conformance_vectors_test` binary (`bazel/run_with_env.sh`)
  on its slice; that binary carries no data, or the whole file would be an
  input of every per-net target. `:conformance_vectors_all` runs it on the
  whole file.
- A generated conformance test names its slice in its header, not the whole
  file's sha256 (`vectors::test_file_in`), so a new pin changes no standard's
  test.
- Each forge test lays out its own Foundry project in `$TEST_TMPDIR` from only
  its inputs.

Measured (gir, warm cache, `--config=gir`): renaming one ERC20 firing in
`conformance.json`, then

    bazel test //backends/... --test_tag_filters=backend:cel,backend:solidity
    Executed 2 out of 47 tests: 47 tests pass.
      //backends/cel:ERC20_conformance, //backends/solidity:ERC20_conformance

Over `//...` it is 6 of 67: those two plus the four whole-file checks
(`conformance_vectors_all`, the sha256 pins in pflow-cel, pflow-tokenmodel and
pflow-solidity's `standards_test`, `conformance_fresh`, the manifests), which
are meant to see every edit (and fail on a hand edit until the pins move).
The 14 `emit_standard` actions re-run too (pflow-solidity `include_str!`s the
whole file, so its tools relink), but only ERC20's outputs change, so only
ERC20's forge test runs.

## Hermetic or not

- Hermetic: the Rust toolchain and crates (rules_rust, sha256s from
  Cargo.lock), solc 0.8.28 (`http_file`, linux-amd64 and macosx-amd64,
  sha256 from binaries.soliditylang.org's list.json), Foundry v1.10.1
  (`http_archive`, linux_amd64 and darwin_arm64 release tarballs, sha256
  pinned here). forge runs with `FOUNDRY_OFFLINE=true`, `FOUNDRY_SOLC` set to
  the pinned solc and a fresh `HOME` (`bazel/forge_test.sh`), so it reads no
  user config and downloads nothing.
- Not hermetic: the test wrappers are `sh_test`s (`/bin/bash`, `cp`,
  `realpath` from the host); forge and solc are prebuilt dynamically linked
  binaries using the host's libc. On Apple silicon the solc is the amd64
  build under Rosetta (binaries.soliditylang.org ships no arm64 0.8.28).
  Only Linux x86_64 is exercised (gir, CI).

## `make verify`

`make verify` = `verify-cel` + `verify-solidity` (cargo, unchanged) + then
`verify-bazel`: `bazel test //...` when bazelisk or bazel is on PATH (skipped
with a note otherwise; `BAZEL=none` skips it). `make verify-bazel STD=ERC20`
filters by tag, `BACKEND=solidity` by package (`//backends/solidity/...`);
both together intersect. `make bazel-test` is CI's `bazel` job
(`bazel test --lockfile_mode=error //...`).

## Downstream

A module that `bazel_dep`s pflow_rs (pflow-cosmwasm, pflow-solana) can build
its Rust targets, `//crates/pflow-cel:conformance_split` and
`//backends/cel:split` among them: in a non-root module rules_rust takes
`cargo-bazel-lock.json` as it is, never repinning. Before it existed,
loading any pflow-rs package that builds Rust failed ("Transitive
crate_universe repositories must ship a `lockfile = ...`"), so pflow-cosmwasm
kept a copy of the splitter (`bazel/tools/conformance_split.rs`) and isolated
its crate extension (`use_extension(..., isolate = True)`,
`--experimental_isolated_extension_usages`). Both can go: build
`@pflow_rs//crates/pflow-cel:conformance_split` or use
`@pflow_rs//backends/cel:split` directly. The hub is `pflow_rs_crates` so a
consumer's own `crates` does not collide with it (crate_universe hub names
are global to the extension: "two crate universes with the same name in
different MODULE.bazel files"). Checked with a scratch module on
`local_path_override`: its own non-isolated `crates` hub, an isolated one,
and none all build both targets; pflow-rs at 35f827f (no lockfile, hub
`crates`) fails with the error above.

## Not done here

- **pflow-solana** (its phase-2 PR is still open): what applies, from
  go-pflow's design, once it lands. `//standards` and `standards.bzl` come
  through `bazel_dep(name = "pflow_rs")` + `git_override` at the Cargo rev, as
  in pflow-cosmwasm; `rust.bzl`'s pattern holds for its generator crate. The
  Anchor programs stay one `genrule` per standard (`<Name>_codegen` -> `.so`)
  around `cargo-build-sbf`, with platform-tools v1.57, Agave 4.1.2 and Anchor
  1.2.2 as sha-pinned `http_archive`s and the Anchor workspace's crates
  vendored and built `--offline`; that action is one monolithic cargo run,
  Linux x86_64 only (`target_compatible_with`), and not sandbox-proven. The
  LiteSVM parity tests (`<Name>_test`) and the vectors (`<Name>_conformance`,
  on `//backends/cel:vectors/<Name>.json`) are ordinary cacheable `rust_test`s
  over the `.so`.
- **Cross-repo wiring.** pflow-rs exports `//standards:*`,
  `//standards:standards.bzl`, the vectors slices
  (`//backends/cel:vectors/<Name>.json`) and `//manifests:all` publicly, so a
  consumer that depends on this module gets them by label once this lands on
  `main`. pflow-cosmwasm cannot `git_override` to its current pin (80a055f has
  no MODULE.bazel), so it keeps its committed copies for now; after merge,
  bump its Cargo rev and add the `bazel_dep` + `git_override` at the same
  commit, with a test that the two pins are equal.
- **Ontology regen** (ontology-pflow-xyz `//generated:contracts_ttl` over
  `@pflow_rs//manifests:all`): unchanged from the design; the manifests
  target it needs exists here now.
- go-pflow's `cel_go` aliases and its `http_archive` + `diff_test` of
  `cel/testdata/conformance.json` against this repo's file.
