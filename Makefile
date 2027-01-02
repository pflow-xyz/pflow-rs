# The npm package @pflow-xyz/pflow-wasm. Everything else here is plain cargo.
.PHONY: verify verify-solidity engine-repro engine-repro-check engine-repro-hosts wasm-compose wasm-compose-test wasm-npm wasm-npm-test wasm-npm-publish wasm-mcp-engine wasm-mcp wasm-mcp-test wasm-mcp-crosscheck wasm-mcp-crosscheck-tools wasm-mcp-publish engine-npm engine-npm-test engine-npm-publish

# Must equal the wasm-bindgen dependency in crates/pflow-wasm/Cargo.toml.
WASM_BINDGEN_VERSION := 0.2.129
BINARYEN_VERSION := 132.0.0
WASM_BUILD := target/wasm32-unknown-unknown/wasm-release/pflow_wasm.wasm
WASM_BINDGEN_OUT := target/wasm-bindgen
NPM_OUT := target/npm/pflow-wasm
# What rustc's wasm32-unknown-unknown target emits by default; wasm-opt refuses
# a module that uses a feature it was not told about.
WASM_FEATURES := --enable-bulk-memory --enable-mutable-globals --enable-nontrapping-float-to-int \
	--enable-reference-types --enable-sign-ext --enable-multivalue

# -O1, not -Oz: what a page downloads is the gzipped size, and on this module
# -Oz is 7% smaller raw but 10% larger gzipped (161.8 KB at -O1, 178.7 KB at -Oz).
# Re-measure before changing it.
#
# Builds target/npm/pflow-wasm/. Needs the wasm32-unknown-unknown target,
# `cargo install wasm-bindgen-cli --version $(WASM_BINDGEN_VERSION) --locked`, and node.
wasm-npm:
	@wasm-bindgen --version | grep -qx 'wasm-bindgen $(WASM_BINDGEN_VERSION)' || { \
	  echo 'need: cargo install wasm-bindgen-cli --version $(WASM_BINDGEN_VERSION) --locked'; exit 1; }
	cargo build --profile wasm-release -p pflow-wasm --target wasm32-unknown-unknown
	wasm-bindgen --target web --out-dir $(WASM_BINDGEN_OUT) --out-name pflow-wasm $(WASM_BUILD)
	npx --yes --package=binaryen@$(BINARYEN_VERSION) -- wasm-opt -O1 $(WASM_FEATURES) \
	  --strip-debug --strip-producers \
	  -o $(WASM_BINDGEN_OUT)/pflow-wasm_bg.opt.wasm $(WASM_BINDGEN_OUT)/pflow-wasm_bg.wasm
	node crates/pflow-wasm/npm/build.mjs $(WASM_BINDGEN_OUT) $(WASM_BINDGEN_OUT)/pflow-wasm_bg.opt.wasm $(NPM_OUT)

# The built package: each entry, no-fetch for the inline one, the size budget,
# the byte-exact SSA goldens through the optimized module, the README's snippet,
# and a real browser under a sandbox's CSP (skipped if there is no Chrome).
wasm-npm-test: wasm-npm
	node crates/pflow-wasm/npm/test.mjs $(NPM_OUT)
	node crates/pflow-wasm/npm/shape-test.mjs $(NPM_OUT)
	node crates/pflow-wasm/npm/test-csp.mjs $(NPM_OUT)
	cd $(NPM_OUT) && npm pack --dry-run

# Needs `npm login` as an owner of the @pflow-xyz scope. Versions cannot be
# republished: bump [workspace.package] version in Cargo.toml first.
wasm-npm-publish: wasm-npm-test
	cd $(NPM_OUT) && npm publish --access public

