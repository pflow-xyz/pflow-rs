# pflow-rs

Rust Petri net library with ODE simulation, token model DSL, and ZK proofs.

## Central Thesis

Petri nets are a universal formal backbone. Define your system as a Petri net and you get three capabilities from the same source of truth:

1. **Continuous simulation** — ODE solvers model token flow as differential equations, finding equilibria and dynamics
2. **Discrete execution** — the same net fires transitions step-by-step as a state machine, with a DSL and content-addressed identity (CID) for deterministic specification
3. **Zero-knowledge proofs** — the incidence matrix extracted from the net compiles directly into ZK circuits (Groth16 via arkworks; the risc0 STARK backend was removed 2026-10-21), proving "transition T legally transformed state M into M'" without revealing the full state

The papers extend this further — showing the incidence matrix enables algebraic reductions (integer reduction for smaller circuits) and connections to tropical geometry (earned compression).

## Workspace Structure

| Crate | Purpose |
|-------|---------|
| `pflow-core` | Core types: `PetriNet`, `Place`, `Transition`, `Arc`, `State`, fluent `Builder`; Shape A JSON and color expansion (`colors.rs`). The Shape A reader is held to the net JSON Schema (https://pflow.xyz/schema/net.json) by `tests/net_schema.rs`: the shared vectors, the reader's serde field lists against the schema's keys, and every net document in the repo; schema and vectors are vendored from pflow-xyz under `tests/fixtures/net-schema/`, pinned by `net-schema.lock` (`PFLOW_XYZ_LOCK=net-schema.lock ./scripts/pflow-xyz-fixtures.sh check|verify|sync`) |
| `pflow-metamodel` | Shape B `Model` (stages, schedules, parameters, access) and the one shared firing rule every engine calls; `IndexedModel`/`BitModel` (the same rule over dense and bit markings, for searches) and `game` (exact two-sided game values by alpha-beta, with a bounded transposition table, `memo`, sound move filters, `filter`, root pieces, `root`: an `Estimate` and the `aspiration` driver, an opening `book` read from label caches, and `Solver::choose`, a best move under a node or time budget); a `SearchPlan` draws as a Petri net (`SearchPlan::net`) whose string diagram is the plan as one composite, its composition laws held by `tests/search_laws.rs` (`docs/search-composition-laws.md`) |
| `pflow-parser` | Shape A → Shape B converter (`is_pflow_json`, `model_from_json`), held to go-pflow's editor-shape goldens |
| `pflow-solver` | ODE solvers (Tsitouras 5/4, RK45, etc.), equilibrium detection, vectorized fast path; `Problem::new` refuses read and inhibitor arcs unless told otherwise (`Problem::with_contextual`); `ssa` — portable Gillespie SSA (byte-exact with go-pflow/pflow-xyz/pflow-jl); `ssa::sde` — chemical Langevin SDE (intrinsic noise, byte-exact with go-pflow/pflow-xyz); `game` — the mass-action ODE of a game's net as `pflow-metamodel`'s root `Estimate` (`ode`) |
| `pflow-learn` | System identification: forward + adjoint sensitivities, gradient (Adam/backtracking) and derivative-free (Nelder-Mead) fitting, MLP rate functions, tied parameters — ported from go-pflow's `learn`, held to the same Go/JS goldens (`parity/`) |
| `pflow-tokenmodel` | Token model `Schema`, `Runtime`, content-addressed identity (CID); `shape_a` — the sealed Shape A writer (`to_shape_a`, `seal_shape_a`), here because the CID is; `guard` — go-pflow's guard lexer/parser/AST (`Node`) plus a contract-semantics evaluator (`eval`, `Env`), shared by the contract backends; `erc` — the ERC example schemas from go-pflow and bitwrap-io (`erc::all()`), frozen goldens held to Go's JSON by `tests/erc_schemas.rs` and `erc-goldens.lock` (`scripts/erc-goldens.sh check`/`sync`); `standards` — the canonical contract set every backend implements (`standards::all()`: Ownable, AccessControl(+Enumerable), ERC-20/721/1155/2612/1363/4626/4907/5192/5725, ZKPoll, Combined; ids `pflow/<Name>`, EIP/OZ refs by ontology element id, dump `testdata/standards.json` via `--example standards_dump`, held by `tests/standards.rs` with seeded random walks checking every constraint and that every action fires); `acl` — `onlyOwner`/`onlyRole`/`hasRole` desugared to guard conjuncts over the `owner`/`roles`/`roleAdmin` places (Enumerable adds `roleMembers`/`roleMemberCount`/`roleMemberPositions`, as OZ's EnumerableSet); `standards::reference` — the view bindings computed from a marking (EIP-4626 `maxWithdraw`/`maxRedeem`, EIP-5725 `vestedPayout`), which the walks and so the vectors use; `firing` — the one implementation of enablement, access, guard and data-arc effects (numeric add/sub, address/bool/bytes32/struct assign/clear, keyless scalars, batch arcs) with a pluggable guard evaluator (`Native`: CEL semantics over JSON), used by `Runtime::fire` and pflow-cel; schema `access`, `bindings`, `types`, `roles`, `genesis`, `errors`, `Arc.batch`, and since v2.1 `Action.errors` (clause -> OZ custom error), `Action.emits`, `genesis_events`, `views`, `interfaces`. `docs/standards.md` ("v2.1") |
| `pflow-cel` | Validation, not execution: `validate_firing(net, marking_in, transition, bindings, marking_out)` checks (a) enablement (weights, read/inhibitor arcs, capacities), (b) the guard translated to CEL (`guard_to_cel`, from `pflow-tokenmodel::guard::Node`) and run on cel-rust (`cel`, MIT), (c) output = input + the bound effect, with a typed `Violation`; `initial_marking` is `point`s `tensor`ed from the `unit`. The checks and the effect are `pflow_tokenmodel::firing` (shared with `Runtime`); this crate is the CEL guard evaluator (`Cel`), access modifiers included (`action_access_cel`, violation `unauthorized`). go-pflow's `cel` package (cel-go) is the same API: both, and `Runtime` (`pflow-tokenmodel/tests/conformance_runtime.rs`), are held to `testdata/conformance.json` v6 (the frozen `erc::` nets, every `standards::all()` net with walk-generated vectors, Gate, Shop; each refusal's `expect.error`, the custom error of the access modifier or of the first failing guard clause, `Violation::error`; since v4 a refusal per clause with a custom error, callback receivers never the caller, and each vector's `not_a_call` classes; since v5 the receiver's clause failing together with each other clause and with the effect, the error still the first failing clause in guard order, the guard before the effect; since v6 `traces` over the net's bounded reachability graph with edge values and the net's derived P-invariants, `docs/conformance-v6.md`), byte-identical in both repos with its sha256 pinned in both, generated by `examples/gen_conformance.rs` (`make cel-vectors`, release build; `make verify` regenerates, runs and compares it). `tests/mutants.rs` (`make mutants-cel`): every clause of every `pflow/*` guard dropped or its comparison flipped, each killed by a vector or a walk transaction. `examples/cel_walks.rs` | go-pflow `cel/cmd/celdiff` (`make cel-differential`): Rust and Go over seeded walks, same verdicts and CEL text. Umbrella feature `cel`. `docs/cel-validation.md` |
| `pflow-contract-manifest` | The contract set as data for the pflow ontology's contract graph (format: ontology-pflow-xyz `docs/contract-manifest.md`): `standards.json` (every `standards::all()` net cut into elements with the ids `standards::element_ids` gives, `<net-id>#<kind>:<local>`, with EIP/OZ refs per element, ACL rules per access modifier and per guard clause that checks the caller (`acl::clause_rules`), roles, views, ERC-165 interfaces, each clause's OZ error, and includes; format version 1.1), `solidity.json` (pflow-solidity's own manifest, `pflow_solidity::standard::manifest`: what the emitted contract realizes each element with, extras, gaps, and each conformance vector's standing: agree / known_disagreement / not_a_contract_call; the suite label `vectors::suite()`, read off the pinned conformance file and shared with the CEL manifest) and `cel.json` (pflow-cel's CEL text per guard, clause and access modifier, each clause desugared first (`pflow_cel::clause_cel`, so `hasRole`/`getRoleAdmin` clauses are realized too), and every conformance vector run through `validate_firing`), committed in `manifests/`; `parity_table` reads the two realization manifests into the backend parity table kept between markers in `README.md`, `docs/solidity.md` and `crates/pflow-solidity/README.md`. `denominator_table` (R3) reads them into `README.md`'s one-denominator table: per standard the vectors, and per backend run · agree · disagree and not a call by `not_a_call` class. `docs/backends.md`: the inherent platform differences across Solidity, Anchor, CosmWasm and CEL, and the EIP-712 profile per chain. `tests/fresh.rs` regenerates manifests and tables and fails on any diff (`make contract-manifests` rewrites them), and holds every clause of `standards::element_ids` to a CEL and a Solidity realization, the CEL manifest to no gaps, and each transition's clause CEL, joined with `&&`, to conformance.json's guard text. Not published |
| `pflow-dsl` | S-expression DSL parser, code generation |
| `pflow-macros` | `schema!` proc macro for compile-time DSL validation |
| `pflow-solidity` | Solidity contracts from token-model schemas: `codegen` (port of go-pflow `codegen/solidity`, in step with bitwrap-io `solidity/`, frozen with the `erc::` goldens), `guardgen` (guard AST → `require`), `harness` (`Machine`, the net over typed storage; Foundry tests generated from it: per transition `test_<t>_fires`/`_rejects`, no forge-std); and `standard`, the emitter for `standards::all()`: OZ 5.x ABIs (`plan::SIGS`), guard-pinned arguments derived from storage (`plan::Derivation`, an inverse index for enumerations), declared bindings computed (clock, view, EIP-712 signature, receiver callbacks after the effect, `IPflowVerifier`; with a hook, a failing clause after the receiver's or a failing effect is returned by `_pflow_<t>` and named by `_pflow_<t>_after` once the hook has answered, so the revert is the net's first failing clause), the firing in `firing`'s order with OZ's access errors, each clause's mapped OZ error (else `PflowGuardFalse(n)`) and the int64 bounds, declared views and `supportsInterface`, genesis events; `<Name>Harness` for the conformance tests (`vectors`: one Foundry test per `pflow/*` conformance v5 vector, skipping those whose `not_a_call` classes it cannot express (`vectors::NOT_A_CALL`), expected revert data OZ's, `KNOWN_DISAGREEMENTS` empty since v3; agreement compares the failing clause since v5) and `differential` (vendored OZ 5.1.0 under `vendor/`, seeded sequences against Ownable/AccessControl/Enumerable/ERC20/ERC721/ERC1155 with only the eight ruled divergences (`receiver-before-balance` shown by its deterministic test only), `test_agree_*` for the two v2 findings fixed in v2.1, and `Views.differential.t.sol` against OZ's ERC20/721/1155/AccessControl presets). `mutants` (thirteen emitter faults, each killed by forge, `make mutants-solidity`); `make verify-solidity` runs both projects (needs forge; `FOUNDRY_SOLC` for a local solc); `tests/parity.rs` holds `codegen` to the Go goldens in `tests/fixtures/` modulo the reviewed diffs in `tests/parity/` (`PFLOW_SOLIDITY_BLESS=1` re-records; review it). `docs/solidity.md`. Umbrella feature `solidity` |
| `pflow-zk` | ZK proof traits (`PetriProver`), `IncidenceMatrix` extraction, `fire_transition()` |
| `pflow-zk-arkworks` | Groth16 prover over BN254 with Poseidon hashing (structural R1CS) |
| `pflow-reachability` | Reachability graph/BFS, coverability, Farkas P/T invariants, eigenvector centrality |
| `pflow-validation` | Structural validation (structure/connectivity/deadlock-heuristic/unbounded/conservation checks) |
| `pflow-verify` | Property verification (deadlock-free, bounded, live, l4-live, invariants, ...) with structural-then-exhaustive proof strategy. `live` is L1, as in go-pflow; `l4-live` is the textbook one, per transition with witnesses |
| `pflow-compose` | `Bundle`/`Flatten` typed subnet composition (token/data/event/guard links), `templates` (SIR/SEIR/queue/...), `derive` (evaluation-net transforms), model-extension ops |
| `pflow-mcp` | MCP server exposing Petri net tools — `petri_*` tools build, simulate, verify and analyze models; `pflow_*` names are pflow-rs-only extras |
| `pflow-cli` | `pflow` CLI binary — parity with go-pflow's `cmd/pflow` (create/validate/verify/expand/simulate/analyze/summary/compare/events/visualize/plot) |
| `pflow-eventlog` | Event log types plus CSV/JSONL readers, ported from go-pflow's `eventlog` |
| `pflow-mining` | Alpha/Heuristic Miner discovery, footprint matrix, token-replay conformance, timing, ported from go-pflow's `mining` |
| `pflow-results` | Simulation result types, analysis, builder, io, ported from go-pflow's `results` |
| `pflow-visualization` | SVG rendering for Petri nets and ODE solutions, ported from go-pflow's `visualization` and `plotter` packages |
| `pflow-tropical` | Tropical (max-plus) semiring analysis, integer null-space P/T invariant basis, event-graph classifier and rho (`NetMatrix::classify_event_graph`); Rust-only |
| `pflow-canon` | `shape_cid`, the iso-class identity of a Shape A net beside the document `cid` (which it leaves alone): the shape (places with initial/capacity vectors, transitions with guard templates, the role partition, directed arcs with inhibitor flag and weight vector; no names, labels, coordinates, rates or colour names) is canonically labelled by colour refinement plus individualisation-refinement with automorphism pruning (`search.rs`, no graph library), written as canonical JSON (`v: 1`) and hashed into a CIDv1 the way the document CID is (dag-json, sha2-256 in-crate, base58btc). Spec `docs/shape-cid.md` cites book-pflow-xyz layer 8 (`Tense/Canonical.lean`). Tests: iso invariance, 1-WL-hard pairs (C6/2C3, rook/Shrikhande, CFI), a port of the Lean brute-force `canon` (793,585 nets with `--release -- --ignored`) and a full-shape brute-force oracle, and `tests/fixtures/goldens.json` over the pflow-xyz corpus, which `crates/pflow-wasm/npm/shape-test.mjs` (in `make wasm-npm-test`) and pflow-xyz's Go port are held to. `PFLOW_CANON_BLESS=1` re-records only on a new shape version. pflow-wasm exports `shapeCid`/`shape` behind `bindings` (not in pflow-engine). Not published |
| `pflow-lineage` | The model record (`ModelRecord`), kept beside the net so its `cid` and `shape_cid` never move: `modelCID`, optional `model`, `derivedFrom` with edge kinds (`fork`/`cross`/`graft`/`refine`; `merge`/`compose` read as aliases), `madeWith`, `license` (`CC0-1.0` default, `CC-BY-4.0`, `all-rights-reserved`; nothing else, never "unlicensed"), `visibility`, `author`, `verdict`, `judgedBy`, `marks`, `signature`; unknown keys kept. `parse` refuses with a `FieldError` naming the field; `signing_payload` is RFC 8785 JCS of the signed fields (`jcs.rs`, in-crate); `fork`/`fork_warnings`/`storable_on_server`/`prov_embed` carry the licence rules. Spec shared with go-pflow `lineage` and pflow-xyz (`docs/lineage.md` there); `tests/fixtures/record-vectors.json` is a byte-for-byte copy of the shared vectors, never regenerated here. Depends on serde and serde_json only. Not published |
| `pflow-wasm` | The browser build, on npm as `@pflow-xyz/pflow-wasm` (`make wasm-npm`, `make wasm-npm-test`, `make wasm-npm-publish`): `Net` (fire, ODE, portable SSA, bounded reachability with deadlock-free/L1/L4 verdicts and a replayable witness, held to go-pflow by `tests/reachability_parity.rs`) over Shape A/B JSON; the default entry embeds the module so it makes no network request. Refuses guards, stages and rate schedules rather than run a different net. `npm/` holds the package build, tests and README. `compose/` is the snap-together composition canvas as one HTML file on the embedded engine (`make wasm-compose`, `wasm-compose-test`; `verify.mjs` re-checks a proof record with no engine). `mcp/` builds `@pflow-xyz/pflow-mcp` (`make wasm-mcp`, `wasm-mcp-test`, `wasm-mcp-crosscheck` and `wasm-mcp-crosscheck-tools` against pflow.xyz/mcp; `CHYP_PKG`/`ONTOLOGY_DIR` point at the chyp-rs and ontology checkouts from a worktree), whose version is its own, set in `mcp/build.mjs`. The offline MCP is the product and the hosted pflow.xyz tools are a demo: its pitch is one command (`claude mcp add pflow -- npx -y @pflow-xyz/pflow-mcp`), and sharing is Claude publishing the local HTML that `artifact_html` writes (views `play`, `analysis`, `whatif`, `proof`; no network, self-contained); `list_examples`/`load_example` ship the public nets. Adoption docs: `mcp/README.md`, `mcp/CHANGELOG.md`, draft `docs/github-presence.md`. Not on crates.io |
| `pflow-artifact-engine` | pflow-reachability (reachability, deadlock-free/live/quasi-live verdicts with a witness, P/T-invariants) and firing as a zero-import wasm32 module, JSON in and out (`alloc`/`dealloc`/`analyze`/`fire`), on npm as `@pflow-xyz/engine` (`make engine-npm`, `engine-npm-test`, `engine-npm-publish`): one UMD script, `pflow-engine.js`, that embeds the module gzip+base64 and defines the global `PflowEngine` (`await PflowEngine.load()` → `analyze`/`fire`), plus `pflow-engine.mjs`, the same engine as an ES module (named + default exports; `exports` sends `import` there, `require` to the script, each with its own `.d.ts`/`.d.mts`), because a claude.ai artifact may load a script from jsDelivr but not fetch a `.wasm`. pflow.xyz `pflow_artifact` engine `"wasm"` loads it pinned to an exact version. Moved from pflow-xyz `experiments/artifact-wasm/engine`; `npm/goldens/` are that inline build's replies (sha256 e8bdeed0…), save the `amendments` each lists (`requests.mjs`: `bounded` is `"unknown"` on an incomplete search, from `AnalysisResult::bounded_verdict`), and `npm/test.mjs` holds the unpacked `npm pack` tarball to them. The npm version is its own, in `npm/build.mjs`; tags are `npm-engine-v<ver>`. Not on crates.io |
| `pflow-engine` | The CID-checked engine, one reproducible wasm32 module (wasm-bindgen): `Model::load(bytes, cid)` recomputes the model's CID with `pflow_hosted`'s `cid` and refuses a mismatch; `run(op, args)` dispatches to `pflow_hosted::call` (check/validate/verify/invariants/incidence/sde) or `pflow_wasm::Core` (simulate/ssa/reachability/fire, through pflow-wasm with `default-features = false`, so its own JS boundary, the `bindings` feature, is left out) and answers a canonical-JSON envelope with `verdict_sha256`. No engine behaviour of its own. `scripts/build-wasm-repro.sh` builds it reproducibly (exact toolchain in `crates/pflow-engine/rust-toolchain.toml`, `--locked`, binaryen sha256-pinned, path remaps, `scripts/rustc-host-independent.sh` as RUSTC_WRAPPER because cargo's `-C metadata` otherwise differs by host); `repro.json` is the recorded manifest, `verdicts/` the example set and the WASM-recorded verdicts; `scripts/check-wasm-repro.sh`, `scripts/repro-across-hosts.sh`, `scripts/publish-engine-cdn.sh`. **The WASM build is the verification reference**: the native ODE differs in the last bits (`powf` from the platform libm). Changing anything that moves the engine's bytes means re-recording `repro.json` and `verdicts/recorded.json` in the same commit. `docs/reproducible-engine.md`. Not on crates.io |
| `pflow-hosted` | The pflow.xyz/mcp tools run locally: `call(tool, args)` answers `check`, `cid`, `edit`, `export`, `info`, `incidence`, `invariants`, `validate`, `verify`, `sde`, `what_if` and the seven `bundle_*` with the hosted names (no `pflow_`), arguments, refusals and answer shapes. Held to pflow-xyz's pflow-native goldens (`tests/fixtures/native/`, `sde`/`what_if`/`bundle_*`, exact) and to answers captured from pflow.xyz/mcp (`tests/fixtures/hosted/`, `tests/fixtures/edit/`); a mismatch is a bug in the port. pflow-wasm's `hosted` feature exposes it; only `@pflow-xyz/pflow-mcp` ships that build (`make wasm-mcp-engine`), so the browser package stays small. It is the engine behind the package's `analysis` and `proof` views (invariants, incidence and verify run at page-write time through `ctx.engine.hosted`). Also four tools the hosted server does not have yet, held by `tests/fixtures/composite/` (pflow-rs is their reference) and `tests/bundle_net.rs`, not by hosted goldens: `bundle_net` (a flattened composite as an ordinary net the net tools read), `bundle_prove`/`bundle_check_proof` (per-link glue verdicts and a checkable proof record) and `bundle_parts` (a 13-part catalog); design and limits in `docs/composition-proofs.md`. Feature `learn` (default; pflow-engine turns it off, so the lessons cannot move its bytes) is `src/learn`: `tour` (the hosted tutorial, six paths: `place`, `menu`, `lesson`, `predict`), `get` (a catalog net by CID), `bundle_parts` joined to the ontology with `find`, the hosted `fire`/`reachability`/`simulate` the lessons run, and `provenance::record`; and `answer(tool, args)`, which is `call` plus what the server says around a result: `in_plain_words` (`learn/plain.rs`, a third renderer of pflow-xyz's `plain-answers.json`, held to its shared cases), `glossary`, and the read-back on `info`/`edit` (`learn/readback.rs`). The package calls `answer`; `call` and the recorded engine are without them. **No wording or table is copied by hand**: the lessons, the placement table, the catalog, its nets and its ontology terms are vendored from pflow-xyz under `vendor/pflow-xyz/` by `pflow-xyz-tutorial.lock` (`PFLOW_XYZ_LOCK=pflow-xyz-tutorial.lock scripts/pflow-xyz-fixtures.sh check`/`sync`), whose `tutorial_lessons.json` a pflow-xyz test writes from the server's Go tables. What is Rust is the mechanism and the server's sentences with a value in the middle; `tests/learn.rs` holds both, word for word, to answers recorded from the server (`tests/fixtures/native/tutorial_goldens.json`). Not on crates.io |
| `pflow-libpetri` | A lossless bridge between pflow nets (editor JSON-LD) and [libpetri](https://github.com/pflow-xyz/libpetri) (Coloured Time Petri Net engine, a fork of debe/libpetri, pinned by git rev). `to_libpetri`/`to_pflow` hold structure in a real libpetri net and everything else (layout, labels, arc order, number spellings, libpetri timing, capacities) in a `Residue`, so `pflow -> libpetri -> pflow` keeps the document, `cid` and `shape_cid`; what libpetri cannot say (output weight above 1, threshold above 1, guards, fractional markings) is refused by name. `compose_bundle` composes a `PetriNetBundle` with libpetri's operators (instantiate, fuse, `bind_channel`, gate arcs; capacity as complement places) and cross-checks `shape_cid` against pflow's own flatten; `witness` runs libpetri's z3 verifier beside `bundle_prove`. Tools `pflow_libpetri_compose` and `pflow_libpetri_bridge` in `pflow-mcp`. Native only (z3 executable). Survey, mapping and mismatches: libpetri `docs/PFLOW.md`. Not published |
| `pflow-rewrite` | Removes read and inhibitor arcs so a net can go to tools that only know ordinary arcs, port of go-pflow `rewrite`: `read_to_loop` (a read becomes a consume/produce loop merged with the transition's arcs on the place; interleaving semantics only, not step semantics), `inhibitor_to_complement` (a complement place `<p>__bar` with netted mirror arcs for an inhibited place bounded by its capacity or a semi-positive P-invariant, the inhibitor `m(p) < w` read as `p__bar >= k - w + 1`; no bound is `RewriteError::Unbounded`), `rewrite` (both, with the mapping and report), `check_rewrite` (both reachability graphs compared edge for edge under the projection onto the original places: bisimilar, differ with a counterexample, or inconclusive), `rewrite_document` on the editor's JSON-LD. Held to go-pflow `rewrite/testdata/` (in `go-pflow.lock`) by CID, mapping, report and check. Not published |
| `pflow` | Umbrella crate. Re-exports only `pflow-core`, `pflow-dsl`, `pflow-solver` and `pflow-tokenmodel` (as `core`/`dsl`/`solver`/`tokenmodel`), a handful of items (`Builder`, `PetriNet`, `State`, `schema!`, `find_equilibrium`, `solve`, `Options`, `Problem`, `Solution`, `simulate_ssa`, `SsaModel`, `SsaOptions`, `SsaResult`), `pflow-zk`/`pflow-zk-arkworks` behind the `zk`/`zk-arkworks` features, `pflow-cel` behind `cel`, and `pflow-solidity` behind `solidity`. Every other crate is a direct dependency, not reachable through `pflow` |

**Which engine for which question** (ODE vs SSA vs SDE): `docs/engine-selection.md`,
vendored from go-pflow (`scripts/docs-sync.sh check`/`sync`, same hash-lock
pattern the shared browser JS uses — see the root `CLAUDE.md`).

## Performance work

Speed-ups for consumers (pflow-native's game search, reachability walks, solvers) go here, in pflow-rs, as generic Petri net tooling that works for any net: `IndexedModel`, `BitModel`, `game`. Consumers call it, never reimplement it. A speed-up that only works by knowing one model (Connect-4's columns, a turn token by name) is not built at all, here or downstream. If an idea cannot be made generic, record why and skip it.

## Roadmap

`ROADMAP.md` is the plan of record: phased go-pflow parity, each phase held
to goldens go-pflow generates. Its Status table is the answer to "how far is
Rust"; update it in the same commit as the code.

## Build & Test

```bash
cargo test --workspace              # All tests
cargo test -p pflow-zk              # Foundation crate only
cargo test -p pflow-zk-arkworks     # Arkworks prover
cargo test -p pflow-solver          # ODE + SSA (incl. the byte-exact SSA goldens); the full workspace build is slow
```

### Packages

`make package-check` (`scripts/package-check.sh`) answers whether the crates
that go to crates.io (every one without `publish = false`) build from their
packages alone: in a throwaway copy it packages them, runs the tests they ship,
and builds new projects on them only as packaged. It never publishes. Run it on
gir or workbit after a version bump or a change to a crate's files.

`scripts/publish-crates.sh` lists what would go up, in dependency order, and
`--publish` publishes it from a clean tree at the release tag. That cannot be
undone, so it waits for Matt's word. A published crate needs a version on every
path dependency, a `README.md` with a tested example, and a `LICENSE` symlink.

A file a crate reads must be inside that crate, or `cargo package` leaves it
out. `pflow-solidity/testdata/conformance.json` is a symlink to pflow-cel's
file for that reason: one copy in git, a real file in the package. Never
replace it with a copy (`tests/vectors_source.rs`). A test that reads another
crate's files is listed in its crate's `exclude`.

### Portable SSA (`pflow_solver::ssa`)

`crates/pflow-solver/src/ssa/{mod.rs, rng.rs, portable_log.rs}` is the Rust
port of the four-language byte-exact Gillespie direct method: SplitMix64 →
xoshiro256** (`u64` wrapping ops, no `rand`), a ported fdlibm/Go `log`
(`plog`; **never `f64::ln`** on this path — glibc differs at `ln(3.0)`), and a
fixed evaluation order for every sum and comparison. `SsaModel` is its own
**ordered** model (`PetriNet` uses `HashMap`s); `SsaModel::from_petri_net`
converts when the caller supplies the order.

`tests/fixtures/ssa/*.json` are byte-identical copies of
`go-pflow/stochastic/testdata/portable/` (README there names the commit and
sha256s); `tests/ssa_parity.rs` asserts `==` on every double across all six
fixtures (`chain`, `sir`, `dimer`, `coffeeshop`, `gates`, `timed`) and fails
if any is missing. A mismatch is a bug in the port, never a reason to regenerate.
serde_json is a **dev-dependency only** (pflow-solver's runtime dependencies
are `pflow-core`, `pflow-metamodel` and `pflow-tropical`, no external crates)
and is built with `float_roundtrip`: its default float parser misreads
`0.47140452079103085` in `chain.json` by one ulp, which
`golden_floats_round_trip` guards against.

### Chemical Langevin SDE (`pflow_solver::ssa::sde`)

`crates/pflow-solver/src/ssa/sde.rs` — the third leg of the Petri.jl
ODEProblem/JumpProblem/SDEProblem trio (go-pflow ROADMAP.md G6), a submodule
of `ssa` so it can reuse `Compiled`/`CompiledModel`'s private stoichiometry
fields directly rather than adding new public surface. Continuous state via
Euler-Maruyama (20 fixed internal substeps per reported grid point), but with
the net's own intrinsic firing noise rather than SSA's discrete events or the
ODE's none at all. Refuses a gated model (read arc, inhibitor, reachable
capacity) exactly as `Forecast`/`SimulateSDE` do on the Go side — those have
no continuous analogue.

Two pinned primitives it needs beyond SSA's: `combinations_real`, the
continuum generalization of SSA's exact `combinations(m, w)` (agrees at every
integer, goes negative below `x = w-1` by design — the propensity clamps it
at zero, documented in the function's own doc comment); and `GaussianSampler`,
a Marsaglia-polar `normal()` built only from `sqrt` (IEEE-754-exact
everywhere, unlike `ln`, so it needs no port) and the already-pinned `plog` —
deliberately not Box-Muller, which would need a second ported transcendental.
`GaussianSampler`'s spare-value cache is load-bearing: two consecutive
`normal()` calls on one accepted `(u1, u2)` draw must return `u1*mul` then
`u2*mul` from that same pair, or the stream diverges from go-pflow's from the
second value on (`normal_matches_go_reference_vectors` pins Go's own
`portable_test.go` vectors at seed 42 — Go is the reference implementation
here, there being no external SDE spec).

Part of the byte-exact cross-language contract the way SSA's goldens are:
`tests/fixtures/sde/*.json` (byte-identical copies of go-pflow's
`cmd/sde-goldens` output, pinned in `go-pflow.lock`) are asserted `==` on
every double by `tests/sde_parity.rs` — landed 2026-09-10, and now also held
against pflow-xyz's `parity/sde/` (the same five fixtures, replayed by
`petri-sde_test.ts`), closing the three-way go-pflow/pflow-rs/pflow-xyz
contract. In addition, the consistency tests in `sde.rs` mirror go-pflow's
`stochastic/sde_test.go` (linear-chain mean tracks SSA, SIR-at-scale
variance tracks SSA, weight-2 dimerisation tracks SSA rather than the ODE's
different rate law), checked directly against this crate's own `simulate`
rather than a separately-built ODE reference.

## ZK Proofs

One backend proves the statement: "transition T transforms marking M into M'." (The risc0 zkVM backend, `pflow-zk-risc0`, was removed 2026-10-21 — see ROADMAP.md, *Not ported, on purpose*.)

### arkworks (structural)

Compiles net topology into R1CS constraints directly. Circuit structure:
1. Poseidon hash pre-marking -> assert equals public `pre_state_root`
2. Poseidon hash post-marking -> assert equals public `post_state_root`
3. Compute delta from incidence matrix (baked as circuit constants)
4. Assert `post[p] == pre[p] + delta[p]` for all places
5. Assert enabledness via non-negative remainder witnesses

Uses BN254 curve + Groth16 (128-byte proofs, ~2ms verification).

### Feature flags

```toml
pflow = { features = ["zk-arkworks"] }       # Groth16 prover
pflow = { features = ["zk"] }                # Shared traits only
```

## MCP Server (`pflow-mcp`)

An MCP (Model Context Protocol) server that exposes Petri net tools. Configured in `.mcp.json`:

```json
{ "mcpServers": { "pflow": { "command": "cargo", "args": ["run", "-p", "pflow-mcp"] } } }
```

### Tools

Every tool accepts a model as DSL S-expression text, the tokenmodel
Schema's native JSON, pflow.xyz Shape A JSON, or `pflow_metamodel::Model`
Shape B JSON (`tools::convert::parse_any_model`). Response shapes follow
go-pflow's types field for field where one exists (`verify.Report`,
`mining.ConformanceResult`); `pflow_*` tools (`pflow_build`, `pflow_fire`,
`pflow_equilibrium`) are pflow-rs-only extras.

