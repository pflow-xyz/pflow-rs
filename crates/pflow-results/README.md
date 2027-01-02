# pflow-results

Simulation results as one JSON document: the model, the settings, the time
series and a summary. The format is go-pflow's.

```rust
use pflow_core::PetriNet;
use pflow_results::results::{from_json, to_json, Builder};
use pflow_solver::{methods, solve, Options, Problem};

let (net, rates) = PetriNet::build().sir(999.0, 1.0, 0.0).with_rates(1.0);
let start = net.set_state(None);
let problem = Problem::new(net.clone(), start, [0.0, 1.0], rates).unwrap();
let run = solve(&problem, &methods::tsit5(), &Options::default_opts());

let results = Builder::new()
    .with_model(&net, "sir")
    .with_solution(&run, "tsit5", 0.0, 50)
    .build();
let read_back = from_json(&to_json(&results).unwrap()).unwrap();
assert_eq!(read_back.model.name, "sir");
```

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
