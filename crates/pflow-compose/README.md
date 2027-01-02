# pflow-compose

Joins nets into bigger ones. A `Bundle` holds separately written nets and the
typed links between them, and `flatten` makes one net of the whole. Also
templates, and a saga type for steps that can be undone.

```rust
use pflow_compose::bundle::{Bundle, Subnet};
use pflow_metamodel::Model;

let model: Model = serde_json::from_str(r#"{
  "name": "queue",
  "places": [{"id": "waiting", "initial": 1}],
  "transitions": [{"id": "serve"}],
  "arcs": [{"from": "waiting", "to": "serve"}]
}"#)?;
let mut shop = Bundle::new("shop");
shop.add_subnet(Subnet { id: "counter".into(), model: model.clone(), ..Default::default() });
shop.add_subnet(Subnet { id: "kitchen".into(), model, ..Default::default() });
let flat = shop.flatten().unwrap();
assert_eq!(flat.places.len(), 2);
# Ok::<(), serde_json::Error>(())
```

The order in which nets are joined does not change the result.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
