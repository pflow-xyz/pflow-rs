# pflow-zk

The shared half of pflow's zero-knowledge proofs: a net as integer matrices, the
firing rule on them, and `PetriProver`, the trait a proof system implements.
The prover is [`pflow-zk-arkworks`](https://crates.io/crates/pflow-zk-arkworks).

```rust
use pflow_core::PetriNet;
use pflow_zk::{fire_transition, IncidenceMatrix};

let net = PetriNet::build()
    .place("waiting", 3.0)
    .place("served", 0.0)
    .transition("serve")
    .arc("waiting", "serve", 1.0)
    .arc("serve", "served", 1.0)
    .done();
let matrix = IncidenceMatrix::from_petri_net(&net);
let before = matrix.initial_marking(&net);
// Places are in alphabetical order: served, then waiting.
assert_eq!(fire_transition(&matrix, &before, 0).unwrap(), vec![1, 2]);
```

Arc weights are rounded to integers here.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
