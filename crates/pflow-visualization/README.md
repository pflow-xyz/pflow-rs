# pflow-visualization

Draws Petri nets and simulation runs as SVG.

```rust
use pflow_core::PetriNet;

let net = PetriNet::build()
    .place("waiting", 3.0)
    .place("served", 0.0)
    .transition("serve")
    .arc("waiting", "serve", 1.0)
    .arc("serve", "served", 1.0)
    .done();
let svg = pflow_visualization::render_petri_net_svg(&net);
assert!(svg.contains("<svg"));
```

`plot_solution` plots a `pflow_solver` run over time.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
