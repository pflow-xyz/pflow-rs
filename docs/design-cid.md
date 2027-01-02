# `design_cid`: an identity for a net as its author named it

**Status:** design version 1, implemented by `crates/pflow-canon` (`design.rs`).
**Leaves alone:** the document `cid` and [`shape_cid`](shape-cid.md).

| A net that differs by | `cid` | `design_cid` | `shape_cid` |
|---|---|---|---|
| order of `arcs` | changes | same | same |
| order of `token`, vectors rewritten to match | changes | same | **can change** |
| layout (`x`, `y`, `offset`) | changes | same | same |
| title, description, author, `parents` | changes | same | same |
| ids, labels, role names, colour names | changes | **changes** | same |
| rates | changes | **changes** | same |
| weights, marking, capacity, inhibitors, guards | changes | changes | changes |

`shape_cid` answers "is this the same structure?". It cannot answer "is this
the same design?": swap the names `sell` and `release` in a ticket net and the
shape is unchanged, but the net now sells a ticket when asked to release it.
`design_cid` keeps the names, so it is the one to compare a rebuild against.

Equal `design_cid`s imply equal `shape_cid`s (up to a SHA-256 collision) for
nets that list their colours in the same order. `shape_cid` has no colour names
to sort by and reads colours by position. Nothing is claimed about
equal `cid`s: the document CID goes through JSON-LD, which reads numbers its own
way.

## What the design is

* **Places**, by id: initial marking, capacity, label.
* **Transitions**, by id: guard, label, rate, role.
* **Arcs**, a multiset: source, target, inhibitor, weight.
* **Colours**, the `token` list sorted by name; entry `i` of every vector moves
  with its colour. Entries past the named colours keep their place, and colours
  that share a name keep their listed order.

Left out: layout, `@id`, `@context`, `@type`, `@version`, `name`,
`description` (the net's and its nodes'), `author`, `parents`, `goals`,
`views` and any other key.

Equivalent spellings are one design. Vectors are normalised as `shape_cid`
normalises them. A missing rate is `1`, a missing role `"default"`, a missing
`token` one black token (an empty list stays empty: plain, uncoloured tokens).
Guards and labels are trimmed; an empty one, or a label that repeats the id, is
none. Guard text is compared as text: `x>1` and `x > 1` are two designs.

Parallel arcs are not added together. Two weight-1 arcs from a place and one
weight-2 arc take the same tokens when fired (go-pflow `reachability`), but the
ODE engines multiply the rate by the place once per arc whatever its weight, so
the first runs at `k·x²` and the second at `k·x`. They are two designs.

Refused: whatever has no shape (a composition, a plan, an arc to no node), and
a non-string `label`, a non-numeric `rate` or a `token` that is not a list of
strings.

## The canonical form

```text
{"arcs":[[source,target,inhibit,[w…]],…],
 "places":{id:{"capacity":[…],"initial":[…],"label":text|null},…},
 "token":[colour,…],
 "transitions":{id:{"guard":text|null,"label":text|null,"rate":n,"role":name},…},
 "v":1}
```

Canonical JSON text, as for `shape_cid`. Ids are sorted by code point, arcs by
(source, target, inhibit, weight), colours by name. Names make that order canonical by
themselves, so there is no graph search. `design_cid` is the CIDv1 of those
bytes (dag-json, sha2-256, base58btc). It looks like any other pflow CID, so
always give it as a field named `design_cid`.

## Tests

`cargo test -p pflow-canon --test design`: the canonical text of one net is
pinned; each row of the table above is checked; 400 random nets keep their
`design_cid` when re-listed and moved, and lose it when renamed; every corpus
net's canonical text reads back as a net with the same design (and the same
shape, where its colours were already sorted); two listings of one two-colour
net agree; and
the corpus is pinned in `tests/fixtures/design-goldens.json`.

## Where it is

* `crates/pflow-canon`: `design_cid` / `design_json` / `design`; `cargo run -p
  pflow-canon --example shape -- net.jsonld` prints it beside `shape_cid`.
* `crates/pflow-wasm`: `designCid(model)` and `design(model)` in
  `@pflow-xyz/pflow-wasm`, from the first release after 0.12.1.
* pflow-xyz: a Go port held to `tests/fixtures/design-goldens.json`, and the
  server's `/api/shape`, `/api/save`, `X-Design-CID` on `/o/<cid>` and `pflow_cid`.

* `crates/pflow-hosted`: the offline `cid` tool of `@pflow-xyz/pflow-mcp`, held to
  pflow.xyz/mcp's `pflow_cid` answers. The `design` feature; `pflow-engine` leaves
  it off.
* ontology-pflow-xyz: the term `ns:designCID`, not yet in a release.
