# Changelog

## 0.5.1 (unreleased)

- `tour`: five lessons name what they show, as on pflow.xyz: a payment that waits teaches arc weight (it said guard, and its net has none), and the lessons on verdicts, counterexamples, repeatable runs and an unheard part teach verification verdict, counterexample, seeded run and dead transition. Lesson `yours` and level L1 no longer promise a verdict the tutorial does not give. The bundled ontology snapshot has to be 0.11.0 or newer, which has those terms.
- `cid` also gives a net's `design_cid`, as pflow.xyz/mcp's does: it stays the same when nodes are moved or arcs are listed in another order, and changes when a name, count, rate or guard does. Compare a rebuilt net by that one. No `cid` changes.

## 0.5.0 (2026-12-31)

The offline MCP as the adoption path: one command, and Claude publishes the pages as artifacts.

- `artifact_html` takes `views`: `play` (default), `analysis` (invariants, conservation, incidence, reachability verdicts with a replayable witness), `whatif` (two scenarios on one seed, per-place differences) and `proof` (standard properties as proved, refuted or unknown with evidence, Copy proof as text). Every page is self-contained (no network, no external scripts), has light and dark themes, works at phone width, and carries a footer with the CID and versions, the net as JSON-LD (`#pflow-net`) and an editor link.
- `list_examples` and `load_example`: the six public pflow.xyz nets plus the `bundle_example` composition as one net, offline. Four of the six recompute to their published CID; coffee-shop and usdc-bridge do not (the local CID is reported, the published one is kept in `pflow_xyz_cid`).
- `timeout_ms` (default 10000, max 120000) on `reachability`, `validate` and `verify`: the search runs in a worker thread and is stopped at the limit; the answer is `unknown` with `timed_out: true`.
- `load_net` writes every net as JSON-LD, so `info` and `incidence` work on array-shape nets; rate 0 switches a transition off; the eager CID is capped (bug fixes B3, B4, B5 from the 0.4.0 test report).
- The eager CID guard counts places, transitions and arcs (250 in all, 50 places), so a net with few places and many transitions no longer stalls `load_net`; the proof view shows the engine's own reason a search stopped (a local `explain_truncation` argument on the hosted `verify` call; the `verify` tool's answers stay byte-equal to pflow.xyz's); a negative rate in a pflow.xyz document is refused as the array shape refuses it; example pages link the CID pflow.xyz publishes the net under.
- The bundled ontology snapshot is `release.ttl`, the graph ontology.pflow.xyz publishes (0.10.0), in place of the authoring build: it has every term the lessons name (a test looks each one up), and none of the modules the ontology has not released. A test compares the ontology's pattern entries with `bundle_parts`.
- Server instructions steer Claude to build pages with `artifact_html` and publish them with its own Artifact tool.
- `tour`: the pflow.xyz tutorial offline and as data (`place`, `menu`, `lesson`, `predict`), with the `learn-pflow` prompt. The words are pflow.xyz's own, vendored and hash-locked; `predict` is the only call that returns a reveal; the caller carries the progress and nothing is stored. `deliver: "page"` is refused, since there is no linked page. All six paths, 24 lessons. The `lean` lesson writes the proof file and says it is not checked here, since no Lean checker ships with the package; when the file is one pflow.xyz has had checked, by its SHA-256, it says so.
- `verify`, `reachability` and `invariants` say what they found in plain sentences (`in_plain_words`) and take `vocabulary`, your own names for a net's parts. `info` takes `read_back`, `scenario` and `vocabulary` and says a net back; `edit` reads back what it built. The sentences are pflow.xyz's table, vendored, not text in this package's code.
- Answers carry `glossary`, the ontology terms they use, as pflow.xyz/mcp's do; `reachability` lists transitions that never fire in sorted order; a search that stopped at its budget carries `state_budget_note`.
- `verify` refuses an unknown property kind and names the kinds there are, as pflow.xyz/mcp now does. It answered `unknown`, which reads as a search that stopped.
- `bundle_parts` is joined to the ontology: each part's everyday names, term, chapters and net CID, and `find` by plain words. `get` reads a catalog or lesson net by its CID, and tools that take `net` take such a CID.
- Every answer carries `provenance` (the call and the engine), the record pflow.xyz/mcp's answers carry. A client that compares whole answers will see the new field.
- `fire` takes a `sequence`, `simulate` takes `t_end` and `points`, and those two and `reachability` take a net as an object, with the hosted tools' answers, so a call quoted by a lesson re-runs here.
- A lone arc weight of 0 is 1 in every tool that reads a net, on flow, read and inhibitor arcs, as in the editor and on pflow.xyz/mcp (go-pflow v0.37.0); `info`, `incidence`, `invariants`, `validate`, `verify` and `edit`'s read-back dropped the arc. `sde` and `what_if` read it the same way; they dropped a flow arc of weight 0.
- A net with a guard is refused by `info`, `incidence`, `invariants`, `reachability`, `verify`, `fire`, `simulate` and `validate`, which ran it as if unguarded. The refusal is pflow.xyz/mcp's: it names the transition, says a guard that only compares a count can be an arc weight, and names the path that does evaluate guards. `check` answers `ok: false` with it, `edit` puts it in its warning, and `sde`, `what_if` and `load_net` now give that next step too. `cid` and `export` still take the net.
- `simulate` runs each colour of a coloured net by itself and answers with the sums, as pflow.xyz/mcp does; it ran the totals, so its numbers were off on such a net. `verify` writes an L4 witness at the start marking as an empty trace, not null.
- CIDs follow sealing contract version 2, as pflow.xyz's do: a null before a value in a list (`capacity: [null, 3]`) keeps its place. Only such nets get a new CID.
- `make wasm-mcp-test` runs every `test-*.mjs`, a corpus check and `npm pack`.

