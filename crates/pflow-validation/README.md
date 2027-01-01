# pflow-validation

Looks a Petri net over for mistakes: empty nets, negative markings, more tokens
than a place can hold, parts that connect to nothing, transitions that can't
fire, and places that grow without limit.

```rust
use pflow_metamodel::Model;
use pflow_validation::Validator;

let model: Model = serde_json::from_str(r#"{
  "name": "queue",
  "places": [{"id": "waiting", "initial": 2}, {"id": "served"}],
  "transitions": [{"id": "serve"}],
  "arcs": [{"from": "waiting", "to": "serve"}, {"from": "serve", "to": "served"}]
}"#)?;
let found = Validator::new(&model).validate();
assert!(found.valid);
assert!(found.summary.conserved);
# Ok::<(), serde_json::Error>(())
```

To ask whether a property holds, use
[`pflow-verify`](https://crates.io/crates/pflow-verify).

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
