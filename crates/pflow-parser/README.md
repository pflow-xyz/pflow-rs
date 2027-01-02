# pflow-parser

Reads the nets the pflow.xyz editor saves and turns them into the model the
pflow engines run. Coloured places are unfolded on the way, one place for each
colour, and the second value it returns says which place came from which colour.

```rust
let net = br#"{
  "places": {"waiting": {"initial": [1]}, "served": {"initial": [0]}},
  "transitions": {"serve": {}},
  "arcs": [
    {"source": "waiting", "target": "serve", "weight": [1]},
    {"source": "serve", "target": "served", "weight": [1]}
  ]
}"#;
let (model, _colours) = pflow_parser::model_from_json(net)?;
let after = model.fire("serve", &model.initial_marking());
assert_eq!(after["served"], 1);
# Ok::<(), pflow_parser::Error>(())
```

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
