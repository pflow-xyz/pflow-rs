# pflow-reachability

Every state a Petri net can reach: the reachability graph, unbounded places with
a witness, deadlocks, liveness, and the sums a net conserves.

```rust
use pflow_metamodel::Model;
use pflow_reachability::{Analyzer, InvariantAnalyzer};

let model: Model = serde_json::from_str(r#"{
  "name": "queue",
  "places": [{"id": "waiting", "initial": 2}, {"id": "served"}],
  "transitions": [{"id": "serve"}],
  "arcs": [{"from": "waiting", "to": "serve"}, {"from": "serve", "to": "served"}]
}"#)?;
let result = Analyzer::new(&model).analyze();
assert!(result.bounded && result.is_complete);

let start = model.initial_marking();
let kept = InvariantAnalyzer::new(&model).find_p_invariants(&start);
assert_eq!(kept[0].value, 2); // waiting + served is always 2
# Ok::<(), serde_json::Error>(())
```

A search that stops at its state limit says so: `is_complete` is false, and its
verdicts are `Unknown` where the unexplored part could change them.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
