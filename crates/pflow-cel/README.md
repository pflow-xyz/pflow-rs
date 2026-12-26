# pflow-cel

Checks a proposed firing of a token model: a net, the marking before, a
transition with its bindings, and the marking claimed after. The answer is
that the firing is one the net allows, or the first rule it breaks. Guards are
translated to [CEL](https://cel.dev) and run on cel-rust.

```rust
use pflow_cel::{validate_firing, Kind, Marking, Net};
use pflow_tokenmodel::erc;
use serde_json::json;

let a = "0x00000000000000000000000000000000000000a1";
let b = "0x00000000000000000000000000000000000000b0";
let m = |v| serde_json::from_value::<Marking>(v).unwrap();

let net = Net::new(erc::go_pflow::erc020("ERC20Token"));
let before = m(json!({"totalSupply": 100, "balances": {a: 60, b: 40}}));
let call = m(json!({"from": a, "to": b, "amount": 25}));
let after = m(json!({"totalSupply": 100, "balances": {a: 35, b: 65}}));
assert_eq!(validate_firing(&net, &before, "transfer", &call, &after), Ok(()));

let wrong = m(json!({"totalSupply": 100, "balances": {a: 35, b: 66}}));
let refused = validate_firing(&net, &before, "transfer", &call, &wrong).unwrap_err();
assert_eq!(refused.kind, Kind::MarkingMismatch);
```

It validates; it does not execute. A valid firing is consistent with the net
it was checked against, which says nothing about whether the net is the one
you meant.

`testdata/conformance.json` holds the shared conformance vectors. go-pflow's
`cel` package commits the same bytes and gives the same verdicts, and
`pflow-solidity` turns them into Foundry tests of the contracts it writes.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
