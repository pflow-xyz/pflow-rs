# pflow

Petri nets in Rust: build one, run it, and describe token models as text. This
crate gathers the parts most programs start with.

```rust
use pflow::*;

// An epidemic: susceptible, infected, recovered.
let (net, rates) = PetriNet::build().sir(999.0, 1.0, 0.0).with_rates(1.0);
let start = net.set_state(None);
let problem = Problem::new(net, start, [0.0, 100.0], rates).unwrap();
let (end, settled) = find_equilibrium(&problem);
assert!(settled && end["I"] < 1.0);

// A token model, checked when this compiles.
let counter = schema!(r#"
  (schema counter
    (version v1.0.0)
    (states (state count :kind token :initial 5))
    (actions (action inc))
    (arcs (arc inc -> count)))
"#);
assert_eq!(counter.name, "counter");
```

Turn on a feature for more:

- `solidity`: smart contracts from token models, with tests that hold the
  contract to the net.
- `cel`: checks a proposed firing against a net.
- `zk` and `zk-arkworks`: zero-knowledge proofs that a firing was correct.

Other parts are crates of their own:

- [`pflow-verify`](https://crates.io/crates/pflow-verify): is a property proved,
  refuted or unknown?
- [`pflow-reachability`](https://crates.io/crates/pflow-reachability): every state
  a net can reach.
- [`pflow-compose`](https://crates.io/crates/pflow-compose): join nets into bigger
  ones.
- [`pflow-learn`](https://crates.io/crates/pflow-learn): fit rates to data.
- [`pflow-mining`](https://crates.io/crates/pflow-mining): find a net in an event
  log.
- [`pflow-cli`](https://crates.io/crates/pflow-cli): the `pflow` command.

Nets drawn on [pflow.xyz](https://pflow.xyz) load with
[`pflow-parser`](https://crates.io/crates/pflow-parser).

pflow is before 1.0, so a minor version can change the API. All pflow crates of
one release share a version; use them together.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
