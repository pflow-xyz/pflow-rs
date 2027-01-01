//! The clean-machine check of scripts/package-check.sh for `pflow`: a project
//! with that one dependency. It fails to build if something `pflow` exports
//! needs another crate named in the caller's Cargo.toml, as `schema!` once did.

use pflow::{find_equilibrium, schema, PetriNet, Problem};

fn main() {
    let (net, rates) = PetriNet::build().sir(999.0, 1.0, 0.0).with_rates(1.0);
    let start = net.set_state(None);
    let problem = Problem::new(net, start, [0.0, 100.0], rates).expect("no contextual arcs");
    let (end, settled) = find_equilibrium(&problem);
    assert!(settled && end["I"] < 1.0);

    let counter = schema!(
        r#"(schema counter
             (version v1.0.0)
             (states (state count :kind token :initial 5) (state owner :type string :initial "ada"))
             (actions (action inc))
             (arcs (arc inc -> count)))"#
    );
    let same = pflow::dsl::parse_schema(
        r#"(schema counter
             (version v1.0.0)
             (states (state count :kind token :initial 5) (state owner :type string :initial "ada"))
             (actions (action inc))
             (arcs (arc inc -> count)))"#,
    )
    .expect("parses");
    assert_eq!(format!("{counter:?}"), format!("{same:?}"));
    println!("umbrella: pflow alone runs its example and schema!");
}