# @pflow-xyz/pflow-mcp: the wasm engine as a stdio MCP server, `npx`-able.
# It ships two builds of the engine: the browser package's (embedded in the
# pages artifact_html writes, so they stay small) and one with the `hosted`
# feature (the pflow.xyz/mcp tools, crates/pflow-hosted), which the server runs.
# The hosted build has its own target dir so the two do not rebuild each other.
MCP_OUT := target/npm/pflow-mcp
MCP_TARGET_DIR := target/wasm-mcp-build
MCP_WASM_BUILD := $(MCP_TARGET_DIR)/wasm32-unknown-unknown/wasm-release/pflow_wasm.wasm
MCP_BINDGEN_OUT := target/wasm-bindgen-mcp
MCP_ENGINE_OUT := target/npm/pflow-wasm-hosted
wasm-mcp-engine:
	@wasm-bindgen --version | grep -qx 'wasm-bindgen $(WASM_BINDGEN_VERSION)' || { \
	  echo 'need: cargo install wasm-bindgen-cli --version $(WASM_BINDGEN_VERSION) --locked'; exit 1; }
	cargo build --profile wasm-release -p pflow-wasm --features hosted --target wasm32-unknown-unknown --target-dir $(MCP_TARGET_DIR)
	wasm-bindgen --target web --out-dir $(MCP_BINDGEN_OUT) --out-name pflow-wasm $(MCP_WASM_BUILD)
	npx --yes --package=binaryen@$(BINARYEN_VERSION) -- wasm-opt -O1 $(WASM_FEATURES) \
	  --strip-debug --strip-producers \
	  -o $(MCP_BINDGEN_OUT)/pflow-wasm_bg.opt.wasm $(MCP_BINDGEN_OUT)/pflow-wasm_bg.wasm
	node crates/pflow-wasm/npm/build.mjs $(MCP_BINDGEN_OUT) $(MCP_BINDGEN_OUT)/pflow-wasm_bg.opt.wasm $(MCP_ENGINE_OUT)

# The snap-together composition canvas: ONE html file, the hosted engine inside
# (crates/pflow-wasm/compose). Publishable as a Claude artifact; no network.
COMPOSE_HTML := target/compose-canvas.html
wasm-compose: wasm-mcp-engine
	node crates/pflow-wasm/compose/build.mjs $(MCP_ENGINE_OUT) $(COMPOSE_HTML)

# Engine vs native goldens, the engine-free proof re-checker, and the page in a
# real browser under a sandbox CSP (skips, saying so, with no browser).
wasm-compose-test: wasm-compose
	node crates/pflow-wasm/compose/test.mjs $(MCP_ENGINE_OUT)
	node crates/pflow-wasm/compose/e2e.mjs $(COMPOSE_HTML)

wasm-mcp: wasm-npm wasm-mcp-engine
	node crates/pflow-wasm/mcp/build.mjs $(NPM_OUT) $(MCP_OUT) $(MCP_ENGINE_OUT)
	cd $(MCP_OUT) && npm install --omit=dev --no-audit --no-fund --package-lock=false

# The whole suite against the built package: test.mjs (smoke, copied beside the
# package to resolve its SDK), every other test-*.mjs in crates/pflow-wasm/mcp
# (test-tools.mjs: all tools over test-corpus/, with `known` checks for open
# bugs; the rest per feature), and the corpus check: test-corpus/generate.mjs
# must reproduce the committed synthetic and refused nets. Every suite runs
# even after one fails; the target fails if any did.
wasm-mcp-test: wasm-mcp
	@rc=0; M=crates/pflow-wasm/mcp; \
	cp $$M/test.mjs $(MCP_OUT)/test.mjs; \
	echo "== test.mjs"; node $(MCP_OUT)/test.mjs $(MCP_OUT) || { echo "FAILED: test.mjs"; rc=1; }; \
	for t in $$(cd $$M && ls test-*.mjs); do \
	  echo "== $$t"; node $$M/$$t $(MCP_OUT) || { echo "FAILED: $$t"; rc=1; }; \
	done; \
	echo "== test-corpus"; node $$M/test-corpus/generate.mjs >/dev/null && \
	  git diff --exit-code --stat -- $$M/test-corpus/synthetic $$M/test-corpus/refused || { echo "FAILED: test-corpus/generate.mjs does not reproduce the committed corpus"; rc=1; }; \
	(cd $(MCP_OUT) && npm pack --dry-run 2>&1 | grep -E 'total files|package size|unpacked'); \
	exit $$rc

