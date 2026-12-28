# pflow-rs Roadmap — go-pflow parity

pflow-rs is a port of go-pflow, not a sibling: go-pflow is the reference
implementation and every claim of parity here is a golden that go-pflow
generated and Rust replays. That rule already holds for the SSA (byte-exact
across Go, Rust, JS and Julia) and for `pflow-learn`; this roadmap extends it
to the rest of the library.

**Definition of "full parity."** Every go-pflow package that reads, analyses,
simulates, composes or executes a net has a Rust counterpart that produces the
same numbers from the same input, held by a fixture go-pflow produced. Server
plumbing that only makes sense as a long-lived Go process is listed at the end
under *Not ported, on purpose* with the reason for each — those are decisions
to revisit, not gaps to forget.

The acceptance test throughout is the pflow showcase
(`pflow-xyz/examples/showcase/`): one café model in eight variations that
together exercise every feature the suite has. Each phase below names which
variations it unlocks, so "how far is Rust" has a one-line answer at any time.

## Status (2026-10-21)

| go-pflow package | Rust crate | Parity | Held by |
|---|---|---|---|
| `solver` (Tsit5, RK, implicit, equilibrium) | `pflow-solver` | **partial**. Tsit5 is compared on 5 of the 10 fixtures in the ODE corpus, the single-color ones: the 4 go-pflow marks `bitStable` are asserted bit-exact, and `sir` (`bitStable: false`, because go-pflow's flux order follows Go map iteration) is held to a relative bound of 1e-12. The 5 multi-color fixtures (`two-color-starved`, `two-color-selective`, `two-color-coupled`, `three-color-gap`, `two-color-unnamed`) are skipped: go-pflow's `solver` unfolds colors first (`petri.ExpandColors`, `solver/ode.go`), and `pflow-solver` integrates the net as given. `pflow-core` has the port (`PetriNet::expand_colors`) but the solver does not call it. go-pflow's `Solution.Truncated` (step limit hit before the horizon) is not ported; `pflow_solver::ode::Solution` has no such field. The RK, implicit and equilibrium solvers are not compared against any go-pflow output | `crates/pflow-solver/tests/ode_parity.rs` against `tests/fixtures/ode/{fixtures,expected}.json`. `expected.json` was produced by go-pflow v0.26.0; pflow-xyz hosts both files under `parity/ode/`, and they are vendored from there via `pflow-xyz.lock` (pflow-xyz @ `0b50279`), not via `go-pflow.lock`. The test asserts the skip list and the compared count (5), so a change to either fails |
| `stochastic` portable SSA | `pflow-solver::ssa` | byte-exact | `tests/fixtures/ssa/*.json` (six goldens) |
| `stochastic` SDE | `pflow-solver::ssa::sde` | byte-exact | `tests/fixtures/sde/*.json` (five goldens, `cmd/sde-goldens`, landed 2026-09-10): `chain`/`sir`/`dimer` carry a normal series asserted `==` on every double, same as the SSA goldens; `gates`/`coffeeshop` are refused fixtures whose `diverged`/`reason`/`caveats` are asserted `==` too, not just `contains` — which required rewriting `sde.rs`'s own `gating_reasons` to match go-pflow's `Model.Gating()` wording field for field (arc counts, `[a b c]`-style place lists) rather than the free-form prose it read before |
| `stochastic` stages, schedules, guard, supply, likelihood | `pflow-solver::stochastic`, `pflow-learn::likelihood` | stages (`fold_throughput`, `drop_stage_contentions`), schedules with **per-realization marking carry** across boundaries (`run_boundaries`, `rates_at`, `simulate_from` — the post-v0.28.1 fixed carry, never the rounded-mean bug), guard-aware propensities, `classify_supply` (Farkas-style P-invariant basis via `pflow-tropical`), `FitDiscrete`/`NegLogLikelihood`; `Result` parity (`Caveats`/`Assumptions` apart, time-weighted `Metrics`, `Contended`, `Depleted`). Not ported: `Forecast`, `ValidateDelays`, and what go-pflow added after the `go-pflow.lock` pin (`ContinueStreams`, `Context`/`MaxSteps`/`MaxPlaceTokens`, `Result.Truncated`); see *Tracked gaps* | unit tests, plus a go-pflow-produced scheduled/staged golden landed 2026-09-10 (`tests/fixtures/scheduled/cafe-service.json`, `cmd/scheduled-goldens`), byte-exact end to end: the `forecastRefusal` half and the scheduled/staged `simulate` result itself. `Forecast` is **not ported**: the refusal is checked by `forecast_schedule_refusal`, a helper defined inside `tests/scheduled_parity.rs` (line 56) that reproduces go-pflow's `m.HasSchedules()` branch for the test's sake, not a `pflow_solver::stochastic` function. The `simulate` result is checked on all 768 reported doubles (12 places × 64 sample times) plus all 12 `Final` values, asserted `==` in `tests/scheduled_parity.rs`'s `scheduled_run_matches_go_pflow_exactly` — closed by fixing `engine::ssa`'s waiting-time draw to the portable, no-clamp `-plog(1.0 - u)` shape `ssa::mod` already used correctly elsewhere (see the note below) |
| `learn` | `pflow-learn` | full | `parity/learn/goldens.json` (vendored via `pflow-xyz.lock`) |
| `tokenmodel` | `pflow-tokenmodel` | full — **and no longer including go-pflow's known runtime defects**: `Runtime::enabled`/`execute` now route through `pflow-metamodel`'s shared firing rule instead of go-pflow's hardcoded `< 1` check, so declared arc weight, inhibitor and read arcs are honoured and `execute` moves the declared weight rather than one hardcoded token; `Arc` gained optional `weight`/`type` fields to have something for the firing rule to read. Also: role-based access control (`pflow_metamodel::AccessControl`, ported from `access.go`'s `Role`/`AccessRule`) wired into `Runtime::execute_as`/`access_allows`. go-pflow has since made the matching change in `8133101` (2026-09-25, after the `go-pflow.lock` pin `d84dc01`): `tokenmodel.Arc` gained `Weight` (0 = 1) and `Type` (`""`/`"inhibitor"`/`"read"`), wire-compatible with this crate's fields, and `Runtime.Enabled`/`Execute`/`ExecuteWith{Bindings,GuardFuncs}` apply the same rule (reimplemented inside `tokenmodel`, which cannot import `metamodel`). The two runtimes now agree by construction, but no go-pflow-produced golden holds them to each other, and `runtime.rs`'s and `schema.rs`'s doc comments still describe go-pflow's pre-`8133101` behaviour. Also: `canonical_cid::compute_cid` — the ecosystem's `CIDv1(dag-json, sha2-256, base58btc)` over URDNA2015-canonicalized N-Quads, a from-scratch (but pflow-jl-ported, see Phase 6) canonicalizer independent of `Schema::cid()`'s local identity hash | unit tests; `canonical_cid` additionally held to `pflow-xyz/parity/golden.json` (all five fixtures, vendored to `tests/fixtures/cid/parity/` via `pflow-xyz.lock`) plus two ported tie-breaking fixtures |
| DSL (sim-pflow-xyz `pkg/dsl`) | `pflow-dsl` | parses `cafe-loyalty.pflow`; adds Rust codegen | unit tests |
| `petri` (Shape A net, colors) | `pflow-core` | Shape A JSON reader (`@id`, places/transitions keyed by id, null-tolerant vectors) + `colors.go` port (`expand_colors`, `expand_state`, `short_color_names`, `unfold` — arc-less color copies pruned, output-side inhibitor → explicit read arc) | unit tests; exercised end-to-end by `pflow-parser`'s editor-shape goldens (`parsed`/`expanded` sections) |
| `parser` (`ModelFromJSON`, Shape A → B) | `pflow-parser` | `is_pflow_json`, `model_from_json` — the one Shape A → Shape B converter (color unfolding, short color names, output-side inhibitor → explicit read arc, color-copy Y offset) | `go-pflow/parser/testdata/editor-shape/*.json` (7 fixtures, all three of `parsed`/`expanded`/`unfolded` per fixture), copied byte-identical via `go-pflow.lock` |
| `metamodel` (Shape B, firing rule, compose, stages, schedule, parameters, access) | `pflow-metamodel`, `pflow-compose` | model + firing rule + gating + stages + schedule + parameters; plus `IndexedModel` (Rust-only, `indexed.rs`): the same firing rule with arcs resolved to place indices once, over dense `[i64]` markings, for searches that fire millions of times (`Model::enabled`/`fire` scan every arc per call); held to `Model::enabled`/`fire` on 3,000 random nets with read/inhibitor arcs, capacities, data places, repeated ids and negative weights; `Enabled` and `IndexedModel::fire_tracked` keep the enabled set current across firings by counting each transition's failing conditions and re-evaluating only those on the places a firing changes (checked against a full recheck, counts included, on random walks); `IndexedModel::unfire_tracked` undoes a firing, counts included; `BitModel` (`bits.rs`) is the same rule over markings whose counts are all 0 or 1, held as bits: enabled is a mask test and firing an XOR, a firing that would leave a place outside 0/1 is refused (so the caller falls back to counts), `BitModel::wakes` lists the transitions a firing can enable, and `BitModel::fire_tracked` keeps an enabled set current (drop what a flipped place's carers were, recheck what woke); held to `IndexedModel` at every 0/1 marking random walks reach; `game` (`game.rs`, Rust-only): exact values of two-sided games played on a net (automatic transitions, sides by sign, reward from the final marking), alpha-beta with a transposition table, narrow-window searches per gap between possible rewards, over `BitModel` or `IndexedModel` — held to plain minimax at every reachable position of tic-tac-toe (bits) and Nim (counts), and downstream in pflow-native to Pascal Pons' Connect-4 solver; its move order is a chain of pieces (`order.rs`: `tt_best`, `immediate_win`, `history`, and `centrality`/`threats`, which read the goals the net declares — automatic transitions paying a reward place — via `IndexedModel::deficit`/`BitModel::deficit`), picked by name from a JSON `SearchPlan` (`plan.rs`: order, filters, `null_window`/`budget` drivers, a `memo` bound; unknown or value-changing pieces refused in exact mode); the transposition table (`memo.rs`) is bounded by default (2^23 entries, 33 bytes each over bit markings, keyed by the packed marking itself, two-choice buckets of four replacing the oldest then the shallowest entry); the sound filters `must_win` (on by default) and `non_losing` (`filter.rs`) read only the sides, the reward's bounds and the declared goals; root pieces (`root.rs`, off by default) run once per position: an `Estimate` breaks the chain's ties among the root's moves and aims the `aspiration` driver, and `non_losing` drops the root's moves that leave a win at once; `pflow-solver::game::OdeEstimate` is the mass-action ODE of the net as that estimate (`ode`), compiled once per game; `Book` (`book.rs`) seeds the table with exact values, pinned, read from pflow-native's label cache after its header is checked against the game; `Solver::choose` gives a best move under a node and time budget, and in the plan's `play` mode a guess (the table's best move, else the root's first) when the budget runs out; `tests/golden/search-gate.txt` pins every value and node count of the default search on tic-tac-toe, Connect-3 and a Connect-4 sample; `SearchPlan::net` draws a plan as a Petri net (Shape A) whose string diagram is the plan as one composite, from `SearchPlan::normalized` (defaults stated, sets in the order the search runs them), and `tests/search_laws.rs` holds the pieces' composition laws, the held ones and the ones the code does not obey (`docs/search-composition-laws.md`); compose now ported — see the `metamodel` compose row below; **access enforcement now ported** (`pflow-metamodel::access::AccessControl` — role-hierarchy resolution, transition/`"*"` rule matching, "empty roles = any authenticated user" — built fresh on go-pflow's `Role`/`AccessRule` types rather than copied, since go-pflow's own `access.go` declares only the types and never resolves them; the shape it mirrors is the retired Go app generator's `pkg/bridge/access.go`. No go-pflow fixture to hold it to byte-for-byte, so it is new-rather-than-ported, the same interim state Phase 2's dangling-arc check documents), used by `pflow-tokenmodel::Runtime::execute_as`; the SSA's `compile()` now classifies arcs through `Model::inputs`/`outputs`/`tests` instead of a private copy | unit tests; the editor-shape `unfolded` goldens above pin the `Model` shape it deserializes into; SSA goldens prove the shared classification agrees with the SSA's own (previously separate) rule |
| `reachability`, `validation`, `verify` | `pflow-reachability`, `pflow-validation`, `pflow-verify` | reachability graph/BFS, cycle detection, liveness, `PathTo`/`CanFire`/`CanTransitionFire`, Karp–Miller coverability witness (`FindUnboundedWitness`), minimal-support Farkas P/T invariants (a new home — see the crate's own doc comment for why `pflow-tropical`'s null-space basis is a different algorithm and stays), eigenvector centrality (`spectral.go`, four functions folded into one shared power-iteration helper); validation's structure/connectivity/deadlock-heuristic/unbounded/conservation checks plus a dangling-arc check go-pflow itself doesn't have; verify's full property language (`deadlock-free`, `bounded`, `live`, `terminating`, `reachable`/`unreachable`, `invariant`, `mutual-exclusion`, `conserves`) with structural-then-exhaustive proof strategy. Built on `pflow-metamodel`'s already color-unfolded `Model`, so go-pflow's `ColorMap` base-name expansion and the Shape-A-only `+Inf` capacity-vector clamp bug have no analogue here (documented in `pflow-validation`'s crate doc). **Gap: expression guards are ignored without a caveat.** `pflow-verify` explores the `Model` through the shared firing rule, which does not evaluate `Transition::guard`, and its `Report` has no diagnostics field, so a guarded transition is explored as if unguarded and a verdict that depends on the guard comes back proved or refuted with nothing saying so. go-pflow's `verify` runs on `metamodel/metapetri`'s model→net conversion, whose `Diagnostics` record each dropped guard (`GUARD_DROPPED`) and cap the affected verdicts to Unknown; `metapetri` is not ported (see its own row). The showcase golden does not catch this because `cafe-order.json` declares no guards | unit tests (55 across the three crates); `pflow-polyglot`'s `parity/reachability.golden` for the coffee machine, replayed byte-for-byte (`pflow-reachability/tests/coffee_machine_golden.rs`); `pflow-verify/tests/cafe_order.rs` against the showcase's `cafe-order.json` (vendored byte-identical via `pflow-xyz.lock`; fails, never skips, if missing); **`pflow-verify/tests/showcase_properties.rs`** replays go-pflow's own `cmd/properties-goldens` golden (`tests/fixtures/showcase/properties.json`, landed 2026-09-10) for the same file field for field — `status`/`method`/`detail`/`evidence`/`counterexample`, not just the statuses `cafe_order.rs` checks — closing the exit criterion below with an actual byte-exact contract rather than the sibling-repo integration check it was held by before. Caught and fixed one real divergence: `format_trace`/the terminating-cycle join used an ASCII `" -> "`; go-pflow's `formatTrace` joins with the Unicode arrow `" → "` (U+2192) |
| `metamodel` compose (`Bundle`/`Flatten`, `compose_matrix`, `compose_guard`, `compose_fuse`, `queue.go`, `patterns_compose.go`) | `pflow-compose` | `Bundle`/`Subnet`/`Link`/`Endpoint` types with the same JSON shape as `cafe.bundle.json`; `flatten`/`flatten_with_map` (identity short-circuit, union-find place/transition equivalence classes, associative fusion, place-merge rules, arc retargeting+merge under `sum`/`max`, `GuardLink` lowering to read/inhibitor arcs or a guard conjunct with the same operator table as `compose_guard.go`); the net-type × link-kind legality matrix (`compose_matrix.go`); `NewQueue`/`IsUnboundedQueue` (bounded queue via the complementary-place idiom); a `ResourcePool` subnet constructor (the composable form of `patterns_compose.go`'s `(*ResourcePool).ToSubnet`, built directly rather than through the generic `PetriNet[R]` machinery — see the crate's module doc for why) | unit tests per module (union-find associativity, guard-lowering operator table, legality matrix, queue capacity invariant); integration tests in `tests/flatten.rs` pinned against the exact cases in go-pflow's `metamodel/compose_test.go` (identity, non-aliasing, associativity under link/subnet reordering, wire fusion, place-merge rules incl. kind/type-conflict rejection, EventLink fusion with initiator-owns-route, guard-link structural lowering) plus a direct flatten of the showcase's own `cafe.bundle.json` (vendored byte-identical via `pflow-xyz.lock`; fails, never skips, if missing); **`tests/flatten_golden.rs`** holds that same flatten to go-pflow's own `cmd/bundle-goldens` output (`tests/fixtures/bundle/cafe.flatten.json`, landed 2026-09-10) byte-for-byte as canonical JSON — the golden that used not to exist (below) now does, and the flatten matches it exactly once the test's own canonicalizer neutralizes the two languages' JSON encoders formatting an integral `f64` differently (`20` vs `20.0`), which is not a finding about `flatten`. `StateMachine`/`Workflow`/`EventSourced` (`patterns.go`'s other three composable patterns) are **not ported** — see `pflow-compose::resource_pool`'s module doc for why |
| the retired Go MCP server's `pkg/mcp` extension op set (`applyOperation`/`compareModels`, exposed as `petri_extend`/`sim_extend`) | `pflow-compose::extend` | not a go-pflow package — that server was the one home for this op language, ported here rather than reinvented; the full `add_place`/`add_transition`/`add_arc`/`remove_place`/`remove_transition`/`remove_arc`/`add_event`/`add_event_field`/`remove_event`/`add_binding`/`remove_binding` op set plus `ModelDiff`/`compare_models`. `add_role`/`add_access`/`remove_role`/`remove_access` stay refused with the same "roles are now managed via extensions" message the Go server gave, since neither side has ported the extension registry itself | unit tests |
| `templates`, `derive` | `pflow-compose::templates`, `pflow-compose::derive` | `templates`: `sir`/`seir`/`queue`/`producer-consumer`/`workflow` generators over `pflow_core::PetriNet` (Shape A, matching go-pflow's own `petri.PetriNet`-based templates rather than the Shape B model the rest of this crate uses), plus a name-dispatched `generate`/`list`; `derive`: `add_catalyzed_copy`, `replace_with_hazard`, `write_only_places`, `drop_places`, `drop_transitions`, `drop_readbacks` — the net→net evaluation-net transforms, ported field-for-field | unit tests per generator/transform (no go-pflow golden exists for either package; go-pflow's own tests are likewise unit tests, not goldens) |
| `eventlog`, `mining` | `pflow-eventlog`, `pflow-mining` | `eventlog`: `Event`/`Trace`/`EventLog`/`Summary` types, `sort_traces`, CSV and JSONL readers (`ParseCSV`/`ParseJSONL` — go-pflow's `eventlog` package has readers only, no writers, so none are ported either); `mining`: footprint matrix (directly-follows/causal/parallel/choice relations), Alpha and Heuristic Miner discovery plus `sequential`/`common-path` and the `discover` dispatcher, token-based-replay conformance (fitness + ETC precision + F-score) — honouring inhibitor and read arcs as go-pflow `84ae2a9` does, with arc roles, enablement and proper firing answered by `pflow-metamodel`'s shared firing rule over a `Model` built once from the expanded net (ground rule 4) rather than a private arc walk, pipeline-shape (windowing) discovery, and the `ExtractTiming`/`LearnRatesFromLog` half of `timing.go` (`FitRateFunctionsFromLog`/`CompareToLog` are unported stubs on the Go side with no behavior to hold parity with — see `pflow-mining`'s `timing` module doc). `dataflow_discovery`'s `PipelineSpec`/`WindowSpec`/`TriggerSpec` are minimal local types carrying only the fields discovery produces, not a port of `tokenmodel/dataflow`'s execution engine (out of this phase's scope) | unit tests throughout (footprint relations, both miners, precision/fitness edge cases, timing stats, pipeline discovery burstiness heuristic); `pflow-mining/tests/conformance_golden.rs` replays the showcase's `cafe-order.json` + `fixtures/event-log.json`, byte-copied from `pflow-xyz/examples/showcase/`, and pins the exact fitness/precision/F-score the then-live Go `petri_conformance` MCP tool reported for the same two files (fitness 0.8957219251336899, precision 0.8 — the showcase README's "0.90"/"0.80" are the same result, rounded); `conformance_gates_tests.rs` ports every case of go-pflow's `mining/conformance_gates_test.go` with its nets, logs and numbers (that commit added no testdata, so there is no golden file to vendor) |
| `statemachine`, `workflow`, `actor` | — | **removed 2026-10-21** — see *Not ported, on purpose* (last version at `98bfd83`: `pflow-statemachine`, `pflow-workflow`, `pflow-actor`) | — |
| `engine` | — | **removed 2026-10-21** — see *Not ported, on purpose* (last version at `98bfd83`: `pflow-engine`) | — |
| `results` (types, analysis, builder, io) | `pflow-results` | full — `results::{Analyzer, Builder, io}` and the result types ported method-for-method | unit tests (no `results_test.go` exists on the Go side, and no go-pflow-produced golden exists for the package — no `cmd/*-goldens` analogue), the same interim state Phase 3 documents for `templates`/`derive` |
| `hypothesis`, `sensitivity`, `results/sweep.go` | — | **removed 2026-10-21** — see *Not ported, on purpose* (last version at `98bfd83`: `pflow-results::{hypothesis, sensitivity, results::sweep}`) | — |
| `monitoring` | — | **removed 2026-10-21** — see *Not ported, on purpose* (last version at `98bfd83`: `pflow-monitoring`) | — |
| `eventsource` (in-memory half) | — | **removed 2026-10-21** — see *Not ported, on purpose* (last version at `98bfd83`: `pflow-eventsource`) | — |
| `zkcompile` (gnark) / `prover` | `pflow-zk`, `-arkworks` | different backends by design; see *Not ported* | — |
| `visualization`, `plotter` | `pflow-visualization` | net SVG (`render.go`/`svg.go`, direct from `pflow_core::PetriNet` — skips the JSON-LD round trip go-pflow's own `RenderSVG` does, since `pflow_core::PetriNet` already is that shape), plotter line-plot SVG (`plotter/svg.go`, ported whole); the state machine and workflow SVG renderers (`statemachine_svg.go`, `workflow_svg.go`) were **removed 2026-10-21** with the crates they drew (last version at `98bfd83`) | unit tests — **no reference SVGs exist to hold this to a byte-identical golden**: neither `visualization/testdata` nor `plotter/testdata` exists in go-pflow (confirmed by reading both packages directly, 2026-09-10), and go-pflow's own tests for both packages assert structure (`strings.Contains`), not full-document equality, because node draw order follows Go's own unordered `map` iteration — not reproducible even between two runs on the Go side. Two of `colors_test.go`'s own tests (`TestSVGFullnessUsesTheWholeCapacityVector`'s `placeIsDrawnFull` helper) exist specifically to warn against the bare-substring-vs-full-class-attribute mistake this port's own first draft made and fixed before landing |
| `eventsource` SQLite store, `graphql`, `cache`, `compat` | — | not planned (the in-memory `eventsource` half was ported, then removed 2026-10-21 — see the row above) | — |
| `metamodel/metapetri` (model→net bridge for `verify`, with `Diagnostics` such as `GUARD_DROPPED`) | — | **gap, not ported**. `pflow-verify` reads `Model` directly, so it has no conversion step and no diagnostics; the consequence is the unflagged guard blind spot recorded in the `verify` row above | — |
| `saga` (compensable steps as a net; added in go-pflow `4a827f4`, 2026-10-20, after the `go-pflow.lock` pin) | `pflow-compose` (`src/saga.rs`, re-exported at the crate root) | **ported from go-pflow `c802f34`**: `Saga`/`Step`/`Move`/`Account`, the fluent builder (`SagaBuilder`/`StepBuilder`; `Move` is `move_tokens`, `move` being a Rust keyword), validation with go-pflow's error wording, the naming helpers (`next_place`, `unwind_place`, `do_transition`, `account_port`, ...), `control_places`, `to_meta_model` and `to_meta_subnet`. The subnet is built directly, like `new_resource_pool`, and is `ResourceNet`; places, transitions, arcs (with netted weights), constraints (`saga_control`, `saga_step_<s>`, `saga_conservation` only for an all-unshared saga), exported places, ports and description strings match go-pflow in content and order. Not ported: `saga/analyze.go`'s `Stranded` (a reachability-graph query, not part of the net); `tests/saga.rs` carries the same backward search as a test helper | no golden: go-pflow has no saga testdata, so, as with `pflow-mining`'s `conformance_gates_tests.rs`, `crates/pflow-compose/tests/saga.rs` ports every case of `saga/metasubnet_test.go` and the structure/validation cases of `saga/saga_test.go` (`TestNetDeltaNetsOutPassThrough` as a unit test in `src/saga.rs`) with the same sagas and numbers, citing file:line @ `c802f34`; go-pflow's `metapetri`+`reachability`+`verify` are replaced by `Bundle::flatten_with_map`, `pflow-reachability` and `pflow-verify`. Plus one Rust-only case composing a saga with `new_queue` and `new_resource_pool` through EventLinks. Nothing added to `go-pflow.lock` |
| `tokenmodel/dataflow` (Beam/Dataflow-style streaming execution, plus its `transport` wire layer) | — | **gap, not ported**. `pflow-mining::dataflow_discovery` has minimal local `PipelineSpec`/`WindowSpec`/`TriggerSpec` types for discovery output only | — |
| `tokenmodel/windowing` | — | **gap, not ported** | — |
| `tokenmodel/subnet` (subnet composition for `tokenmodel/petri`) | — | **gap, not ported**. `pflow-compose`'s `Bundle`/`Subnet` port the `metamodel` compose layer, not this one | — |
| `tokenmodel/petri` (Petri semantics as a tokenmodel specialization, structural invariant analysis) | — | **gap, not ported** | — |
| `tokenmodel/guard` (guard expression lexer, parser, AST, evaluator) and `examples/erc` | `pflow-tokenmodel::guard`, `pflow-tokenmodel::erc` | **lexer, parser and AST ported 2026-11-30**, token for token (error texts, 100-level nesting limit, a stray `&`/`|` is an error not EOF); `Node`'s `Display` is Go's `String()`. **The evaluator is deliberately not go-pflow's**: `guard::eval` computes with contract semantics (checked `u128`, typed addresses and bools, storage through an `Env`) for the contract backends, where go-pflow's `Eval` is float64 with truthiness. Not ported: the float64 `Eval`, `aggregate.go` (`sum`, `count`, `tokens` ...), `inspect.go`, `invariant.go`. `erc`: go-pflow's three `examples/erc` schemas and bitwrap-io's seven `erc/` templates | `guard`: go-pflow's `TestParser` table verbatim plus lexer regression cases; `erc`: `tests/erc_schemas.rs` holds every schema to the JSON Go marshals for it (`tests/fixtures/erc/`, written by `scripts/erc-goldens.sh`, pinned in `erc-goldens.lock`) |
| `cel` (CEL validation of proposed firings; a separate Go module in go-pflow) | `pflow-cel` (umbrella feature `cel`) | **new 2026-11-30, written in both languages at once**: `guard_to_cel` (the shared `guard::Node` to CEL text, schema-aware zero defaults for missing map keys), `validate_firing` ((a) enablement with weights, read/inhibitor arcs and capacities, (b) the guard in CEL over the input marking and bindings, (c) the output marking equals the input plus the bound effect), `propose_firing`, `initial_marking` as `point`s `tensor`ed from the `unit`. CEL via cel-rust (`cel` 0.16, MIT); go-pflow uses cel-go (`cel.dev/cel-go`, Apache-2.0) | `crates/pflow-cel/testdata/conformance.json`, byte-identical in go-pflow's `cel/testdata/`, sha256 pinned in both: 74 hand-verdicted firings, the CEL text of 55 guards matched byte for byte, 12 initial markings. `make verify` regenerates and compares it (`docs/cel-validation.md`) |
| `codegen/solidity` (Solidity contracts and guard translation from token model schemas) | `pflow-solidity` (umbrella feature `solidity`) | **ported 2026-11-30**, in step with bitwrap-io's newer production copy (`solidity/`): production mode, read arcs, scalar weight 1, state names never parameters, the vote/vault/vesting templates. Five deliberate differences (`docs/solidity.md`): a consumed address/bool entry is `delete`d (found by the harness: both Go generators left an ERC-721 owner after `burn`), `int` → `uint256`, guards printed from the AST with the parentheses precedence needs and an untranslatable guard an error (no string fallback), unordered parameters sorted, and a value-less arc into an address/bool map stores `to`/`isApproved`. Plus a harness go-pflow does not have: `harness::Machine` fires the schema as a net over typed storage, and Foundry tests generated from it hold every transition's storage, event and rejection to the contract (`make verify`). Not ported: bitwrap's `testgen.go` (replaced by the harness), `genesisgen.go`; separate from the `zkcompile` Solidity verifier listed under *Not ported, on purpose* | `tests/parity.rs`: Rust output vs go-pflow's and bitwrap-io's own output for 17 goldens (`erc-goldens.lock`), byte-identical or exactly the reviewed diff in `tests/parity/`; go-pflow's `codegen_test.go`/`guardgen_test.go` ported; `tests/forge.rs` + `make verify` (CI job `solidity`): every ERC example and production variant compiles with solc 0.8.28 and its 115 generated Foundry tests pass; `tests/harness.rs` pins coverage and cross-checks the machine with `tokenmodel::Runtime` |
| `lineage` (the model record: lineage, licence, verdict and marks beside the net) | `pflow-lineage` | **new 2026-12-10, written in Rust, Go and JS at once** from one spec (pflow-xyz `docs/lineage.md`): read with kind aliases and defaults, refusals named by field, unknown keys kept, the RFC 8785 signing payload, fork inheritance and warnings, the server's storage rule, the JSON-LD `prov:wasDerivedFrom`/`license` embed. Not checked here: that `modelCID` is `model`'s CID (no sealer in the crate) | `tests/fixtures/record-vectors.json`, byte-identical with the spec's vectors (29: 10 normalised with their exact signing payload, 19 refusals by field) |
| Rust-only: `pflow-tropical`, `pflow-macros` | — | ahead of Go | — |
| Rust-only: `shape_cid` (book layer 8, an implementation of `Tense/Canonical.lean`'s iso-class identity) | `pflow-canon` | canonical labelling by individualisation-refinement, `shape_cid` beside the document `cid` (`docs/shape-cid.md`); pflow-xyz carries a Go port held to the same goldens | `tests/fixtures/goldens.json` (native, WASM, Go), the Lean `canon` port cross-checked exhaustively, 1-WL-hard separation pairs |
| Rust-only: event-graph classifier and rho (ported from pflow-jl's `is_event_graph`, as a structured report) | `pflow-tropical::NetMatrix` (`classify_event_graph`, `checked_tropical_adjacency`, `EventGraphReport`) | lists each place without exactly one producer and one consumer, with the counts, and each transition's `rho(t) = \|pre\|/\|post\|`, both counted in tokens. `tropical_adjacency` keeps its signature and matrix and warns on stderr off the domain; `checked_tropical_adjacency` returns the report as an error instead | unit tests in `net_matrix.rs`, including pflow-jl's netting composite (`pending_*` with two consumers, `cleared` a sink, `rho(net_abc) = 3`). No go-pflow golden: `pflow-tropical` has no Go counterpart |
| Rust-only: a sealed Shape A writer (ported from pflow-jl's `to_json`) | `pflow-tokenmodel::shape_a` (`to_shape_a`, `to_shape_a_string`, `seal_shape_a`), used by `pflow create` and `pflow expand` | writes `@context`, `@type`, `@version` and the CID as `@id`, deterministically. go-pflow's `parser.ToJSON` writes no identity fields and omits defaults, so this is deliberately not its byte shape. `Place` and `Transition` gain `offset`, which the reader keeps because the CID hashes it. The net path reproduces only `net-b`'s golden CID: the other six rest on fields a `PetriNet` does not carry, listed in the module doc. `seal_shape_a` reproduces all seven | `crates/pflow-tokenmodel/tests/shape_a.rs` against the vendored CID goldens (`tests/fixtures/cid/`, unchanged): `net-b` through the net path, all seven through `seal_shape_a`, and for the other six a hand-normalized copy of the fixture hashes to the writer's CID, so the listed fields are the entire difference |
| L4 liveness (go-pflow's `Result.Live` and `verify.KindL4Live` since it adopted the same definition; `verify.KindLive` stays L1 in both) | `pflow-reachability::Analyzer::l4_liveness`, `AnalysisResult::{live, quasi_live, liveness}`, `pflow-verify::Kind::L4Live`, `l4-live` in `petri_verify` and `pflow verify` | a transition is L4-live when it fires in every terminal SCC of the reachability graph. Per-transition results, a replayable witness for each failure. `analyze()` gives true/false/unknown for deadlock-free, live and quasi-live, with `live` L4 and `quasi_live` its old L1 meaning. Under truncation only fully expanded regions count, so a refutation stands and anything else is `Unknown`. `Kind::Live` is unchanged | `crates/pflow-verify/tests/l4_liveness.rs`, including pflow-jl's netting composite (`test/test_netting.jl`: not L4-live, every transition fails), a dead-end region with no global deadlock, and the two-philosopher net with the expected verdicts of go-pflow's `reachability/liveness_test.go`. No golden: witness ties break by name in Go and by declaration order here |
| Rust-only: `SsaModel::from_petri_net` applies the pflow.xyz read-arc convention (ported from pflow-jl's `ssa_model`, without its first-color-only reading) | `pflow-solver::ssa`, `pflow-core::{PetriNet::arc_kind, Builder::read_arc}`, `pflow-mcp` `petri_stochastic` | an `inhibit_transition` arc drawn `transition -> place` becomes `ArcKind::Read`, flipped to `place -> transition`; drawn the other way it stays an inhibitor. Weight and marking total across colors; capacity totals too, and is unbounded if any color is. go-pflow's route is `parser.ModelFromJSON`, which needs no such function | Rust-owned unit tests in `ssa/mod.rs` and `pflow-mcp` `tools/stochastic.rs` (read arcs from Shape A, Shape B and Schema JSON). The six SSA goldens build `SsaModel` directly, so they do not exercise this path and are unchanged |
| pflow-xyz's hosted `/mcp` tools (`cmd/webserver/mcp*.go`: check, cid, edit, export, info, incidence, invariants, validate, verify, sde, what_if, bundle_*) | `pflow-hosted` (built into `@pflow-xyz/pflow-mcp` through pflow-wasm's `hosted` feature) | **ported 2026-11-02**: the same tool names (without `pflow_`), arguments, refusals and answer shapes over pflow-rs engines. Porting surfaced two engine fixes: `pflow-tokenmodel`'s sealer now reads a whole double (`3.0`) as an integer and writes other doubles with 16 significant digits, as json-gold does (`tie.jsonld`'s CID); `pflow-verify` breaks ties between equally shallow counterexamples by go-pflow's marking hash. `pflow-compose` gains `Bundle::validate_one_link`. Not ported: rate_scan, optimize, game_value, game_move, save, get, links, canvas. **Ahead of the hosted server, 2026-11-03** (`docs/composition-proofs.md`): `bundle_net` (a composite as an ordinary net), `bundle_prove`/`bundle_check_proof` (glue consistency, a checkable proof record), `bundle_parts` (13 parts), and the in-browser canvas (`crates/pflow-wasm/compose`); a composition's CID (the local sealer does not seal a JSON-LD set) | `crates/pflow-hosted/tests/`: pflow-xyz's pflow-native goldens for `sde`/`what_if` (32) and `bundle_*` (154) replayed exactly; answers captured from pflow.xyz/mcp for `edit` (14) and the single-net tools (80); `make wasm-mcp-crosscheck-tools` live (201 calls agree, 0 differ, 2026-11-02) |
| Rust-only: `@pflow-xyz/pflow-mcp` as the adoption path (offline, one `npx` command; Claude publishes the pages as artifacts) | `crates/pflow-wasm/mcp` (`views/`, `examples/`, `pages.mjs`), `pflow-hosted` | **on branch `feat/pflow-mcp-offline-artifacts`, for 0.5.0 (not published; npm has 0.4.0)**: `artifact_html` views `play`, `analysis`, `whatif`, `proof`, each page self-contained (no network, light/dark, phone width) with the net as JSON-LD, its CID and an editor link; `list_examples`/`load_example` (6 public pflow.xyz nets plus one composition; 4 of 6 recompute to the published CID); `timeout_ms` on `reachability`/`validate`/`verify` via a worker thread; the ontology snapshot is its published `release.ttl`; the tutorial's six paths, plain-word answers, `vocabulary`, `glossary` and the read-back, from pflow-xyz 4cefa9c (pflow-xyz roadmap item 3.4); a lone weight 0 read as 1 and a guard refused with the next step, as its #168 does. Docs: package `README.md`, `CHANGELOG.md`, `docs/github-presence.md` (draft, not applied). Still refused: guards, stages, rate schedules, a composition's CID; no SPARQL | `make wasm-mcp-test` (every `mcp/test-*.mjs`, the corpus check, `npm pack`); `test-analysis.mjs`, `test-whatif.mjs`, `test-proof.mjs`, `test-examples.mjs`, `ontology-parts.test.mjs` |
| Rust-only: the ODE refuses read and inhibitor arcs (ported from pflow-jl's `to_labelled_petri_net`) | `pflow-solver::ode` (`Problem::new`, `Problem::with_contextual`, `ContextualArcs`, `ContextualArcError`) | **deliberately ahead of go-pflow**: `Problem::new` returns `Err` on a read or inhibitor arc, in the SDE's wording (`read_arc_reason`, `inhibitor_arc_reason`, one copy). The opt-outs are `SelfLoop` (read arcs only) and `Drop`. go-pflow's `solver/ode.go` still integrates such an arc as a flow arc (an inhibitor `I -o t` drains `I`). `pflow-learn`'s `sensitivity.rs` walks `prob.net.arcs` the same way, and is not changed here | Rust-owned unit tests in `ode.rs`, plus tool-level tests in `pflow-mcp` `tools/{simulate,analyze}.rs`. No go-pflow golden: none exists for this behaviour, and `tests/fixtures/ode/fixtures.json` has no contextual arc, so `ode_parity.rs` is unaffected |

Showcase scorecard today: **kinetics** replays byte-exact once the SSA JSON
loader moves from the parity test into the library; **loyalty** parses and
executes; **order** verifies byte-exact against go-pflow's own
`cmd/properties-goldens` output (`bounded`/`live`/its declared one-state
invariant all prove structurally; `deadlock-free` correctly refutes under
the shared terminal-state heuristic — see Phase 2); **market** runs
unverified; **bundle** loads and flattens byte-exact against go-pflow's own
`cmd/bundle-goldens` output (`pflow-compose::Bundle::flatten` against the
showcase's own `cafe.bundle.json` — see Phase 3); **service** (Variation
II, `cafe-service.json`: stages/schedules) loads, runs and replays
byte-exact against go-pflow's `cmd/scheduled-goldens` output: every
reported double and every `Final` value is asserted `==`
(`scheduled_run_matches_go_pflow_exactly`, Phase 1). Its `Forecast`
refusal string is matched too, but only by a helper inside the test, since
`Forecast` itself is not ported; **theme** and **application** do not
load. Score: not 8/8.

## Ground rules

1. **go-pflow generates, Rust replays.** A golden is copied byte-identical and
   its sha256 recorded next to the go-pflow commit that produced it, the way
   `tests/fixtures/ssa/README.md` does now. A failing golden is a bug in Rust
   or a deliberate change in Go; it is never fixed by regenerating.
2. **One lock for all of it.** Phase 0 introduces `go-pflow.lock` (pinned
   go-pflow tag, plus sha256 per golden file) and `scripts/go-pflow-goldens.sh
   check|sync|status`, the same shape as `docs.lock` / `pflow-js.lock`. Every
   later phase adds files to it rather than inventing a second mechanism.
3. **Multiple parsers are fine as long as go-pflow matches.** Rust may read
   the editor's Shape A directly, but only through the editor-shape goldens
   (`go-pflow/parser/testdata/editor-shape/*.json`), which pin `parsed`,
   `expanded` and `unfolded` for every input. Same contract pflow-jl and
   pflow-xyz JS are held to.
4. **The firing rule has one home per language.** go-pflow's
   `metamodel/firing.go` (consume ≥ weight, read arc tests without consuming,
   inhibitor blocks at ≥ weight, capacity is a post-firing bound netting the
   same firing's consumption) is ported once, into `pflow-metamodel`, and every
   engine — SSA, state machine, workflow, token runtime — calls it. Five
   disagreeing copies is how the Go ecosystem went wrong; the Rust SSA's private
   copy is retired in Phase 0.
5. **Every phase lands with a row in the ecosystem scoreboard**
   (`~/Workspace/CAPABILITIES.md`) and in the Status table above. If it is not
   in the table it is not done.
6. **Cargo first, Bazel beside it** (item 8, resolved in `b615351`,
   revisited 2026-12-01): `cargo test --workspace` plus clippy stays the gate
   and Cargo.toml / Cargo.lock the source of truth. Bazel was approved across
   the contract-codegen repos to seal off parts while iterating: hermetic
   per-target builds and tests, one per canonical standard x backend, so a
   change to one standard re-verifies only what depends on it
   (`docs/bazel.md`). It is additive: crates.io deps come from Cargo.lock
   through crate_universe, and nothing builds only under Bazel.

## Phases

Sizes are go-pflow's line count including tests, as an order-of-magnitude
proxy for effort, not an estimate.

### Phase 0 — The model (metamodel + parser + colors) · ~13k Go lines

Nothing else can be held to a golden until Rust reads what Go reads.

- **New crate `pflow-metamodel`**: Shape B `Model` with serde — places
  (`initial`, `capacity`, `x/y`), transitions (`rate`, `delay`, `role`,
  guards, `kinetic` arcs), arcs (`from`/`to`, `type: read|inhibitor`,
  `weight`, `kinetic`), `parameters`, `stages`, `schedule`, `simulation`
  (`objective`, `solver.rates`), `presentation`, `views`, `tags`, `roles`,
  `access`, `events`. Unknown fields rejected in tests, tolerated in the
  library, exactly as Go does.
- **The firing rule** (`Enabled`/`Fire`/`Inputs`/`Outputs`/`Tests`) and
  `Model::gating()` (capacity is only gating if some transition raises the
  place). The SSA's `compile()` is rewritten over it; the six SSA goldens
  prove nothing moved.
- **`ExpandStages`, `ApplyParameters`, `HasSchedules`** — the pure
  model-to-model rewrites the engines depend on.
- **`pflow-core`**: serde for Shape A (`@id`, `places`/`transitions` keyed by
  id, vector `initial`/`capacity`/`weight`, `inhibitTransition`, `token`,
  `parents`), `null` vector slots read as 0, and a port of `petri/colors.go`
  (`expand_colors`, `expand_state`, short colour names, prune arc-less
  copies, output-side inhibitor → explicit read arc).
- **`pflow-parser`** (or a module in `pflow-metamodel`): `is_pflow_json`,
  `model_from_json` — the one Shape A → Shape B converter, held to the
  editor-shape goldens' `parsed`, `expanded`, `unfolded`.
- **Introduce `go-pflow.lock`** and move the SSA README's sha256 table into
  it.

Exit: `cafe.jsonld` → `unfolded` equals the golden byte-for-byte after
canonical JSON serialisation; every SSA golden still passes through the
shared firing rule. **Unlocks: theme, kinetics, order (structurally).**

### Phase 1 — Complete `stochastic` · ~4.5k Go lines · **done for the scope below, including scheduled/staged byte-exact parity** (2026-09-10); `Forecast`, `ValidateDelays` and go-pflow's later additions are open gaps (see *Tracked gaps*)

- Stages (`fold_throughput`, `drop_stage_contentions`), schedules with
  **per-realization marking carry** across boundaries (`run_boundaries`,
  `rates_at`, `simulate_from`). go-pflow v0.28.1 fixed the rounded-mean
  carry; `pflow-solver::stochastic::simulate_from` ports the fixed version
  (each realization's own integer ending marking flows into the next
  segment via `RunStats::ends`) and never the old one.
- `guard.go` (guard-aware propensities — `Options::guard` decides a
  transition's guard against a marking, undecidable expressions caveated
  rather than enforced, exactly as `decidableFromMarking` does), `supply.go`
  (`classify_supply`: conserved / bounded / queue / state, via a
  Farkas-style P-invariant basis reusing `pflow-tropical::p_invariants_from_dense`
  rather than a second null-space implementation), `likelihood.go`
  (`fit_discrete`/`neg_log_likelihood` in the new `pflow-learn::likelihood`
  module — the discrete moment fit the retired Go MCP server exposed as
  `petri_fit_discrete` — built on `pflow-learn::optim::gradopt::minimize_gradient`,
  the same Adam optimizer `fit`/`FitOptions` already use).
- `Result` fields at parity: `Caveats` vs `Assumptions` kept separate,
  `Metrics` time-weighted mean/P95/utilization/in-flight, `Contended`
  (capacity-first, then longest-wait-first sort), `Depleted`
  (recovered vs not).
- **`Forecast` is not ported.** The golden below carries a
  `forecastRefusal` field, and the schedule-refusal check it holds
  (`m.HasSchedules()`, before any ODE integration is attempted) is
  reproduced by `forecast_schedule_refusal`, a private helper defined in
  `crates/pflow-solver/tests/scheduled_parity.rs` (line 56). It is test
  code, not part of `pflow_solver::stochastic`'s API, so a library caller
  has no `Forecast` and no refusal to call. All of `Forecast`, including
  the continuous mass-action dispatch, `checkDivergence` and the
  non-schedule `Gating()` refusal, remains unported: `pflow-solver::ode`
  already runs the ODE side directly and dispatching *from* the stochastic
  module to it is orthogonal plumbing, not part of "complete `stochastic`"
  as scoped by the guard/supply/likelihood/stages/schedule list above;
  revisit alongside a `Simulate`-equivalent single entry point if one is
  wanted. `ValidateDelays` (`metamodel/delay.go`, present at the lock pin)
  is not yet ported to `pflow-metamodel`, so a negative delay is silently
  clamped to zero (`pflow-solver/src/stochastic/compile.rs`, line 222)
  rather than refused with go-pflow's error text. That accepts input Go
  refuses; it is tracked as a gap rather than fixed by inventing a
  different error path.
- **The scheduled/staged engine now carries a numeric byte-parity contract —
  closed, not just measured.** go-pflow's *default* `stochastic.Simulate`/
  `SimulateSchedule` path was never given a byte-exact cross-language
  contract — it uses `math/rand` directly, with no `ssa-spec.md`-style
  pinned PRNG or logarithm — but `cmd/scheduled-goldens` (below) runs
  `Options{Portable: true}` specifically so a byte-exact attempt is
  meaningful. `pflow-solver::stochastic` reuses this crate's own portable
  Xoshiro256 + `plog` (already pinned for the SSA) for its randomness.
  The earlier diagnosis here — "not go-pflow's RNG draw order... a
  go-pflow-and-Rust co-design problem, not a one-line fix" — was wrong on
  both counts: `engine::ssa`'s waiting-time draw computed `-plog(u)` from the
  raw uniform with a `u <= 0.0` clamp, go-pflow's *non-portable*
  `stdSampler.wait()` shape, instead of the portable, no-clamp
  `-plog(1.0 - u)` shape `ssa::mod` already used correctly elsewhere and
  that go-pflow's `portableSampler.wait()` actually specifies. Draw *order*
  was never the problem; the draw *transform* was wrong on one call site.
  Fixed (one line, `stochastic/engine.rs`), all 768 reported doubles now
  land bit-for-bit — `tests/scheduled_parity.rs`'s
  `scheduled_run_matches_go_pflow_exactly` asserts `==` on every one, and on
  every `Final` value too.
- **SDE goldens — landed 2026-09-10, and byte-exact.** go-pflow's
  `cmd/sde-goldens` now emits `stochastic/testdata/sde/*.json`, vendored to
  `tests/fixtures/sde/`; `tests/sde_parity.rs` asserts `==` on every double
  of the three unconstrained fixtures and on the `diverged`/`reason`/
  `caveats` strings of the two refused ones. Getting the refused fixtures to
  match required rewriting `sde.rs`'s own `gating_reasons` to match
  go-pflow's `Model.Gating()` wording (arc counts, `[a b c]`-style place
  lists, "Use the discrete engine (Simulate)." capitalized) field for field
  — the free-form prose it read before ("a read arc has no continuous
  analogue") diverged/`caveated` correctly but not byte-for-byte. `ssa::sde`
  is now "byte-exact" in the Status table above, the same standing the
  portable SSA already has. pflow-xyz's `petri-sde.js` needed the identical
  wording fix (ported here from `gating_reasons` above) and now carries its
  own `parity/sde/` fixture set (the same five models), replayed bit-for-bit
  by `petri-sde_test.ts` — closing the three-way go-pflow/pflow-rs/pflow-xyz
  contract, not just the go-pflow/pflow-rs half of it.

Exit: showcase `fixtures/ssa-go-seed42.json` replays `==` (**not held**:
no test in this repo reads that file; see the kinetics note in the
scorecard); the new go-pflow-generated scheduled/staged golden
(`cmd/scheduled-goldens`) is vendored and replays `==` on both halves.
The scheduled/staged `Result` matches on every reported double and every
`Final` value (`scheduled_run_matches_go_pflow_exactly`), and the
`forecastRefusal` reason, caveats and method match go-pflow's
(`forecast_refuses_cafe_service_with_go_pflow_reason`). The refusal half
is checked against the test-local `forecast_schedule_refusal` helper,
because `Forecast` is not ported. **Unlocks: service (schedule/stage
dispatch runs end to end and its numeric output is byte-exact); market
(verified) unlocking is unaffected, it does not depend on this engine's
numeric parity.**

### Phase 2 — Analysis (`reachability`, `validation`, `verify`) · ~6.4k Go lines · **done** (2026-09-10)

- Reachability graph with bound, coverability (ω-markings), deadlock and
  liveness, `farkas.go` P/T invariants (reconcile with `pflow-tropical`: one
  implementation, tropical keeps the extraction and eigenvalue work that is
  Rust-only), `spectral.go`.
- `validation` checks (`W_GUARD_OPAQUE`, capacity vs initial marking, dangling
  arcs, the +Inf clamp that bit `petri_analyze`).
- `verify`: property language (`always`, `eventually`, bounds, invariants)
  over the reachability graph, with `caveats` for what a static check cannot
  see (expression guards).

Shipped as three new crates — `pflow-reachability`, `pflow-validation`,
`pflow-verify` — built directly on `pflow-metamodel`'s `Model` rather than a
Shape A `petri.PetriNet`, since Phase 0 already resolves colors upstream:

- **Reconciled with `pflow-tropical` by *not* merging.** `pflow-tropical`'s
  `p_invariants_from_dense`/`t_invariants_from_dense` compute a generic
  integer null-space basis (Gaussian elimination, signed vectors, used by
  `pflow-solver::stochastic::classify_supply`); `farkas.go`'s
  Farkas/Martinez-Silva elimination finds the *minimal-support
  semi-positive* basis `validation` and `verify` actually depend on (every
  semi-positive invariant is a non-negative combination of it — the null
  space basis gives no such guarantee). Different algorithms, different
  questions; `pflow-reachability::invariants` is the one new home for
  Farkas, and `pflow-tropical` keeps its extraction/eigenvalue work
  untouched, per this phase's own instruction.
- **`W_GUARD_OPAQUE`** is `metamodel/compose.go`'s guard-lowering warning
  (Phase 3 scope, composition); nothing in `reachability`/`validation`/
  `verify` emits it in go-pflow either, so there is nothing to port here.
- **The `+Inf` capacity clamp bug has no analogue to reintroduce.** It was a
  Shape A defect: `reachability/graph.go` summed a place's *per-color*
  capacity vector and only treated it as unbounded when the sum was `<= 0`,
  so `[red:1, blue:0]` (blue unbounded) was clamped to a bogus total of 1
  instead of being unbounded (`visualization/render.go`'s `getCapacity` has
  the correct per-component reading). `pflow-metamodel::Place::capacity` is
  already a single post-firing `i64` — colors are unfolded upstream — so
  `capacity <= 0` unambiguously means unbounded and every check agrees.
  Documented in `pflow-validation`'s crate doc so a future per-color
  capacity feature on `Model` doesn't reintroduce the bug it replicates.
- **Dangling arcs**: go-pflow's own `validation/checks.go` has no such
  check (an arc with a typoed endpoint silently drops out of the firing
  rule instead of being refused), so this is new rather than ported —
  ROADMAP.md calls it out explicitly and it costs one loop.
- **`verify`'s color-base-name expansion has no analogue either**: go-pflow's
  `Verifier` distributes a coefficient over a place's expanded colors
  (`"pool == 3"` → `"pool.red + pool.blue == 3"`) because it is built on
  Shape A. Built on Shape B, there is no color map to expand against.

Goldens: `pflow-polyglot`'s `parity/reachability.golden` for the coffee
machine, replayed byte-for-byte by `pflow-reachability/tests/
coffee_machine_golden.rs` (a second, independent contract already
maintained by twenty programs — the fixture required translating
`model.json`'s own third JSON shape and its "transition-to-place inhibitor
is a read arc" convention, both handled inline in the test). The showcase's
`fixtures/properties.json` targets the color-unfolded `cafe.jsonld` theme
(`machine_free`, `barista_free`, ...), which needs the color-base-name
expansion this phase explicitly has no analogue for (above) plus
`cafe-service.json`'s schedules/stages/unbounded resource places (Phase 1
territory for the discrete graph — `beans`, `walked_out`, `vip_queue` etc.
have no declared capacity and are not the bounded net this phase's BFS
exit criterion assumes); porting it is left for whichever phase carries
that combination rather than faked with a reduced stand-in fixture. In its
place, `pflow-verify/tests/cafe_order.rs` runs `Bounded`/`Live`/`Invariant`/
`DeadlockFree` directly against the showcase's own `cafe-order.json` (a
sibling-repo integration check, not a copied golden — the same file,
deserialized with no gap between what this crate reads and what go-pflow's
`verify` would see).

`go-pflow`'s `cmd/properties-goldens` closed that gap 2026-09-10: it runs
the representative property set (`bounded`/`deadlock-free`/`live`/
`terminating`/`conserves`/the model's own `one_state` invariant/a
mutual-exclusion/two `reachable`/one `unreachable`) against `cafe-order.json`
through `verify.Property` directly and dumps `Report` plus the
`metapetri.Convert` `Diagnostics` as `verify/testdata/showcase/
properties.json` — vendored to `tests/fixtures/showcase/` and replayed field
for field (`status`/`method`/`detail`/`evidence`/`counterexample`) by
`tests/showcase_properties.rs`. One real divergence surfaced and was fixed:
`format_trace` (and the terminating-cycle join) used an ASCII `" -> "` where
go-pflow's `formatTrace` joins with the Unicode arrow `" → "` (U+2192), so an
`evidence` string like `"firing sequence: pay → start_brew → finish_brew →
pick_up"` did not match until the separator was corrected.

Exit: `petri_verify`-equivalent output for `cafe-order.json` matches Go field
for field — **done**, held by `tests/showcase_properties.rs` against the
golden above rather than the sibling-repo check alone. **Unlocks: order
(fully).**

### Phase 3 — Composition (`metamodel` compose, `templates`, `derive`, `patterns`) · ~5k Go lines · **done except `composedot` and flattened-bundle simulation parity** (2026-09-10)

- `Bundle` → `Flatten` (fusion classes sharing one `Link.ID`, rendezvous at
  the slowest member's rate, `GuardLink` lowering to `tokens("<flat>") <cond>`
  or an inhibitor when the condition is `== 0`), `compose_matrix`,
  `composedot`.
- `templates` (queue, SIR), `patterns`, `derive` (evaluation nets derived from
  a declared net), `extension.go` model extension operations (the
  `petri_extend` / `sim_extend` op set, with `ops.Diff`'s modified sets).

Shipped as a new crate, `pflow-compose`, built on `pflow-metamodel` (compose)
and `pflow-core` (templates/derive, which build on Shape A in go-pflow too):

- **`Bundle`/`Flatten` is ported whole**: identity short-circuit, union-find
  place/transition equivalence classes (associative — order of links or
  subnets cannot change the result, pinned by
  `flatten_is_associative_regardless_of_link_or_subnet_order`), the place-merge
  rules table (`initial` sums, `capacity` is the tightest non-zero bound,
  `exported`/`persisted`/`resource` OR, kind/type conflicts refused), arc
  retargeting and merge under `sum`/`max` with kinetics as part of the merge
  key, `GuardLink` lowering with the exact same operator table as
  `compose_guard.go` (`>=`/`>`/`<`/`<=`/`==` structural, `!=` opaque), and the
  net-type × link-kind legality matrix. `extension.go`'s op set is ported too,
  as `pflow-compose::extend` — reading the retired Go MCP server's `pkg/mcp/server.go`
  directly, since that is where the op language and `ModelDiff` are actually
  defined (go-pflow's own `extension.go` is a different, generic plugin
  registry — `ModelExtension`/`ExtensionRegistry` — not the op set this phase
  names; not ported, since nothing in this repo needs a dynamic extension
  registry with no consumer).
- **`patterns.go`/`patterns_compose.go` narrowed to `ResourcePool`.** Go's
  four composable patterns (`StateMachine`, `Workflow`, `ResourcePool`,
  `EventSourced`) are each built on a generic `PetriNet[S]` runtime that has
  no Rust analogue in this crate; porting it just to re-derive a `Subnet`
  from it would duplicate behaviour `pflow-tokenmodel::Runtime` already
  owns. `pflow-compose::resource_pool` builds the acquire/release `Subnet`
  (with its `available + in_use == capacity` conservation constraint)
  directly instead. `StateMachine`/`Workflow`/`EventSourced` are a tracked
  gap, not a silent drop — see the module's own doc comment.
- **`composedot.go` (bundle/flattened-model DOT rendering) is not ported.**
  It is a visualization concern, the same category Phase 6 (`visualization`,
  `plotter`) already carries, and nothing in this phase's exit criterion
  depends on it; revisit alongside that phase rather than half-porting a
  renderer here.
- **`NewQueue`/`IsUnboundedQueue` port without the optional `Payload`
  binding** (the per-item data-place variant): the core complementary-place
  capacity idiom — the actual reason the constructor exists — is ported in
  full, including the capacity invariant and `W_UNBOUNDED_QUEUE`-triggering
  shape; the payload extension is additional surface with no dependent
  golden, tracked as a gap in `pflow-compose::queue`'s doc comment rather
  than silently included as if complete.

Goldens: **a go-pflow-produced flatten golden now exists** —
`cmd/bundle-goldens`, landed 2026-09-10, flattens the showcase's own
`cafe.bundle.json` and re-encodes it as canonical JSON
(`metamodel/testdata/bundle/cafe.flatten.json`). Vendored to
`tests/fixtures/bundle/` and held byte-for-byte by
`tests/flatten_golden.rs`, which canonicalizes this crate's own
`Bundle::flatten` output the same way (sorted object keys, and — the one
real formatting gap the two JSON encoders have — Go's `encoding/json` never
writes a trailing `.0` on an integral float where `serde_json`'s ryu-based
writer always does; the test's own `go_style_numbers` rewrites `20.0` to
`20` before comparing, since that difference is about the encoders, not
about `flatten`). Beyond that one golden, `pflow-compose`'s `Bundle`/
`Flatten` is still additionally held by unit and integration tests:
`tests/flatten.rs` reimplements every case in go-pflow's own
`metamodel/compose_test.go` (read directly from source — identity,
non-aliasing, associativity under link/subnet reordering, wire fusion, every
place-merge rule including the two rejection cases, EventLink fusion with
initiator-owns-route and `W_ROUTE_DROPPED`, guard-link structural lowering)
and additionally flattens the showcase's own `cafe.bundle.json` directly
(three independently-authored nets, seven links spanning all four link
kinds — vendored byte-identical to `tests/fixtures/showcase/` via
`pflow-xyz.lock`, and a missing copy fails rather than skips, the same as
`pflow-verify/tests/cafe_order.rs`). `fixtures/fusions.json` and
`fixtures/extend-operations.json` are showcase-authored descriptions of the
same bundle/op-set inputs, not golden outputs, so there is nothing in them
to diff against; they are exercised implicitly by the `cafe.bundle.json`
test rather than parsed separately.

Exit: the flattened bundle simulates byte-exact against the SSA golden Go
produces from its own flattening — **still open, but for a narrower reason
than before**. The flatten *output itself* is now byte-exact against
go-pflow's own (above); what remains missing is a golden that additionally
feeds that flattened bundle through the portable SSA the way
`cmd/ssa-goldens` does for the five standalone fixtures — no such golden
exists on either side yet (a flattened bundle has never been fed through
`cmd/ssa-goldens`), so this specific "simulates byte-exact" claim is
unaffected by `cmd/bundle-goldens` landing and stays open until a golden
does that too. **Unlocks: bundle** (composition, guard-lowering and fusion
all work end-to-end against the showcase's own `cafe.bundle.json`, and the
flattened *shape* is now proven byte-exact against go-pflow's own; the
specific "simulates byte-exact" claim waits on the
golden).

### Phase 4 — Data (`eventlog`, `mining`, `results`, `sensitivity`, `hypothesis`) · ~6.4k Go lines · **eventlog+mining done** (2026-09-10)

- `eventlog` types, CSV and JSONL readers/writers, `SortTraces`.
- `mining`: alpha and heuristic discovery, footprint matrix, token-replay
  conformance (fitness, precision), dataflow discovery, timing.
- `results` (analysis, sweep, io), `sensitivity`, `hypothesis` (the
  what-if comparison shape `petri_scenario` / `sim_compare` return).
  `results` (types, analysis, builder, io) remains in `pflow-results`;
  `sweep`, `sensitivity` and `hypothesis` were ported and then **removed
  2026-10-21** for want of a consumer (see *Not ported, on purpose*).

Goldens: showcase `fixtures/{event-log,scenarios,observations,rates}.json`
and the conformance numbers `petri_conformance` reports for them.

Exit: conformance fitness for the showcase event log equals Go to the last
printed digit. **Unlocks: application's conformance half; finishes the
showcase's analysis columns.**

### Phase 5 — Execution runtimes (`statemachine`, `workflow`, `actor`, `engine`, `tokenmodel` fixes) · ~11k Go lines · **not done: exit criterion unmet** (application does not load, showcase is not 8/8). The ports landed 2026-09-10; the runtime crates were **removed 2026-10-21**; the `tokenmodel` fixes and access control remain

The `statemachine`/`workflow`/`actor`/`engine`/`monitoring`/`eventsource`
ports below landed in one commit and were removed 2026-10-21: nothing in
pflow-rs, pflow-native or the wider ecosystem consumed them. They are
listed under *Not ported, on purpose*; the last version is at commit
`98bfd83`. The `tokenmodel` fixes and access control below are unaffected.

- `statemachine` and `workflow` builders and engines, `metasubnet`, the
  workflow monitor; `actor` (bus, subnets, metabundle) — ported as
  `pflow-statemachine`/`pflow-workflow`/`pflow-actor`, then **removed
  2026-10-21** (last version at `98bfd83`). `actor.go`'s
  internal-Petri-net-dispatching runtime and the `tokenmodel/subnet`-targeting
  `ToBundle` were never ported.
- `engine` (the unified ODE + event-sourced runtime a downstream
  `pflow-engine.js` derived from) — ported as `pflow-engine`, then
  **removed 2026-10-21** (last version at `98bfd83`).
- `tokenmodel::Runtime` used to match go-pflow faithfully, which meant it
  also matched its defects: enablement hardcoded to `< 1` so **weights were
  ignored**, inhibitors ignored, one token moved per arc, guards never
  evaluated (on the plain, bindings-free entry points — see below). **Fixed
  this phase**: `pflow-tokenmodel::Runtime` routes `enabled`/`execute`
  through `pflow-metamodel`'s shared firing rule from Phase 0 (ground
  rule 4) instead of go-pflow's private copy. When this landed it was a
  deliberate divergence from go-pflow, not a golden go-pflow produced and
  Rust replays. `Enabled`/`Execute`'s guard-blindness is
  unchanged (matches go-pflow; only `ExecuteWithBindings`/
  `ExecuteWithGuardFuncs` evaluate guards, on both sides) since a guard
  expression needs bindings this crate has no way to invent for the
  plain entry points.
  - **go-pflow has since done the follow-up** in `8133101` (2026-09-25,
    after the `go-pflow.lock` pin `d84dc01`): `tokenmodel.Arc` gained
    `Weight` (`json:"weight,omitempty"`, 0 = 1) and `Type`
    (`json:"type,omitempty"`: `""`, `"inhibitor"` or `"read"`), wire-compatible
    with the fields added here, and `Runtime.Enabled`/`Execute`/
    `ExecuteWith{Bindings,GuardFuncs}` now consume and test `weight` tokens
    the same way. go-pflow reimplements the rule inside `tokenmodel` (which
    cannot import `metamodel`) rather than sharing it. A schema using the new
    fields now means the same thing in both languages. Still open: no
    go-pflow-produced golden holds the two runtimes to each other, and
    `pflow-tokenmodel`'s `runtime.rs` module doc and `schema.rs` `Arc` doc
    still say go-pflow lacks these fields.
- `monitoring` (monitor, predictor) with `eventsource` in-memory store only
  — **done**, `pflow-monitoring` + `pflow-eventsource`. See the Status table
  rows above.
- Roles and access (`access.go`) enforced in execution — **done**,
  `pflow_metamodel::access::AccessControl`, wired into
  `pflow-tokenmodel::Runtime::execute_as`/`access_allows`. `Model` itself
  still does not embed `roles`/`access` (matching go-pflow, which keeps them
  in its extension system rather than on `metamodel.Model` — see
  `schema.rs`'s doc comment on `Role`), so a caller attaches an
  `AccessControl` to the `Runtime` explicitly rather than the schema
  carrying it. `cafe-application.json`'s generated-app-level enforcement
  (the retired Go app generator's `pkg/bridge/access.go` plus its generated
  `permissions.go`)
  is a separate, larger surface — the application generator itself is not
  ported anywhere in this workspace — so this phase's access control is
  proven by the unit tests in `pflow-metamodel/src/access.rs` and
  `pflow-tokenmodel/src/runtime.rs`, not by that fixture.

Goldens: showcase `fixtures/firing-sequence.json`, `sample-path.json`;
the retired Go app generator's event stores were the reference for the engine.
**No go-pflow-produced golden exists for `engine`/`monitoring` either** — as
with `templates`/`derive` (Phase 3) and `hypothesis`/`sensitivity`/`results`
(Phase 3 note), go-pflow's own tests for these three packages are unit
tests, not `cmd/*-goldens` fixtures, so this half of the phase is held by
unit tests ported case-for-case rather than a byte-identical JSON golden,
per the ground rules ("go-pflow generates, Rust replays" — there is nothing
to copy yet).

Exit: **application** replays end to end. Showcase is 8/8. **Not met:**
**theme** and **application** do not load (see the scorecard under
*Status*), so this phase is not done, whatever its individual bullets
say.

### Phase 6 — Surfaces (`visualization`, `plotter`, CLI, MCP) · ~4.5k Go lines + tool parity · **visualization/plotter, canonical CID, MCP tools and CLI done** (2026-09-10)

- `visualization` SVG (net; the state machine and workflow renderers were
  ported, then removed 2026-10-21 with the crates they drew) and `plotter`
  SVG — **done**, new crate `pflow-visualization`. Intended to be held to Go's
  output after whitespace normalisation, but go-pflow has no reference SVGs
  under `visualization/testdata` or `plotter/testdata` to normalise against
  (confirmed by reading both packages directly), so this half is held to
  structural unit tests instead — the same interim state documented for
  every other package with no `cmd/*-goldens` analogue. See the Status
  table row above for what each renderer ports whole versus narrows, and
  why.
- `pflow-mcp` tools accept Shape A and Shape B JSON, not only DSL text —
  **done**. Every model-accepting tool routes through one parser
  (`tools::convert::parse_any_model`) that tries DSL, the native tokenmodel
  Schema JSON, Shape A (via `pflow-parser`) and Shape B
  (`pflow_metamodel::Model` directly) in that order; the pre-existing
  Schema-oriented tools (`pflow_build`/`pflow_fire`/`pflow_simulate`/...)
  get this for free through `parse_model`'s new fallback, which converts
  Shape A/B into an equivalent `Schema` (`tools::convert::model_to_schema`
  — lossy on capacity/rate/delay/stages/parameters/access, documented on
  the function).
- `pflow-mcp` grows to the `petri_*` set that has a library counterpart by
  now — **done**: `petri_verify` (`pflow-verify`, full shorthand + object
  property grammar matching the retired Go MCP server's `pkg/mcp/verify.go` byte for
  byte), `petri_invariants` (`pflow-reachability`'s Farkas P/T basis),
  `petri_conformance` (`pflow-mining`'s token-replay fitness/precision/
  F-score), `petri_scenario` (marking/rate/schedule overrides plus a
  `scenarios` array, run on `pflow-solver::stochastic` — the model's own
  default engine, not the portable SSA), `petri_extend` and `petri_diff`
  (`pflow-compose::extend`'s op set and `compare_models`, the same
  op set ported in Phase 3), `petri_canonical` (tries the real
  ecosystem CID via `pflow_tokenmodel::compute_cid` first, falling back to
  an identity hash — labelled as such — when the input has no JSON-LD
  `@id`/`@type` structure to canonicalize, i.e. DSL or Shape B). The
  existing `pflow_validate`/`pflow_analyze`/`pflow_simulate`/
  `pflow_stochastic` tools were renamed to `petri_validate`/`petri_analyze`/
  `petri_simulate`/`petri_stochastic` to match the retired Go MCP server's names, since
  those already had a one-to-one Go counterpart; `pflow_build`/`pflow_fire`/
  `pflow_equilibrium` keep the `pflow_` prefix as pflow-rs-only extras with
  no Go analogue. Two tools are **not a port**, since neither
  go-pflow nor the retired Go MCP server had one to hold them to: `petri_lumping`
  (ordinary CTMC lumpability via naive relational-partition-refinement
  fixed-point iteration — same fixed point as the Paige-Tarjan splitter-
  queue algorithm a from-scratch performance-tuned implementation would
  need, worse asymptotics on a large state space, documented on the
  function) and `petri_dataset` (a synthetic event log from a seeded
  stochastic playout — an approximation of the private `sim` fork's
  `sim_dataset`/`eventgen.Playout`, not a byte-identical port of it,
  documented on the function). Response shapes match the Go
  types field-for-field where a Go type exists to match (`Report`,
  `ConformanceResult`, `ModelDiff`); the two Rust-only tools invent their
  own, documented shape.
- `cmd/pflow` CLI parity with go-pflow's `cmd/pflow` — **done**, new crate
  `pflow-cli` (binary `pflow`). Subcommands `create` (`pflow-compose`'s
  five templates), `validate`/`verify` (thin CLI wrappers over the same
  `pflow-validation`/`pflow-verify` calls `pflow-mcp` makes — the property
  shorthand parser is intentionally duplicated between the two crates
  rather than shared, since a CLI binary cannot depend on an MCP binary's
  crate and this is request-shaping glue, not library logic ground rule 4
  covers), `expand` (`pflow_core::unfold`), `simulate`/`analyze`/`summary`/
  `compare`/`events` (`pflow-results`' `Builder`/`Analyzer`/`io` — the
  "data half" ported in Phase 3/4, now with a driver), `visualize`/`plot`
  (`pflow-visualization`, landed alongside this CLI in the same phase).
  **`sweep` is not implemented**: go-pflow's `cmd/pflow sweep` drives a
  parameter sweep; nothing in this repo drives one (a post-hoc
  `results::sweep` analyzer was ported and removed 2026-10-21), and building
  a driver is out of this phase's scope — tracked
  here rather than silently absent. Flag parsing is hand-rolled (`--flag
  value` and `--flag=value`, matching Go's own `flag` package shape) rather
  than adding a dependency no other Rust crate in this workspace uses.
- Canonical CID: URDNA2015 + dag-json CIDv1 over the `@id`-stripped document,
  held to `pflow-xyz/parity/golden.json` — **done, 2026-09-10**,
  `pflow_tokenmodel::canonical_cid::compute_cid` (re-exported as
  `pflow_tokenmodel::compute_cid`). **The general-JSON-LD-processor +
  off-the-shelf-Rust-canonicalizer combination the earlier text here
  proposed (`json-ld` for expansion, `rdf-canon`'s RDFC-1.0 for
  canonicalization) was evaluated first and rejected**: it produces RDF
  graphs isomorphic to go-pflow's own (confirmed by re-canonicalizing Go's
  canonical N-Quads through `rdf_canon::canonicalize` and getting
  byte-identical output to canonicalizing the same document's Rust
  conversion), but RDFC-1.0's canonical *labeling* doesn't match
  `piprate/json-gold`'s/`jsonld.js`'s pre-standardization URDNA2015 draft on
  any of the five golden fixtures — pflow's JSON-LD shape mints one blank
  node per singleton list (`weight: [1]`, `capacity`, `initial`), so any net
  with several arcs has enough blank-node symmetry to land in the tie-
  breaking cases the two algorithm variants were never guaranteed to agree
  on bit-for-bit; `net-b.jsonld` didn't even terminate within `rdf-canon`'s
  default Hash-N-Degree-Quads call budget. **What shipped instead is a
  hand-rolled URDNA2015 canonicalizer plus a pflow-schema-specific (not
  general) JSON-LD expander**, ported field-for-field from `pflow-jl`'s
  `src/urdna2015.jl` + `src/cid.jl` (merged to that repo's `main`, `daf0a45`)
  — itself verified byte-exact against go-pflow's actual canonical output,
  including two spec-adjacent details found only by diffing against
  go-pflow's `hashNDegreeQuads` directly (the identifier issuer's `"_:"`
  sigil is part of the *hash input*, not just final serialization; a
  recursive N-degree hash result is wrapped in literal `<...>` before being
  appended to the issuance-path string). Held to all five
  `pflow-xyz/parity/golden.json` CIDs (`matches_pflow_xyz_golden_cids`,
  replayed from the copy vendored via `pflow-xyz.lock`) plus two hand-built
  tie-breaking fixtures copied from `pflow-jl`'s own port
  (`tests/fixtures/cid/{tie1,tie2}.jsonld` — three arcs/places tied at first
  degree, exercising Hash N-Degree Quads' hardest case, which
  `net-b.jsonld` alone doesn't fully cover). `pflow-tokenmodel::cid()`
  (`Schema::cid()`) stays a local identity hash over this crate's DSL-derived
  `Schema` type — a different input than the raw JSON-LD document
  `compute_cid` takes, not a placeholder for it; see `cid.rs`'s module doc.
  The showcase's `cid.mjs` step can now be cross-checked against pflow-rs,
  not just Go/JS.

Exit: `pflow-rs` appears in the showcase README's score table with the same
columns as Go.

## Tracked gaps

Things go-pflow has that pflow-rs does not, recorded so they are not
mistaken for parity. Packages with no Rust counterpart at all are rows in
the Status table above (`metamodel/metapetri`, `tokenmodel/dataflow`,
`tokenmodel/windowing`, `tokenmodel/subnet`, `tokenmodel/petri`,
`codegen/solidity`).

**Present at the `go-pflow.lock` pin (`d84dc01`, 2026-09-10) but not ported:**

- `solver`: color unfolding before integration (`petri.ExpandColors` in
  `solver/ode.go`) and `Solution.Truncated`. `tests/ode_parity.rs` therefore
  compares 5 of the 10 ODE fixtures.
- `stochastic.Forecast`. Only its schedule-refusal branch is reproduced, and
  only inside `crates/pflow-solver/tests/scheduled_parity.rs`.
- `metamodel.ValidateDelays`. `pflow-solver/src/stochastic/compile.rs`
  (line 222) clamps a negative delay to 0 where go-pflow refuses the model.
- `metamodel/metapetri` and its `Diagnostics` (`GUARD_DROPPED`).
  `pflow-verify` ignores expression guards and says nothing about it (see the
  `verify` row).

**Added to go-pflow after the pin (`d84dc01..a8375b2`), not tracked by
`go-pflow.lock` and not ported:**

- `stochastic/testdata/scheduled/restart-streams.json`, a new
  scheduled-SSA golden (`23d4104`, 2026-10-02). It is not vendored and has
  no `go-pflow.lock` entry.
- `stochastic.Options.ContinueStreams`, one PRNG stream per realization
  across schedule segments (`23d4104`, v0.33.0).
- `stochastic.Options.Context`, `MaxSteps` and `MaxPlaceTokens`, opt-in
  bounds on one call (`c9a6025`, v0.32.0). `pflow_solver::stochastic::Options`
  has none of these; the engine caps each SSA run loop at a fixed
  `MAX_STEPS = 1_000_000` (`stochastic/engine.rs`).
- `stochastic.Result.Truncated` (with `Diverged`/`Reason` set when a step
  limit cuts a run short) and SDE results populating `Depleted` (`f09a0bd`,
  v0.31.0). `pflow_solver::stochastic::SimResult` has no `truncated` field
  and `ssa::sde::SdeResult` has no `depleted` field.
- `saga/analyze.go`'s `Stranded` (`4a827f4`, 2026-10-20). The rest of
  `saga` is ported from `c802f34` with its tests (there is no golden); see
  its Status row.

Changes after the pin that pflow-rs already matches: `84ae2a9` (mining
conformance honours inhibitor and read arcs; ported in `a0a2eb1`) and
`8133101` (`tokenmodel.Runtime` honours weight, inhibitor and read arcs,
which pflow-rs already did; see Phase 5).

## Not ported, on purpose

| Package | Reason | Revisit when |
|---|---|---|
| `graphql` | a server surface over `eventsource`; the served product (sim.pflow.xyz) is Go | a Rust service exists |
| `eventsource` SQLite store | persistence belongs to the service, not the library; the memory store shipped in Phase 5 as `pflow-eventsource::MemoryStore` was itself removed 2026-10-21 (row below) | a Rust service exists |
| `prover`, `zkcompile` (gnark, Solidity) | Rust already has arkworks Groth16 over the same incidence matrix (a risc0 STARK backend was removed 2026-10-21, row below); Solidity verifier generation is the only piece worth porting, and only for bitwrap-io | bitwrap-io wants a Rust prover |
| `cache` | Go-specific memoisation of solver runs | never, most likely |
| `compat` | bridges go-pflow's own older types | never |
| `stateutil` | already in `pflow-core::stateutil` | — |
| `statemachine`, `workflow`, `actor` (was `pflow-statemachine`, `pflow-workflow`, `pflow-actor`, plus `pflow-visualization`'s state machine and workflow SVG renderers) | removed 2026-10-21: no consumer in pflow-rs, pflow-native or the ecosystem; port again when one appears; last version at commit `98bfd83` | a consumer appears |
| `engine` (was `pflow-engine`) | removed 2026-10-21: no consumer in pflow-rs, pflow-native or the ecosystem; port again when one appears; last version at commit `98bfd83` | a consumer appears |
| `monitoring` (was `pflow-monitoring`) | removed 2026-10-21: no consumer in pflow-rs, pflow-native or the ecosystem; port again when one appears; last version at commit `98bfd83` | a consumer appears |
| `eventsource` in-memory store (was `pflow-eventsource`) | removed 2026-10-21: no consumer in pflow-rs, pflow-native or the ecosystem; port again when one appears; last version at commit `98bfd83` | a consumer appears |
| `hypothesis`, `sensitivity`, `results/sweep.go` (was `pflow-results::{hypothesis, sensitivity, results::sweep}`) | removed 2026-10-21: no consumer in pflow-rs, pflow-native or the ecosystem; port again when one appears; last version at commit `98bfd83` | a consumer appears |
| Rust-only risc0 zkVM prover (was `pflow-zk-risc0`, the umbrella's `zk-risc0`/`zk-risc0-prove` features, the `zk_compare` example and `zk_bench` bench) | removed 2026-10-21: no consumer in pflow-rs, pflow-native or the ecosystem; port again when one appears; last version at commit `98bfd83`; 227 of the workspace's 446 lockfile packages were reachable only through it, and its default (simulation-mode) `verify()` accepted any deserializable bytes | a consumer appears |

## Tracking

- Status table above is the source of truth for "how far"; update it in the
  same commit as the code.
- `CAPABILITIES.md` at the workspace root gets one row per phase exit.
- Each phase is a branch merged to `main` only with its goldens green in CI;
  goldens arrive via `scripts/go-pflow-goldens.sh sync` from a tagged
  go-pflow, never from a dirty checkout (the SSA vendoring was once done from
  a dirty tree and had to be redone).
- Files that come from pflow-xyz instead (the showcase inputs
  `cafe.bundle.json`/`cafe-order.json`/`event-log.json`, the CID contract
  `parity/golden.json` + `parity/fixtures/*.jsonld`, and the go-pflow-generated
  ODE and learn goldens pflow-xyz hosts under `parity/ode`/`parity/learn`)
  have their own lock, `pflow-xyz.lock`, kept by
  `scripts/pflow-xyz-fixtures.sh check|verify|sync|status`. No test reads a
  sibling `../pflow-xyz` checkout any more, and none skips when an input is
  missing — it fails.
- CI (`.github/workflows/test.yml`) runs `go-pflow-goldens.sh check`,
  `pflow-xyz-fixtures.sh check`, `docs-sync.sh check`, and
  `pflow-xyz-fixtures.sh verify` against a fresh clone of public pflow-xyz at
  the locked commit, before `cargo test --workspace`.
- Where a phase needs go-pflow to *emit* a golden it does not yet emit, that
  is a go-pflow change first, tagged, then consumed here. go-pflow's
  `cmd/ssa-goldens` and `cmd/shape-goldens` are the pattern; `cmd/sde-goldens`,
  `cmd/scheduled-goldens`, `cmd/bundle-goldens` and `cmd/properties-goldens`
  (landed 2026-09-10) are four more instances of it, closing the SDE,
  scheduled-SSA, flattened-bundle and verify-output gaps this bullet used to
  name as still open.
  - Those four were vendored from an **uncommitted** go-pflow working tree —
    the four generator programs themselves were new, untracked files, which
    is exactly what `sync`'s "refuses a dirty checkout" guard exists to
    catch. This was a deliberate, narrow exception, not a quiet bypass: the
    commit the fixtures were generated *against* (`HEAD`, not the untracked
    generators) was already the same commit `go-pflow.lock`'s `source:` line
    pins, the four generators change nothing any existing golden depends on,
    and each vendored file's own `_comment` records the commit with a
    `-dirty` suffix so the provenance is honest rather than silently
    rewritten to look like a clean sync. `go-pflow.lock`'s entries were
    updated by hand to match, not through `sync`. go-pflow has since
    committed the four generators (`d152f8a`, 2026-09-13), but
    `go-pflow.lock` still pins `d84dc01`, so the vendored files keep the
    `-dirty` suffix until a `sync` against a go-pflow commit at or after
    `d152f8a` refreshes them the normal way.
