//! (c) Agreement with the Lean brute-force canonical form.
//!
//! `FNet`, `enc` and `canon` below are a line-for-line port of
//! book-pflow-xyz `proofs/PflowProofs/Tense/Canonical.lean` (layer 8): `enc`
//! writes `nP, nT`, the marking in place order, then per transition its
//! label code and its pre- and post-weights; `canon` is the least `enc` over
//! all `nP! · nT!` orderings. The Lean proves `canon` is a complete invariant
//! for an injective label code (`FNet.canon_eq_iff`).
//!
//! An `FNet` is a net with the shape fragment the Lean models: weights,
//! labels and a marking; no capacities, inhibitors or colours. It becomes a
//! `ShapeNet` with the label as an injective guard text (`L<code>`). The
//! check is that the two invariants induce the same partition: over every
//! net enumerated, `canon F = canon G` iff `shape_cid F = shape_cid G`. Since
//! `canon` is complete and sound (proved), this says `shape_cid` is too, on
//! everything enumerated.

mod common;

use std::collections::HashMap;

use pflow_canon::{ArcDir, ShapeNet};

#[derive(Clone, Debug)]
struct FNet {
    np: usize,
    nt: usize,
    pre: Vec<Vec<u64>>, // [t][p]
    post: Vec<Vec<u64>>,
    label: Vec<u64>,
    m: Vec<u64>,
}

/// `FNet.enc code F σP σT` with `code = id`.
fn enc(f: &FNet, sp: &[usize], st: &[usize]) -> Vec<u64> {
    let mut out = vec![f.np as u64, f.nt as u64];
    out.extend(sp.iter().map(|&p| f.m[p]));
    for &t in st {
        out.push(f.label[t]);
        out.extend(sp.iter().map(|&p| f.pre[t][p]));
        out.extend(sp.iter().map(|&p| f.post[t][p]));
    }
    out
}

/// All permutations of `0..n` (the Lean `perms (List.finRange n)`; order of
/// enumeration does not matter for a minimum).
fn perms(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![vec![]];
    }
    let mut out = Vec::new();
    for p in perms(n - 1) {
        for i in 0..=p.len() {
            let mut q = p.clone();
            q.insert(i, n - 1);
            out.push(q);
        }
    }
    out
}

/// `FNet.canon`: the lexicographically least encoding (all encodings have
/// one length, so `lexLe` is `Vec`'s order).
fn canon(f: &FNet, pp: &[Vec<usize>], pt: &[Vec<usize>]) -> Vec<u64> {
    let mut best: Option<Vec<u64>> = None;
    for sp in pp {
        for st in pt {
            let e = enc(f, sp, st);
            if best.as_ref().is_none_or(|b| e < *b) {
                best = Some(e);
            }
        }
    }
    best.expect("at least one ordering")
}

fn to_shape(f: &FNet) -> ShapeNet {
    let mut net = ShapeNet::new();
    for p in 0..f.np {
        net.add_place(vec![f.m[p] as f64], vec![]);
    }
    for t in 0..f.nt {
        net.add_transition(0, Some(format!("L{}", f.label[t])));
    }
    for t in 0..f.nt {
        for p in 0..f.np {
            if f.pre[t][p] > 0 {
                net.add_arc(
                    p,
                    t,
                    ArcDir::PlaceToTransition,
                    false,
                    vec![f.pre[t][p] as f64],
                );
            }
            if f.post[t][p] > 0 {
                net.add_arc(
                    p,
                    t,
                    ArcDir::TransitionToPlace,
                    false,
                    vec![f.post[t][p] as f64],
                );
            }
        }
    }
    net
}

/// Every FNet of the given size with weights, markings and labels in
/// `0..vals`, decoded from a counter.
fn all_fnets(np: usize, nt: usize, vals: u64, mut each: impl FnMut(&FNet)) {
    let digits = 2 * np * nt + np + nt;
    let total = vals.pow(digits as u32);
    for mut code in 0..total {
        let mut next = || {
            let d = code % vals;
            code /= vals;
            d
        };
        let mut f = FNet {
            np,
            nt,
            pre: vec![vec![0; np]; nt],
            post: vec![vec![0; np]; nt],
            label: vec![0; nt],
            m: vec![0; np],
        };
        for t in 0..nt {
            for p in 0..np {
                f.pre[t][p] = next();
                f.post[t][p] = next();
            }
        }
        for p in 0..np {
            f.m[p] = next();
        }
        for t in 0..nt {
            f.label[t] = next();
        }
        each(&f);
    }
}

