# pflow-verify

Asks whether something is true of a Petri net, and answers proved, refuted or
unknown. A refutation comes with the firing sequence that shows it, and unknown
means the search stopped early: it is never a pass.

```rust
use pflow_metamodel::Model;
use pflow_verify::{Kind, Property, Status, Verifier};

let model: Model = serde_json::from_str(r#"{
  "name": "queue",
  "places": [{"id": "waiting", "initial": 2}, {"id": "served"}],
  "transitions": [{"id": "serve"}],
  "arcs": [{"from": "waiting", "to": "serve"}, {"from": "serve", "to": "served"}]
}"#)?;
let report = Verifier::new(&model).check(&[
    Property::invariant("waiting + served == 2"),
    Property::new(Kind::Bounded),
    Property::invariant("served == 0"),
]);
assert_eq!(report.verdicts[0].status, Status::Proved);
assert_eq!(report.verdicts[1].status, Status::Proved);
assert_eq!(report.verdicts[2].status, Status::Refuted);
# Ok::<(), serde_json::Error>(())
```

A verdict is about the net. Whether the net is a fair picture of your system is
yours to judge.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
