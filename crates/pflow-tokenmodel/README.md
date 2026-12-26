# pflow-tokenmodel

Token models: Petri nets whose places hold data (balances, owners, roles) as
well as counts, and whose transitions carry guards. The crate has the schema,
a runtime that fires it, content IDs, the guard language, and a set of
contract standards written as nets (`standards::all()`: ERC-20, ERC-721,
ERC-1155 and others).

```rust
use pflow_tokenmodel::standards;

let erc20 = standards::all().into_iter().find(|s| s.id == "pflow/ERC20").unwrap();
assert!(erc20.schema.actions.iter().any(|a| a.id == "transfer"));
```

`pflow-solidity` writes a contract from a schema, and `pflow-cel` checks a
proposed firing against one.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