/// Cross-checks the partition the two invariants induce; returns (nets,
/// classes).
fn cross_check(sizes: &[(usize, usize, u64)]) -> (usize, usize) {
    let mut by_canon: HashMap<Vec<u64>, String> = HashMap::new();
    let mut by_shape: HashMap<String, Vec<u64>> = HashMap::new();
    let mut nets = 0;
    for &(np, nt, vals) in sizes {
        let (pp, pt) = (perms(np), perms(nt));
        all_fnets(np, nt, vals, |f| {
            nets += 1;
            let c = canon(f, &pp, &pt);
            let s = to_shape(f).canonical().shape;
            if let Some(prev) = by_canon.get(&c) {
                assert_eq!(
                    prev, &s,
                    "Lean canon equal, shape differs (shape not sound): {f:?}"
                );
            } else {
                by_canon.insert(c.clone(), s.clone());
            }
            if let Some(prev) = by_shape.get(&s) {
                assert_eq!(
                    prev, &c,
                    "shape equal, Lean canon differs (shape not complete): {f:?}"
                );
            } else {
                by_shape.insert(s, c);
            }
        });
    }
    assert_eq!(by_canon.len(), by_shape.len());
    (nets, by_canon.len())
}

#[test]
fn lean_example_canonical_form() {
    // The Lean's own kernel-checked example: `exF.canon id =
    // [2, 2, 0, 1, 0, 0, 1, 1, 0, 1, 1, 0, 0, 1]`.
    let ex_f = FNet {
        np: 2,
        nt: 2,
        pre: vec![vec![1, 0], vec![0, 1]],
        post: vec![vec![0, 1], vec![1, 0]],
        label: vec![0, 1],
        m: vec![1, 0],
    };
    assert_eq!(
        canon(&ex_f, &perms(2), &perms(2)),
        vec![2, 2, 0, 1, 0, 0, 1, 1, 0, 1, 1, 0, 0, 1]
    );
    // exG is exF numbered the other way; exH moves the token.
    let ex_g = FNet {
        np: 2,
        nt: 2,
        pre: vec![vec![1, 0], vec![0, 1]],
        post: vec![vec![0, 1], vec![1, 0]],
        label: vec![1, 0],
        m: vec![0, 1],
    };
    let ex_h = FNet {
        m: vec![0, 1],
        ..ex_f.clone()
    };
    let s = |f: &FNet| to_shape(f).canonical().shape_cid;
    assert_eq!(s(&ex_f), s(&ex_g));
    assert_ne!(s(&ex_f), s(&ex_h));
}

#[test]
fn agrees_with_lean_canon_exhaustively_small() {
    // Every net with up to 5 nodes (nP + nT <= 5, so at most 2·3·2 + 5 = 17
    // binary digits for (3,2)/(2,3) — those two are in the ignored test),
    // weights, markings and labels in {0, 1}; and every net up to (1,2)/(2,1)
    // with values in {0, 1, 2}.
    let sizes = [
        (0, 0, 2),
        (1, 0, 2),
        (0, 1, 2),
        (1, 1, 2),
        (2, 0, 2),
        (0, 2, 2),
        (2, 1, 2),
        (1, 2, 2),
        (3, 0, 2),
        (0, 3, 2),
        (2, 2, 2),
        (3, 1, 2),
        (1, 3, 2),
        (4, 1, 2),
        (1, 4, 2),
        (4, 0, 2),
        (0, 4, 2),
        (1, 1, 3),
        (2, 1, 3),
        (1, 2, 3),
    ];
    let (nets, classes) = cross_check(&sizes);
    eprintln!(
        "lean oracle (default): {nets} nets, {classes} isomorphism classes, partitions agree"
    );
}

#[test]
#[ignore = "about 270k nets; run with --release -- --ignored"]
fn agrees_with_lean_canon_exhaustively_five_nodes() {
    let sizes = [(3, 2, 2), (2, 3, 2), (2, 2, 3)];
    let (nets, classes) = cross_check(&sizes);
    eprintln!("lean oracle (ignored, 5 nodes): {nets} nets, {classes} isomorphism classes, partitions agree");
}

// ---- The full shape, beyond the Lean's fragment ----------------------------
//
// The Lean `FNet` has no capacities, inhibitors, colours, roles, guards or
// arcs between two nodes of one kind. For those the oracle is the same idea
// applied to this crate's own serialisation: the least canonical JSON text
// over every ordering of places and transitions (brute force). It is a
// complete invariant for the same reason `canon` is: equal text under some
// orderings is an isomorphism. Random small nets, each with renumbered
// copies, cross-checked as above.

mod full {
    use std::collections::HashMap;

    use pflow_canon::{Node, ShapeNet};

    use super::perms;

    use super::common::Rng;