# Network: the built server's `reachability` against pflow.xyz/mcp's
# pflow_reachability on tests/reachability/nets. The offline guard is
# `cargo test -p pflow-wasm --test reachability_parity`.
wasm-mcp-crosscheck: wasm-mcp
	cp crates/pflow-wasm/mcp/crosscheck-hosted.mjs $(MCP_OUT)/crosscheck.mjs
	node $(MCP_OUT)/crosscheck.mjs $(MCP_OUT) crates/pflow-wasm/tests/reachability/nets; rc=$$?; rm -f $(MCP_OUT)/crosscheck.mjs; exit $$rc

# Network: the hosted-tool ports (crates/pflow-hosted) against pflow.xyz/mcp, same
# arguments, on crates/pflow-hosted/tests/fixtures/nets. Offline guard:
# `cargo test -p pflow-hosted` (captured hosted answers and pflow-native goldens).
wasm-mcp-crosscheck-tools: wasm-mcp
	cp crates/pflow-wasm/mcp/crosscheck-tools.mjs $(MCP_OUT)/crosscheck-tools.mjs
	node $(MCP_OUT)/crosscheck-tools.mjs $(MCP_OUT) crates/pflow-hosted/tests/fixtures/nets; rc=$$?; rm -f $(MCP_OUT)/crosscheck-tools.mjs; exit $$rc

# Needs `npm login` as an owner of the @pflow-xyz scope. The package has its own
# version (crates/pflow-wasm/mcp/build.mjs), and versions cannot be republished.
wasm-mcp-publish: wasm-mcp-test
	cd $(MCP_OUT) && npm publish --access public

# @pflow-xyz/engine: pflow-reachability as one script that embeds its wasm and
# defines the global PflowEngine (crates/pflow-artifact-engine). For pages that
# may load a script from a CDN but not fetch a .wasm (claude.ai artifacts).
# Its version is its own, set in crates/pflow-artifact-engine/npm/build.mjs.
# The remaps keep home and checkout paths out of the module's panic strings.
ENGINE_OPT := target/pflow-artifact-engine.opt.wasm
ENGINE_OUT := target/npm/engine
ENGINE_RUSTFLAGS := --remap-path-prefix=$(CURDIR)=pflow-rs --remap-path-prefix=$(HOME)=~ --remap-path-prefix=$(shell rustc --print sysroot)=/rust
engine-npm:
	RUSTFLAGS="$(ENGINE_RUSTFLAGS)" cargo build --profile wasm-release -p pflow-artifact-engine --target wasm32-unknown-unknown --target-dir target/engine-build
	npx --yes --package=binaryen@$(BINARYEN_VERSION) -- wasm-opt -Oz $(WASM_FEATURES) -o $(ENGINE_OPT) target/engine-build/wasm32-unknown-unknown/wasm-release/pflow_artifact_engine.wasm
	node crates/pflow-artifact-engine/npm/build.mjs $(ENGINE_OPT) $(ENGINE_OUT)

# Tests the tarball npm would publish, unpacked, so a file missing from "files" fails.
ENGINE_PACK := target/npm/engine-pack
engine-npm-test: engine-npm
	rm -rf $(ENGINE_PACK) && mkdir -p $(ENGINE_PACK)
	cd $(ENGINE_OUT) && npm pack --pack-destination $(CURDIR)/$(ENGINE_PACK)
	tar -xzf $(ENGINE_PACK)/pflow-xyz-engine-*.tgz -C $(ENGINE_PACK)
	node crates/pflow-artifact-engine/npm/test.mjs $(ENGINE_PACK)/package

# Needs `npm login` as an owner of the @pflow-xyz scope; versions cannot be republished.
engine-npm-publish: engine-npm-test
	cd $(ENGINE_OUT) && npm publish --access public

# The CID-checked engine (crates/pflow-engine), reproducible: docs/reproducible-engine.md.
# Build on gir or workbit, not on valoper.
ENGINE_REPRO_OUT := target/engine-repro-out
engine-repro:
	scripts/build-wasm-repro.sh $(ENGINE_REPRO_OUT)
# Rebuild and compare with crates/pflow-engine/repro.json, recheck the recorded verdicts, native tests.
engine-repro-check:
	scripts/check-wasm-repro.sh
# The pushed HEAD, cloned from GitHub, on each host; every host must build the same bytes.
engine-repro-hosts:
	scripts/repro-across-hosts.sh HEAD gir workbit