| Tool | Purpose |
|------|---------|
| `petri_validate` | Parse model, return structure summary and content-addressed ID (CID) |
| `pflow_build` | Parse model, return places, transitions, arcs, and initial state |
| `petri_analyze` | Incidence matrix (input/output/delta per transition), enabled transitions |
| `pflow_fire` | Fire discrete transitions step-by-step, return token state after each step |
| `petri_simulate` | ODE simulation over time, return downsampled time series |
| `petri_stochastic` | Portable Gillespie SSA (seeded, byte-exact across the four implementations): ensemble mean/stddev per place on a fixed grid |
| `pflow_equilibrium` | Find steady state of ODE system |
| `petri_verify` | Check declarative properties (proved/refuted/unknown + counterexample), shorthand or object grammar |
| `petri_invariants` | Minimal-support P-/T-invariants and structural-boundedness cover |
| `petri_conformance` | Replay an event log against a model: fitness, precision, F-score, per-trace diagnostics |
| `petri_scenario` | What-if: override marking/rates/schedule (or compare named `scenarios`), run the model's own stochastic engine |
| `petri_extend` | Apply structural operations (add/remove place/transition/arc/event/binding) to a model |
| `petri_diff` | Structural differences between two models |
| `petri_canonical` | Content-addressed identifier — the real ecosystem CID when the input is JSON-LD-shaped, else a labelled identity hash |
| `petri_lumping` | Ordinary CTMC lumpability: the coarsest partition of the reachable state space that is itself an exact-answer CTMC |
| `petri_dataset` | Synthetic event log from a seeded stochastic playout |

