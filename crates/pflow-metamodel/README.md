# pflow-metamodel

A model as places, transitions and arcs, with stages, schedules, parameters
and access rules, and the one firing rule the pflow engines share: when a
transition is enabled, and what firing it does. Also exact search over a
net's markings (`game`), for nets that are two-player games.

```rust
use pflow_metamodel::Model;

let model: Model = serde_json::from_str(r#"{
  "name": "queue",
  "places": [{"id": "waiting", "initial": 1}, {"id": "served"}],
  "transitions": [{"id": "serve"}],
  "arcs": [{"from": "waiting", "to": "serve"}, {"from": "serve", "to": "served"}]
}"#)?;
let before = model.initial_marking();
let after = model.fire("serve", &before);
assert_eq!(after["served"], 1);
assert!(!model.enabled("serve", &after));
# Ok::<(), serde_json::Error>(())
```

The search tests and examples are in the repository, not in this package:
they load their nets through `pflow-parser`.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
