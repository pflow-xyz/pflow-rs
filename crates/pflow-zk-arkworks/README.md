# pflow-zk-arkworks

Proves that a transition of a Petri net fired correctly, without showing the
marking: Groth16 over BN254 with Poseidon hashes, on
[arkworks](https://arkworks.rs).

```rust,no_run
use pflow_core::PetriNet;
use pflow_zk::{fire_transition, IncidenceMatrix, PetriProver, TransitionWitness};
use pflow_zk_arkworks::ArkworksProver;

let net = PetriNet::build().sir(999.0, 1.0, 0.0).done();
let matrix = IncidenceMatrix::from_petri_net(&net);
let mut prover = ArkworksProver::new(matrix.clone());
prover.setup()?;

let pre_marking = matrix.initial_marking(&net);
let post_marking = fire_transition(&matrix, &pre_marking, 0)?;
let proof = prover.prove(&TransitionWitness { pre_marking, transition_id: 0, post_marking })?;
assert!(prover.verify(&proof)?);
# Ok::<(), pflow_zk::ZkError>(())
```

`setup` makes the proving and verifying keys on one machine, so whoever runs it
could forge proofs. The circuit has not been audited.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