# ---- CEL validation (crates/pflow-cel) ----
# The conformance vectors are committed byte for byte here and in go-pflow
# (cel/testdata/conformance.json); both test suites pin the file's sha256.
# verify-cel regenerates the file from the generator (release: the
# standards vectors come from seeded walks) and fails on any difference,
# runs the vectors through pflow-cel and through pflow_tokenmodel::Runtime,
# and, when go-pflow is checked out beside this repo (GO_PFLOW), compares
# the two copies byte for byte.
GO_PFLOW ?= ../go-pflow
CEL_VECTORS := crates/pflow-cel/testdata/conformance.json

# `make verify` is the cargo run (verify-cel, verify-solidity), then, when
# bazelisk or bazel is on PATH, the same checks as hermetic Bazel targets,
# one per standard x backend (docs/bazel.md): `bazel test //...`. Cargo stays
# the primary build; BAZEL=none skips the Bazel half, and with no bazel binary
# it is skipped with a note, never silently passed. Slices of the matrix:
#   make verify-bazel STD=ERC20         every backend's targets for one standard
#   make verify-bazel BACKEND=solidity  one backend's targets for every standard
BAZEL ?= $(shell command -v bazelisk 2>/dev/null || command -v bazel 2>/dev/null || echo none)
# STD filters by tag (std:<Name>), BACKEND by package (//backends/<b>/...):
# Bazel ORs the tags of one --test_tag_filters, so both cannot be tags.
BAZEL_TARGETS = $(if $(BACKEND),//backends/$(BACKEND)/...,//...) $(if $(STD),--test_tag_filters=std:$(STD))

.PHONY: verify verify-cel verify-solidity verify-bazel bazel-test cel-vectors
verify: verify-cel verify-solidity verify-bazel

verify-bazel:
	@if [ "$(BAZEL)" = none ]; then \
		echo "no bazelisk/bazel on PATH: skipped bazel test //... (the cargo run above covered the same tests)"; \
	else \
		echo "$(BAZEL) test $(BAZEL_TARGETS)"; \
		"$(BAZEL)" test $(BAZEL_TARGETS); \
	fi

# What CI's bazel job runs: the crate_universe lockfile check, then every
# target, failing if MODULE.bazel.lock is stale. After a Cargo.lock or
# MODULE.bazel change, any local bazel run rewrites MODULE.bazel.lock and
# `make bazel-repin` rewrites cargo-bazel-lock.json: commit both.
bazel-test: bazel-lock-check
	"$(BAZEL)" test --lockfile_mode=error //...

# cargo-bazel-lock.json is crate_universe's rendering of Cargo.lock (MODULE.bazel,
# docs/bazel.md). rules_rust's own digest does not cover Cargo.lock, so a
# dependency bump would leave Bazel on the old versions: repin and require no
# change. Repinning is deterministic and host-independent.
.PHONY: bazel-repin bazel-lock-check
bazel-repin:
	@if [ "$(BAZEL)" = none ]; then echo "bazel-repin needs bazelisk or bazel on PATH" >&2; exit 1; fi
	CARGO_BAZEL_REPIN=1 "$(BAZEL)" mod tidy

bazel-lock-check: bazel-repin
	git diff --exit-code -- cargo-bazel-lock.json MODULE.bazel.lock || \
		{ echo "cargo-bazel-lock.json or MODULE.bazel.lock is stale: commit what make bazel-repin wrote" >&2; exit 1; }

verify-cel:
	cargo run -q --release -p pflow-cel --example gen_conformance | cmp - $(CEL_VECTORS)
	cargo test -p pflow-cel
	cargo test -p pflow-tokenmodel --test conformance_runtime
	@if [ -f "$(GO_PFLOW)/cel/testdata/conformance.json" ]; then \
		cmp $(CEL_VECTORS) "$(GO_PFLOW)/cel/testdata/conformance.json" && \
		echo "conformance.json is byte-identical in $(GO_PFLOW)"; \
	else echo "no go-pflow checkout at $(GO_PFLOW): the pinned sha256 is the check"; fi

# Rewrites the vectors after a change to the generator. Then copy the file to
# go-pflow's cel/testdata/ and update the pinned sha256 in both repos.
cel-vectors:
	cargo run -q --release -p pflow-cel --example gen_conformance > $(CEL_VECTORS)
	sha256sum $(CEL_VECTORS)

# pflow-solidity: generate every ERC example contract (and its production
# variant) plus the Foundry tests the harness derives from each net, compile
# them all with solc and run the tests. Needs Foundry (forge) on PATH; forge
# downloads the pinned solc (0.8.28, foundry.toml) on first use.
# crates/pflow-solidity/README.md and docs/solidity.md.
#
# Then the canonical standards (pflow_solidity::standard): every one of
# standards::all() compiled, one Foundry test per pflow/* conformance v2
# vector, and the generated Ownable, AccessControl, AccessControlEnumerable
# and ERC20 run side by side with OpenZeppelin 5.1.0 (vendored, MIT) over
# seeded call sequences. docs/solidity.md, "The canonical standards".
SOLIDITY_VERIFY := target/solidity-verify
SOLIDITY_STANDARDS := target/solidity-standards
verify-solidity:
	rm -rf $(SOLIDITY_VERIFY)/src $(SOLIDITY_VERIFY)/test $(SOLIDITY_VERIFY)/production
	cargo run -q --release -p pflow-solidity --example verify -- $(SOLIDITY_VERIFY)
	forge build --root $(SOLIDITY_VERIFY) --contracts production
	forge test --root $(SOLIDITY_VERIFY)
	rm -rf $(SOLIDITY_STANDARDS)/src $(SOLIDITY_STANDARDS)/test $(SOLIDITY_STANDARDS)/lib
	cargo run -q --release -p pflow-solidity --example verify_standards -- $(SOLIDITY_STANDARDS)
	forge test --root $(SOLIDITY_STANDARDS)

# ---- CEL differential, Rust vs Go (A10) ----
# Seeded random walks over standards::all(), validated by pflow-cel here and
# by go-pflow's cel (cel/cmd/celdiff in $(GO_PFLOW)): the same verdict for
# every firing and the same CEL text for every guard. CI's cel-go job runs it
# against go-pflow main.
.PHONY: cel-differential
cel-differential:
	cargo run -q --release -p pflow-cel --example cel_walks | (cd "$(GO_PFLOW)/cel" && go run ./cmd/celdiff)

# ---- Mutants (T1) ----
# The standard emitter's mutant set (pflow_solidity::standard::mutants: a
# guard off by one, a dropped clause, an output arc's wrong value, the wrong
# error, a missing event), each applied to a generated contract and killed
# by its Foundry tests (needs forge); and pflow-cel's (every clause of every
# pflow/* guard dropped, every comparison flipped), killed by the
# conformance vectors or by transactions from the seeded walks. CI runs both.
.PHONY: mutants mutants-solidity mutants-cel
mutants: mutants-solidity mutants-cel

mutants-solidity:
	cargo run -q --release -p pflow-solidity --example mutants -- target/solidity-mutants

mutants-cel:
	cargo test -q --release -p pflow-cel --test mutants -- --include-ignored --nocapture

# ---- Packages ----
# Packages every crate that goes to crates.io in a throwaway copy, runs the
# tests they ship, and builds new projects on them only as packaged: Solidity
# from the ERC-20 net, the conformance vectors through pflow-cel, and `pflow`
# as the only dependency. Publishes nothing. Rerun it after a version bump. A
# cold build: run it on gir or workbit. scripts/publish-crates.sh publishes.
.PHONY: package-check
package-check:
	scripts/package-check.sh

# ---- Contract manifests (crates/pflow-contract-manifest) ----
# The contract set as data for the pflow ontology's contract graph
# (ontology-pflow-xyz docs/contract-manifest.md): the standards as nets, and
# what pflow-solidity and pflow-cel emit for each net element, and the
# backend parity table in README.md, docs/solidity.md and
# crates/pflow-solidity/README.md. The crate's tests fail when the committed
# files differ from what it generates; this rewrites them. Review the diff.
.PHONY: contract-manifests
contract-manifests:
	cargo run -q -p pflow-contract-manifest --example dump