Unchanged limits: guards, stages and rate schedules are refused; a composition's `cid` is refused; no SPARQL (the ontology server's `sparql_query` does that; pflow.xyz/mcp has no SPARQL tool).

## 0.4.1

Fixes for the five bugs the 0.4.0 test round found (`docs/pflow-mcp-0.4.0-test-report.md`, B1 to B5), each held by a regression test in `test-fixes-041.mjs` and `test-tools.mjs`.

- **B1, a large search no longer poisons the server.** The reachability cycle search (`pflow-reachability`'s `dfs_cycles`) walks an explicit stack instead of recursing once per state, so `max_states` of 15,000 to 20,000 no longer overflows the wasm stack. `reachability`, `validate` and `verify` run in a worker thread with its own engine and take `timeout_ms` (default 10000, max 120000): past it the answer is `unknown` with `timed_out: true`. A WebAssembly trap on the main engine now restarts it from a fresh instance and reloads every loaded net at its initial marking, instead of leaving every later call failing with "memory access out of bounds".
- **B2, `artifact_html` draws the ODE chart.** The page read `series[p].values || series[p]`, which picks `Array.prototype.values` for an ODE series and threw "function is not iterable". Both ODE and SSA now draw one line per place (checked in headless Chrome).
- **B3, the hosted-name tools read both net shapes.** `load_net` stores every net as pflow.xyz JSON-LD, and an array-shape net given inline (`places: [...]`, `arcs: [{from, to}]`) is converted first, so `check`, `cid`, `edit`, `info`, `validate`, `verify`, `invariants`, `incidence`, `export`, `sde` and `what_if` all accept it. A net that cannot be read says which shape it was taken for and why.
- **B4, rate 0 is a real rate.** In `simulate`, `stochastic` and a model's own transition rates, 0 switches the transition off; `null` means unset (the net's rate, else 1). A negative rate is refused.
- **B5, sealing is quadratic, not cubic.** The URDNA2015 canonicaliser behind every CID cloned its identifier issuer at every step of an RDF list's chain of tied blank nodes. It no longer does, and every CID is unchanged (pinned by `crates/pflow-hosted/tests/seal_cost.rs`). A 200-place net seals in about 2.6 s in wasm (53 s before). `cid`, `export` and `edit` run in the worker with `timeout_ms` (default 60000), so they never block the server, and a seal past the limit is stopped with an error saying so. `load_net` still computes the CID eagerly only up to 50 places and 250 nodes plus arcs; above that `cid` is null with `cid_skipped`, and the `cid` tool computes it on demand. `edit` takes `cid: false` to skip the seal.
- Also: an array-shape net's name is optional; a fractional arc weight is refused, naming the arc; `invariants` answers `[]` on a net that has none.

Also new since 0.4.0, from main: `bundle_net`, `bundle_prove`, `bundle_check_proof`, `bundle_parts` and `compose_canvas`.

## 0.4.0

First published version: the engine as a local MCP server, the pflow.xyz/mcp tools offline, ontology snapshot, chyp-rs tools.
