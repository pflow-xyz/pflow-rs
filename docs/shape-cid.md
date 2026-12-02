# `shape_cid`: an identity for a net's isomorphism class

**Status:** shape version 1, implemented by `crates/pflow-canon`.
**Leaves alone:** the document `cid` (`seal-cid.mjs`, `internal/seal`,
`pflow_tokenmodel::compute_cid`). Nothing here changes how any document seals.

A pflow net already has a `cid`: the CIDv1 of its JSON-LD *document*
(URDNA2015, SHA-256). Place and transition ids, labels, coordinates and the
order of the arcs are all in that document, so renaming a place, moving it, or
listing two arcs the other way round gives the same net a new `cid` (see
[the arc-order finding](#the-document-cid-and-arc-order) below).

`shape_cid` is a second, additive identity: the CID of a canonical form of the
net's **shape**, the structure that is left once every name and every
coordinate is dropped. Two nets get the same `shape_cid` exactly when they are
isomorphic: when one is the other with its places and transitions renamed and
re-listed.

## What the shape is

The shape of a net is a directed multigraph with labels:

| Part | In the shape as | Not in the shape |
|---|---|---|
| Place | a node labelled with its **initial marking** and its **capacity**, each a per-colour vector | its id, `label`, `x`, `y`, `offset` |
| Transition | a node labelled with its **guard** template (below), or none | its id, `label`, `x`, `y`, `offset`, `rate` |
| Role | the **partition** of transitions by role: which transitions share one | the role's name (`"x"`, `"default"`, …) |
| Arc | a directed edge from its source to its target, labelled with **inhibitor** (yes/no) and its **weight** vector; parallel arcs are kept (a multiset) | its position in `arcs` |
| Colours | the position of each entry in a vector | the `token` list (colour names) |
| Document | — | `@id`, `@context`, `name`, `description`, `parents`, every other key |

Vectors are read exactly as the engines read them (pflow-core `FloatVec`,
go-pflow `toFloatSlice`): an array's `null` or non-number entry is `0`; a bare
number or decimal string is one entry; absent or `null` is no entries (for an
arc's weight, `[1]`). Then a vector is **normalised**: `0`, `null` and a missing
entry all read the same (no tokens; an unbounded capacity, as every engine reads
capacity 0), so trailing zeros are dropped and `-0` is `0`. `[2, 0, 0]` and
`[2]` are one marking; `[null]`, `[0]` and `[]` one capacity. This is the same
rule as sealing contract version 2's "trailing nulls are dropped".

Numbers are any finite doubles (fractional markings and weights occur in
continuous models); they are written as the shortest decimal that reads back to
the same double, without an exponent.

An arc normally joins a place and a transition. Shape A does not forbid an arc
between two places or two transitions, and a stored example net
(`z4EBG9jGDZ27…`) has nine; no engine fires along one, but it is part of the
document, so it is part of the shape (an edge like any other). An arc whose
source or target names no node is refused.

### Guards and labels: an injective label code

The Lean result (below) needs transition labels encoded *injectively*: two
transitions get the same code only if they have the same label. A guard is
text, and the text usually names places, which would put names back into the
shape. So a guard enters as a **template plus references**:

* the guard is trimmed; an empty guard is no guard;
* an identifier (`[A-Za-z_][A-Za-z0-9_]*`, outside a `'…'` or `"…"` string
  literal) that is a place id is replaced by `${k}`, where `k` numbers the
  distinct places the guard names in order of first mention, and an edge
  place → transition labelled "guard reference `k`" is added;
* every other `$` is written `$$`, so the template is unambiguous.

The template and the references together give back the guard text up to
renaming places, and the template is written into the canonical form as a JSON
string, verbatim; the code is the string itself, so it is injective by
construction. What this does **not** do: decide that two different guard texts
mean the same thing (`x>1` and `x > 1` are different shapes). Semantic
equivalence of guards is undecidable in general and out of scope.

A role is a name too (`"x"`, `"o"`, `"barista"`), so only the partition is
kept: for tic-tac-toe, swapping the roles of the two players along with their
pieces is a symmetry, and the shape says so. Kinetic rates are parameters of a
model, not its structure, and are left out: the same net with other rates has
the same shape.

Compositions (`PetriNetBundle`) and plans (`SearchPlan`) have no shape in
version 1: `shape_cid` is refused for them.

## The canonical form

`pflow-canon` computes a canonical labelling of the shape graph and writes the
graph under it as canonical JSON text (pflow-xyz `docs/model-identity.md`'s
canonical JSON: keys sorted by code point, no whitespace, strings escaped only
for `"`, `\` and controls below 0x20):

```text
{"arcs":[[s,t,inhibit,[w…]],…],"guardRefs":[[t,k,p],…],
 "places":[[[initial…],[capacity…]],…],"roles":[[t,…],…],
 "transitions":[guard|null,…],"v":1}
```

Nodes are named by canonical index: `i < P` is `places[i]`, `P + j` is
`transitions[j]`. `arcs` is sorted by (source, target, inhibit, weight), the
weight compared element by element with a proper prefix first; `guardRefs` is
sorted; `roles` lists each class's transitions ascending, classes sorted.
`"v"` is the shape version: a change to what the shape includes or how it is
written is a new version.

`shape_cid` is the CIDv1 of those bytes with the encoding the document `cid`
uses: multicodec dag-json (`0x0129`), multihash sha2-256, base58btc with the
`z` prefix. (The canonical text is itself valid dag-json, so the codec is
accurate.) It therefore looks like any other pflow CID (`z4EBG9j…`); which one
a string is depends on where it was found, so it is always given as a field
named `shape_cid`.

Example, pflow-xyz `parity/fixtures/coffee-shop.jsonld` (three colours):

```text
{"arcs":[[0,4,0,[0,0,1]],[1,4,0,[0,1]],[2,4,0,[1]],[3,8,0,[1]],[4,3,0,[1]],
 [5,0,0,[0,0,3]],[6,1,0,[0,3]],[7,2,0,[1]]],"guardRefs":[],
 "places":[[[0,0,5],[0,0,10]],[[0,5],[0,10]],[[2],[10]],[[],[5]]],
 "roles":[[4,5,6,7,8]],"transitions":[null,null,null,null,null],"v":1}
shape_cid z4EBG9jA1zkyACnJguKGeHT3dJDYHDGa8o8i19jGfMUpgUv7xzk
```

(written here over four lines; the hashed text has no line breaks.)

### The algorithm

Individualisation-refinement, the scheme of nauty and Traces (McKay and
Piperno, *Practical graph isomorphism, II*, J. Symbolic Computation 60, 2014),
written in `crates/pflow-canon/src/search.rs` without a graph library:

1. **Colour refinement.** Start from the ordered partition of nodes by (kind,
   label): places, then transitions, then role nodes. Split each cell by every
   node's sorted multiset of (neighbour's cell, edge label, direction), in
   place, until nothing splits (an equitable partition). This is the Lean
   `FNet.wl` refinement. It is invariant: it reads only cells and labels.
2. **Search.** If the partition is not discrete, take the first smallest
   non-singleton cell and, for each node in it, individualise that node (split
   it off in front) and refine again. The leaves are orderings of all nodes.
   The canonical ordering is the leaf whose labelled edge list is least.
3. **Pruning.** Two leaves with equal edge lists give an automorphism; the
   subtree it maps onto an explored one is abandoned (nauty's jump back to the
   first or best path), and a child in the same orbit as an explored child,
   under the automorphisms found so far that fix the node's path, is skipped.
   Both skip only subtrees whose leaves have all been seen. The search keeps
   its own stack, so a deep tree does not overflow the browser's call stack.

Refinement alone would not be enough: it cannot tell a 6-cycle from two
triangles (`wl_not_complete`), or any two 3-regular graphs of one size apart.
The search is what makes the labelling complete.

## What is proved, and what is tested

The Lean formalisation is book-pflow-xyz
`proofs/PflowProofs/Tense/Canonical.lean` (layer 8, no `sorry`; axioms
`propext`, `Classical.choice`, `Quot.sound`). For a finite net `F` with a
marking and transition labels (`FNet`), `F.canon code` is the
lexicographically least encoding over all orderings of places and transitions:

* `FNet.canon_eq_of_iso`: isomorphic nets have equal `canon` (no hypotheses);
* `FNet.canon_eq_iff`: with an injective `code`, equal `canon` **iff**
  isomorphic;
* `FNet.cid_eq_of_iso`, `FNet.iso_or_collision`, `FNet.cid_eq_iff`: hashing
  `canon` gives an iso-invariant identifier for any hash; equal identifiers
  mean isomorphic **or** a hash collision; with an injective hash, equal iff
  isomorphic;
* `wl_not_complete`: 1-WL refinement is sound but not complete.

`shape_cid` is **not** `H (canon F)` for the Lean `canon`: computing the
lexicographically least encoding is brute force (`nP! · nT!`). It hashes a
different canonical form, the least *leaf* of a pruned search tree. The Lean
theorems say what any complete canonical form buys once hashed; that this one
is complete is the standard argument for individualisation-refinement (sketched
in `search.rs`), and it is **tested, not proved** here. The Lean does not
formalise the pruning (the Lean's own README says so), nor capacities,
inhibitors, colours, roles or guards.

The tests (`cargo test -p pflow-canon`):

| | Test | What it checks |
|---|---|---|
| (a) | `tests/iso_invariance.rs` | 400 random nets (guards, roles, colours, inhibitors, parallel and same-kind arcs) and 120 nets of disjoint copies (large automorphism groups), each re-written 3–4 times with new names, shuffled arcs, moved nodes and vectors written in their equivalent forms: one `shape_cid`; one more token: another. Cycles, complete bipartite nets and isolated places up to 120 nodes |
| (b) | `tests/separation.rs` | 1-WL-equivalent, non-isomorphic pairs, each first checked 1-WL-equivalent by refining their disjoint union: the Lean's C6 / two triangles, the undirected pair, the cube / Wagner graph, the 4×4 rook's graph / Shrikhande graph (srg(16,6,2,2)), and Cai–Fürer–Immerman pairs over K4 and K3,3 (100 and 150 nodes): different `shape_cid`s |
| (c) | `tests/lean_oracle.rs` | A line-for-line port of the Lean `enc`/`canon`; the Lean's own `exF`/`exG`/`exH` example. Every `FNet` up to `nP + nT ≤ 5` (values in {0,1}) and up to (2,2) with values in {0,1,2}: **793,585 nets, 158,504 isomorphism classes**, and `canon F = canon G` ⇔ `shape_cid F = shape_cid G` on all of them (the 27,316-net subset runs by default; the rest with `--release -- --ignored`, about 15 s). Beyond the Lean fragment, a brute-force oracle over the full shape (least canonical text over all orderings): 9,000 random nets with renumbered copies, 2,706 classes, agree |
| (d) | `tests/goldens.rs` + `crates/pflow-wasm/npm/shape-test.mjs` | every `.jsonld` in pflow-xyz (55 documents) plus edge cases: `shape_cid`s pinned in `tests/fixtures/goldens.json`, checked natively and through the WASM build (`shapeCid` in `@pflow-xyz/pflow-wasm`); pflow-xyz's Go port is held to the same file |

## Performance

Release build on gir (x86-64), the corpus's slowest nets:

| Net | Nodes in the graph | Search nodes / leaves | Time |
|---|---|---|---|
| `game-ttt-wide` | 296 | 27,261 / 233 | ≈ 270 ms |
| `game-connect-4` (368 KB, the largest document) | 354 | 3 / 2 | ≈ 6 ms |
| `game-connect-3` | 133 | 3 / 2 | ≈ 2 ms |
| tic-tac-toe | 66 | 10 / 4 | ≈ 1 ms |

`game-ttt-wide` is slow for its size because it has a large automorphism group
that refinement does not break up: every level of the first path costs one more
descent to find the automorphism that prunes it. Traces' experimental paths
would cut this; they are not needed under the one-second budget.

## The document CID and arc order

Checked, not changed. In the sealing context `arcs` is an `@list`
(`seal-cid.mjs`, `internal/seal/seal.go`), so the N-Quads are an RDF list in
array order, and **the order of the arcs is part of the document CID**.
Measured on pflow-xyz `parity/fixtures/coffee-shop.jsonld`, identically by the
Go sealer (`internal/seal.SealJSONLD`) and the Rust one
(`pflow_tokenmodel::compute_cid`):

| Document | `cid` |
|---|---|
| as stored | `z4EBG9jDsuUdvVN4bUXRHxoDG3p274FfhcJd8BiruRcE1jLCHi8` |
| `arcs` reversed | `z4EBG9j11DDQgds6AyfS1H2LN91hsHGuT8KHiCtE8iH5shoeyay` |
| first two arcs swapped | `z4EBG9j3BJVfZNZQFmNTAeK7tKXExvKksYjzTbsiKUzYScoEhAH` |
| one place renamed consistently | `z4EBG9j3mQNrXp8zUijWJ9Ap2hCpBHAQbQeebcdFFMMHdwCaNJ7` |

The same holds for SIR. `places` and `transitions` are JSON objects keyed by
id, which JSON-LD reads as a set of properties, so the order of their keys in
the file does not matter; their ids do. `shape_cid` is the same for all four
rows above.

## Where it is

* `crates/pflow-canon`: `canonicalize_json` / `shape_cid` / `ShapeNet`;
  `cargo run -p pflow-canon --example shape -- net.jsonld` prints the
  canonical text, `shape_cid` and the search statistics.
* `crates/pflow-wasm`: `shapeCid(model)` and `shape(model)` in
  `@pflow-xyz/pflow-wasm`.
* pflow-xyz: a Go port held to `tests/fixtures/goldens.json`; the server shows
  and serves `shape_cid` beside `cid`.
* ontology-pflow-xyz: the term `pflow:shapeCid`.
