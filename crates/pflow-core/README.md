# pflow-core

The Petri net types the other pflow crates share: places, transitions, arcs
and markings, a fluent builder, the pflow.xyz editor's JSON, and colour
expansion.

```rust
use pflow_core::PetriNet;

let net = PetriNet::build()
    .place("waiting", 3.0)
    .place("served", 0.0)
    .transition("serve")
    .arc("waiting", "serve", 1.0)
    .arc("serve", "served", 1.0)
    .done();
assert_eq!(net.set_state(None)["waiting"], 3.0);
```

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