    fn brute(net: &ShapeNet) -> String {
        let (np, nt) = (net.places.len(), net.transitions.len());
        let roles: std::collections::BTreeSet<usize> =
            net.transitions.iter().map(|t| t.role).collect();
        let tail: Vec<u32> = (0..roles.len()).map(|r| (np + nt + r) as u32).collect();
        let mut best: Option<String> = None;
        for sp in perms(np) {
            for st in perms(nt) {
                let mut order: Vec<u32> = sp.iter().map(|&p| p as u32).collect();
                order.extend(st.iter().map(|&t| (np + t) as u32));
                order.extend(&tail);
                let s = net.canonical_json(&order);
                if best.as_ref().is_none_or(|b| s < *b) {
                    best = Some(s);
                }
            }
        }
        best.expect("one ordering")
    }

    fn random(rng: &mut Rng) -> ShapeNet {
        let (np, nt) = (rng.below(5), rng.below(4));
        let mut net = ShapeNet::new();
        let v = |rng: &mut Rng| -> Vec<f64> {
            (0..1 + rng.below(2)).map(|_| rng.below(2) as f64).collect()
        };
        for _ in 0..np {
            let (i, c) = (v(rng), if rng.chance(1, 3) { v(rng) } else { vec![] });
            net.add_place(i, c);
        }
        for _ in 0..nt {
            let role = rng.below(2);
            let guard = if rng.chance(1, 4) {
                Some(["${0} > 1", "x"][rng.below(2)].to_string())
            } else {
                None
            };
            net.add_transition(role, guard);
        }
        for t in 0..nt {
            if let Some(g) = &net.transitions[t].guard {
                if g.contains("${0}") {
                    if np == 0 {
                        net.transitions[t].guard = Some("x".into());
                    } else {
                        net.guard_refs.push((t, 0, rng.below(np)));
                    }
                }
            }
        }
        let node = |rng: &mut Rng| -> Option<Node> {
            match (np, nt) {
                (0, 0) => None,
                (0, _) => Some(Node::Transition(rng.below(nt))),
                (_, 0) => Some(Node::Place(rng.below(np))),
                _ => Some(if rng.chance(1, 2) {
                    Node::Place(rng.below(np))
                } else {
                    Node::Transition(rng.below(nt))
                }),
            }
        };
        for _ in 0..rng.below(7) {
            if let (Some(a), Some(b)) = (node(rng), node(rng)) {
                let inhibit = rng.chance(1, 4);
                let w = v(rng);
                net.add_arc_between(a, b, inhibit, w);
            }
        }
        net
    }

    /// The same net under random numberings of places, transitions and roles.
    fn renumber(net: &ShapeNet, rng: &mut Rng) -> ShapeNet {
        let (np, nt) = (net.places.len(), net.transitions.len());
        let (pp, pt, pr) = (rng.perm(np), rng.perm(nt), rng.perm(2));
        let mut inv_p = vec![0; np];
        for (i, &p) in pp.iter().enumerate() {
            inv_p[p] = i;
        }
        let mut inv_t = vec![0; nt];
        for (i, &t) in pt.iter().enumerate() {
            inv_t[t] = i;
        }
        let mut out = ShapeNet::new();
        for &p in &pp {
            out.add_place(
                net.places[p].initial.clone(),
                net.places[p].capacity.clone(),
            );
        }
        for &t in &pt {
            out.add_transition(
                pr[net.transitions[t].role],
                net.transitions[t].guard.clone(),
            );
        }
        let map = |n: Node| match n {
            Node::Place(p) => Node::Place(inv_p[p]),
            Node::Transition(t) => Node::Transition(inv_t[t]),
        };
        let mut arcs = net.arcs.clone();
        rng.shuffle(&mut arcs);
        for a in arcs {
            out.add_arc_between(map(a.source), map(a.target), a.inhibit, a.weight);
        }
        for &(t, k, p) in &net.guard_refs {
            out.guard_refs.push((inv_t[t], k, inv_p[p]));
        }
        out
    }

    #[test]
    fn agrees_with_brute_force_on_the_full_shape() {
        let mut rng = Rng(0x0dd_c0de);
        let mut by_brute: HashMap<String, String> = HashMap::new();
        let mut by_shape: HashMap<String, String> = HashMap::new();
        let mut nets = 0;
        for _ in 0..3000 {
            let base = random(&mut rng);
            for k in 0..3 {
                let net = if k == 0 {
                    base.clone()
                } else {
                    renumber(&base, &mut rng)
                };
                nets += 1;
                let (b, s) = (brute(&net), net.canonical().shape);
                assert_eq!(
                    by_brute.entry(b.clone()).or_insert_with(|| s.clone()),
                    &s,
                    "not sound: {net:?}"
                );
                assert_eq!(
                    by_shape.entry(s).or_insert_with(|| b.clone()),
                    &b,
                    "not complete: {net:?}"
                );
            }
        }
        assert_eq!(by_brute.len(), by_shape.len());
        eprintln!(
            "full-shape oracle: {nets} nets, {} isomorphism classes, partitions agree",
            by_brute.len()
        );
    }
}