### DSL Syntax

Models are passed as S-expression strings. The root keyword is `schema` (not `petri-net`):

```lisp
(schema MyNet
  (version v1.0.0)
  (states
    (state p0 :kind token :initial 5)
    (state p1 :kind token :initial 0)
    (state data0 :type uint256)          ; :kind data is default
  )
  (actions
    (action t0)
    (action t1 :guard {p0 >= 2})
  )
  (arcs
    (arc p0 -> t0)                       ; weight 1 (implicit)
    (arc t0 -> p1)
    (arc p1 -> t1 :keys (from))          ; keyed arc for mappings
    (arc t1 -> p0 :value amount)
  )
  (constraints
    (constraint conserve {sum(p0, p1) == 5})
  )
)
```

**Key DSL rules:**
- `state` — `:kind token` for ODE/discrete places, `:kind data` (default) for metadata
- `action` — transitions; optional `:guard {expr}` for enablement conditions
- `arc` — `source -> target`; optional `:keys (...)` and `:value`
- All arcs have implicit weight 1.0
- Line comments with `;`

## Key Types

- `PetriNet` — places (`HashMap<String, Place>`), transitions, arcs; all use `f64` for ODE compat
- `IncidenceMatrix` — canonical (sorted) integer representation for ZK circuits
- `PetriProver` trait — `setup()`, `prove()`, `verify()`, `verifying_key()`
- `State = HashMap<String, f64>` — place label to token count
- `Marking = Vec<i64>` — integer marking in canonical place order (ZK)

