# pflow-solver

Runs a Petri net forward in time. As rates, with ordinary differential
equations under mass-action kinetics (Tsit5, RK4 and implicit methods, with
equilibrium detection), or as single random firings, with Gillespie's method.

```rust
use pflow_core::PetriNet;
use pflow_solver::{find_equilibrium, Problem};

let (net, rates) = PetriNet::build().sir(999.0, 1.0, 0.0).with_rates(1.0);
let start = net.set_state(None);
let problem = Problem::new(net, start, [0.0, 100.0], rates)?;
let (end, settled) = find_equilibrium(&problem);
assert!(settled && end["I"] < 1.0);
# Ok::<(), pflow_solver::ContextualArcError>(())
```

`ssa` is the portable Gillespie engine: the same model and seed give the same
trajectory, byte for byte, here and in pflow's Go and JavaScript engines.

A net with read or inhibitor arcs has no mass-action reading, so `Problem::new`
refuses it. `Problem::with_contextual` says what to do with them instead.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
