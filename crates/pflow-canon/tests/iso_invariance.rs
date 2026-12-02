//! (a) Isomorphism invariance: renaming places, transitions and roles,
//! reordering arcs and object keys, moving nodes, and writing vectors in any
//! of their equivalent forms never changes `shape_cid`; changing the net does.

mod common;

use common::{shape_cid, Rng, Spec};

fn check(spec: &Spec, rng: &mut Rng, relabelings: usize) {
    let base = shape_cid(&spec.doc(rng));
    for _ in 0..relabelings {
        assert_eq!(
            shape_cid(&spec.doc(rng)),
            base,
            "relabelled net changed shape_cid: {spec:?}"
        );
    }
    // A different net: one more token somewhere changes the total marking,
    // so it is not isomorphic.
    if spec.np() > 0 {
        let mut other = spec.clone();
        let p = rng.below(spec.np());
        if other.initial[p].is_empty() {
            other.initial[p].push(0);
        }
        other.initial[p][0] += 1;
        assert_ne!(
            shape_cid(&other.doc(rng)),
            base,
            "a different marking kept shape_cid"
        );
    }
}

#[test]
fn random_nets_are_invariant_under_relabelling() {
    let mut rng = Rng(0x5eed_0001);
    for i in 0..400 {
        let np = rng.below(9);
        let nt = rng.below(9);
        let colors = 1 + rng.below(2);
        let density = 10 + rng.below(30);
        let spec = Spec::random(&mut rng, np, nt, density, colors, true);
        check(&spec, &mut rng, 4);
        let _ = i;
    }
}

#[test]
fn symmetric_nets_are_invariant_under_relabelling() {
    // Disjoint copies of a component: large automorphism groups, the case
    // the search prunes with automorphisms.
    let mut rng = Rng(0x5eed_0002);
    for _ in 0..120 {
        let np = 1 + rng.below(4);
        let nt = 1 + rng.below(4);
        let guards = rng.chance(1, 2);
        let part = Spec::random(&mut rng, np, nt, 40, 1, guards);
        let spec = part.copies(2 + rng.below(6));
        check(&spec, &mut rng, 3);
    }
}

#[test]
fn uniform_structures_are_invariant() {
    // Cycles, complete bipartite nets and isolated places: every vertex of a
    // kind alike, so refinement does nothing and the search does it all.
    let mut rng = Rng(0x5eed_0003);
    for n in 1..=12 {
        let mut cycle = Spec {
            initial: vec![vec![]; n],
            capacity: vec![vec![]; n],
            role: vec![0; n],
            guard: vec![None; n],
            arcs: vec![],
            odd: vec![],
        };
        for i in 0..n {
            cycle.arcs.push(common::Arc {
                place: i,
                transition: i,
                out: false,
                inhibit: false,
                weight: vec![1],
            });
            cycle.arcs.push(common::Arc {
                place: (i + 1) % n,
                transition: i,
                out: true,
                inhibit: false,
                weight: vec![1],
            });
        }
        check(&cycle, &mut rng, 3);

        let m = 1 + n / 3;
        let mut kb = Spec {
            initial: vec![vec![1]; n],
            capacity: vec![vec![]; n],
            role: vec![0; m],
            guard: vec![None; m],
            arcs: vec![],
            odd: vec![],
        };
        for p in 0..n {
            for t in 0..m {
                kb.arcs.push(common::Arc {
                    place: p,
                    transition: t,
                    out: false,
                    inhibit: false,
                    weight: vec![1],
                });
            }
        }
        check(&kb, &mut rng, 3);

        let isolated = Spec {
            initial: vec![vec![]; n * 10],
            capacity: vec![vec![]; n * 10],
            role: vec![],
            guard: vec![],
            arcs: vec![],
            odd: vec![],
        };
        check(&isolated, &mut rng, 2);
    }
}

#[test]
fn names_layout_and_display_text_are_not_shape() {
    let a = serde_json::json!({
        "@context": "https://pflow.xyz/schema", "@type": "PetriNet", "name": "a",
        "token": ["https://pflow.xyz/tokens/red"],
        "places": {"p": {"initial": [1], "capacity": [null], "x": 1, "y": 2, "label": "P", "offset": 0}},
        "transitions": {"t": {"role": "x", "x": 3, "y": 4, "label": "T", "rate": 2.5}},
        "arcs": [{"source": "p", "target": "t", "weight": [1], "inhibitTransition": false}]
    });
    let b = serde_json::json!({
        "@id": "z4EBG9jNotChecked", "description": "another",
        "places": {"q": {"initial": 1}},
        "transitions": {"u": {"role": "o"}},
        "arcs": [{"source": "q", "target": "u"}]
    });
    assert_eq!(shape_cid(&a), shape_cid(&b));
}