## Papers

Papers live in `papers/<slug>/main.tex`. No local LaTeX install — build on pflow.dev.

### Existing papers

| Slug | Title / Topic | PDF |
|------|---------------|-----|
| `integer-reduction` | Incidence matrix reduction for ZK circuits | `incidence-reduction.pdf` |
| `earned-compression` | Tropical geometry and earned compression | `earned-compression.pdf` |

### Creating a new paper

1. Create the directory and `main.tex`:
   ```bash
   mkdir -p papers/<slug>
   ```
2. Use an existing paper as a template — both share a common LaTeX preamble (amsmath, booktabs, listings, hyperref, geometry). Copy one and replace the content:
   ```bash
   cp papers/earned-compression/main.tex papers/<slug>/main.tex
   ```
3. Edit `papers/<slug>/main.tex` with the new content.
4. Add the paper to the table above in this file.

### Building papers (remote, on pflow.dev)

```bash
# Build any paper (replace <slug> and <output-name>)
ssh pflow.dev "cd ~/Workspace/pflow-rs && git pull && cd papers/<slug> && pdflatex -interaction=nonstopmode main.tex"
scp pflow.dev:~/Workspace/pflow-rs/papers/<slug>/main.pdf papers/<slug>/<output-name>.pdf

# Examples:
ssh pflow.dev "cd ~/Workspace/pflow-rs && git pull && cd papers/integer-reduction && pdflatex -interaction=nonstopmode main.tex"
scp pflow.dev:~/Workspace/pflow-rs/papers/integer-reduction/main.pdf papers/integer-reduction/incidence-reduction.pdf

ssh pflow.dev "cd ~/Workspace/pflow-rs && git pull && cd papers/earned-compression && pdflatex -interaction=nonstopmode main.tex"
scp pflow.dev:~/Workspace/pflow-rs/papers/earned-compression/main.pdf papers/earned-compression/earned-compression.pdf
```

