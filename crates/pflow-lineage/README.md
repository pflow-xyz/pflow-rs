# pflow-lineage

The pflow model record: where a Petri-net model came from, what others may do
with it, how a curator judged it, and the notes a reader pinned to its places
and transitions.

The full spec, shared with go-pflow and pflow.xyz, is
[docs/lineage.md](https://github.com/pflow-xyz/pflow-xyz/blob/main/docs/lineage.md).
The conformance vectors in `tests/fixtures/record-vectors.json` are the
contract every implementation passes.

## What the record is

A small JSON-LD object of `@type` `ModelRecord`. It names the model by CID
(`modelCID`) and may carry the net itself (`model`) when the two travel as one
file. It holds the model's parents with the kind of each edge (`derivedFrom`:
`fork`, `cross`, `graft` or `refine`), how it was made (`madeWith`), its
licence, its visibility, an author claim, a verdict (`keep`, `drop` or `star`),
marks pinned to places and transitions, and an optional signature.

## Why it sits beside the net

A net's CID is the hash of its sealed document. Anything written inside the
net moves that CID.

A signature over the CID cannot sit inside what the CID hashes. A verdict or a
mark changes over time, and judging a model must not make a new model.

So the record lives beside the net. The net document, its `cid` and its
`shape_cid` are unchanged by anything in this crate.

## The licence model

Code is MIT. Models and all content (example nets, the ontology, docs content)
are CC0 1.0.

A new model defaults to `CC0-1.0`. Its maker may choose `CC-BY-4.0` or
`all-rights-reserved` instead. These three ids are exact, and a record with any
other spelling is refused.

Private is a visibility, not a licence. A private model never leaves the
machine it was made on.

The word "unlicensed" is never used, and a record that says it is refused.

A fork inherits its parent's licence and visibility. A fork of a CC BY model
must credit the parent's author. A fork of an all-rights-reserved model is
allowed locally, is warned about, and cannot be stored on pflow.xyz, which keeps
only public Creative Commons models.

## Signatures

A signature is a claim, not proof of authorship. A key vouches for the signed
fields of the record, the model's CID among them. It never proves who wrote the
model.

`signing_payload` gives the exact text a signature covers: the RFC 8785
canonical JSON of the signed fields. Verifying the signature is the
application's job.

The default signed fields leave out `verdict`, `judgedBy` and `marks`, so a
judgement can change without breaking a signature.

## Use

```rust
use pflow_lineage::{parse, signing_payload, License};

let record = parse(r#"{
    "modelCID": "zb2rhkZx5wMs1MYjM4VfBLYW3JNtmrR8BqrAHcG9RxgPTyQSc",
    "derivedFrom": [{"cid": "zb2rhe5P4gXftAwvA4eXQ5HJwsER2owDyS9sKaQRRVQPn93bA", "kind": "merge"}]
}"#).unwrap();
assert_eq!(record.license, License::Cc0);
assert_eq!(record.to_value()["derivedFrom"][0]["kind"], "cross");
let payload = signing_payload(&record);
assert!(payload.starts_with(r#"{"derivedFrom":"#));
```

`fork`, `fork_warnings`, `Record::storable_on_server` and `prov_embed` carry
the licence rules for an editor or a model page.