### Conventions

- Each paper directory contains `main.tex` (source) and a named PDF (committed for distribution)
- Papers can cross-reference each other and reference pflow-rs crate code/tests as evidence
- Use `\cite{}` with a local `\begin{thebibliography}` block (no .bib files needed for single papers)
- Figures: prefer TikZ or listings over external image files
- Keep PDFs up to date: rebuild and commit after edits

## Architecture Notes

- Places/transitions sorted alphabetically in `IncidenceMatrix` for deterministic circuit construction
- Arc weights rounded from `f64` to `i64` at the ZK boundary (ODE uses continuous, ZK uses discrete)
- The vectorized ODE solver (`pflow-solver`) groups arcs by transition identically to `IncidenceMatrix`
- Book chapters 12-13 (book.pflow.xyz) cover the gnark (Go) reference implementation

## Decommissioning

Rust port of go-pflow. No service, no host, no data.

See [Archiving, backing up and taking down a project](../stackdump-com/CLAUDE.md#archiving-backing-up-and-taking-down-a-project) for the ecosystem-wide procedure and the ordering. This section records only what **this** project holds, which is the part that differs.

No host checkout and no untracked data — nothing to back up beyond git itself.

**Specific to this project:**

- Published crates cannot be unpublished; `cargo yank` marks a version unusable without removing it.
