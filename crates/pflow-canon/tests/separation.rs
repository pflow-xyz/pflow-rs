//! (b) Separation: pairs of nets that colour refinement (1-WL) cannot tell
//! apart, yet are not isomorphic, get different `shape_cid`s. Each pair is
//! first checked to be 1-WL-equivalent here, by refining the disjoint union,
//! so the test is about the search, not about refinement.

use std::collections::{BTreeMap, HashMap};

use pflow_canon::{ArcDir, Node, ShapeNet};

/// A graph as a net: a place per vertex, a transition per edge, and an input
/// arc from each end's place. Two such nets are isomorphic iff the graphs
/// are (the net is the graph's subdivision, places and transitions told
/// apart).
fn graph_net(n: usize, edges: &[(usize, usize)]) -> ShapeNet {
    let mut net = ShapeNet::new();
    for _ in 0..n {
        net.add_place(vec![], vec![]);
    }
    for &(u, v) in edges {
        let t = net.add_transition(0, None);
        net.add_arc(u, t, ArcDir::PlaceToTransition, false, vec![1.0]);
        net.add_arc(v, t, ArcDir::PlaceToTransition, false, vec![1.0]);
    }
    net
}

/// The Lean `cycleNet n` / `twoTriangles` construction: transition i moves a
/// token from place i to place next(i).
fn cycle_net(next: impl Fn(usize) -> usize, n: usize) -> ShapeNet {
    let mut net = ShapeNet::new();
    for _ in 0..n {
        net.add_place(vec![], vec![]);
    }
    for i in 0..n {
        let t = net.add_transition(0, None);
        net.add_arc(i, t, ArcDir::PlaceToTransition, false, vec![1.0]);
        net.add_arc(next(i), t, ArcDir::TransitionToPlace, false, vec![1.0]);
    }
    net
}

/// Colour refinement on the disjoint union of `a` and `b`; true when the two
/// halves end with the same multiset of colours (1-WL cannot separate them).
fn wl_equivalent(a: &ShapeNet, b: &ShapeNet) -> bool {
    // vertices: (net, kind, index); colours start from kind + label.
    let mut verts: Vec<(usize, usize, usize)> = Vec::new();
    let mut colour: Vec<String> = Vec::new();
    let mut adj: Vec<Vec<(usize, String)>> = Vec::new();
    for (k, net) in [a, b].into_iter().enumerate() {
        let base = verts.len();
        let np = net.places.len();
        for (i, p) in net.places.iter().enumerate() {
            verts.push((k, 0, i));
            colour.push(format!("P{:?}{:?}", p.initial, p.capacity));
        }
        for (i, t) in net.transitions.iter().enumerate() {
            verts.push((k, 1, i));
            colour.push(format!("T{:?}", t.guard));
        }
        adj.resize(verts.len(), Vec::new());
        let vx = |n: Node| match n {
            Node::Place(p) => base + p,
            Node::Transition(t) => base + np + t,
        };
        let mut pairs: BTreeMap<(usize, usize), Vec<String>> = BTreeMap::new();
        for arc in &net.arcs {
            pairs
                .entry((vx(arc.source), vx(arc.target)))
                .or_default()
                .push(format!("{}{:?}", arc.inhibit, arc.weight));
        }
        for ((u, v), mut l) in pairs {
            l.sort();
            let l = l.join(",");
            adj[u].push((v, format!("out{l}")));
            adj[v].push((u, format!("in{l}")));
        }
    }
    let classes = |c: &[String]| c.iter().collect::<std::collections::BTreeSet<_>>().len();
    loop {
        let before = classes(&colour);
        let next: Vec<String> = (0..verts.len())
            .map(|v| {
                let mut s: Vec<String> = adj[v]
                    .iter()
                    .map(|(u, l)| format!("{}|{}", colour[*u], l))
                    .collect();
                s.sort();
                format!("{}[{}]", colour[v], s.join(";"))
            })
            .collect();
        // Compress to ranks so colours stay short.
        let mut sorted = next.clone();
        sorted.sort();
        sorted.dedup();
        let rank: HashMap<&String, usize> =
            sorted.iter().enumerate().map(|(i, s)| (s, i)).collect();
        colour = next.iter().map(|s| rank[s].to_string()).collect();
        if classes(&colour) == before {
            break;
        }
    }
    let hist = |k: usize| {
        let mut h: Vec<&String> = verts
            .iter()
            .zip(&colour)
            .filter(|(v, _)| v.0 == k)
            .map(|(_, c)| c)
            .collect();
        h.sort();
        h.into_iter().cloned().collect::<Vec<_>>()
    };
    hist(0) == hist(1)
}

fn assert_separated(name: &str, a: &ShapeNet, b: &ShapeNet) {
    assert!(
        wl_equivalent(a, b),
        "{name}: expected a 1-WL-equivalent pair"
    );
    let (ca, cb) = (a.canonical(), b.canonical());
    assert_ne!(
        ca.shape_cid, cb.shape_cid,
        "{name}: non-isomorphic nets share a shape_cid"
    );
    // And each is stable under a renumbering of its own vertices.
    assert_eq!(
        renumbered(a).canonical().shape_cid,
        ca.shape_cid,
        "{name}: a renumbered"
    );
    assert_eq!(
        renumbered(b).canonical().shape_cid,
        cb.shape_cid,
        "{name}: b renumbered"
    );
}

/// The same net with places and transitions numbered backwards.
fn renumbered(net: &ShapeNet) -> ShapeNet {
    let (np, nt) = (net.places.len(), net.transitions.len());
    let mut out = ShapeNet::new();
    for p in net.places.iter().rev() {
        out.add_place(p.initial.clone(), p.capacity.clone());
    }
    for t in net.transitions.iter().rev() {
        out.add_transition(t.role, t.guard.clone());
    }
    let flip = |n: Node| match n {
        Node::Place(p) => Node::Place(np - 1 - p),
        Node::Transition(t) => Node::Transition(nt - 1 - t),
    };
    for a in net.arcs.iter().rev() {
        out.add_arc_between(flip(a.source), flip(a.target), a.inhibit, a.weight.clone());
    }
    for &(t, k, p) in &net.guard_refs {
        out.guard_refs.push((nt - 1 - t, k, np - 1 - p));
    }
    out
}

#[test]
fn six_cycle_vs_two_triangles() {
    // The Lean `wl_not_complete` instance, exactly.
    let c6 = cycle_net(|i| (i + 1) % 6, 6);
    let tt = cycle_net(|i| 3 * (i / 3) + (i + 1) % 3, 6);
    assert_separated("C6 / 2xC3 (Lean wl_not_complete)", &c6, &tt);
}

#[test]
fn undirected_c6_vs_two_triangles() {
    let c6 = graph_net(6, &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0)]);
    let tt = graph_net(6, &[(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3)]);
    assert_separated("undirected C6 / 2xC3", &c6, &tt);
}

#[test]
fn cube_vs_wagner_graph() {
    // Two 3-regular graphs on 8 vertices: Q3 is bipartite, the Möbius
    // ladder M8 (Wagner graph) is not.
    let cube: Vec<(usize, usize)> = (0..8usize)
        .flat_map(|v| (0..3).map(move |b| (v, v ^ (1 << b))))
        .filter(|(u, v)| u < v)
        .collect();
    let wagner: Vec<(usize, usize)> = (0..8)
        .map(|i| (i, (i + 1) % 8))
        .chain((0..4).map(|i| (i, i + 4)))
        .collect();
    assert_separated("Q3 / Wagner", &graph_net(8, &cube), &graph_net(8, &wagner));
}

#[test]
fn rook_vs_shrikhande() {
    // Both strongly regular srg(16,6,2,2): even 2-WL cannot tell them apart.
    let idx = |i: usize, j: usize| 4 * (i % 4) + (j % 4);
    let mut rook = Vec::new();
    let mut shrikhande = Vec::new();
    for i in 0..4 {
        for j in 0..4 {
            for k in 0..4 {
                for l in 0..4 {
                    let (a, b) = (idx(i, j), idx(k, l));
                    if a >= b {
                        continue;
                    }
                    if (i == k) != (j == l) {
                        rook.push((a, b));
                    }
                    let (di, dj) = ((k + 4 - i) % 4, (l + 4 - j) % 4);
                    if matches!(
                        (di, dj),
                        (0, 1) | (0, 3) | (1, 0) | (3, 0) | (1, 1) | (3, 3)
                    ) {
                        shrikhande.push((a, b));
                    }
                }
            }
        }
    }
    assert_eq!(rook.len(), 48);
    assert_eq!(shrikhande.len(), 48);
    assert_separated(
        "4x4 rook / Shrikhande",
        &graph_net(16, &rook),
        &graph_net(16, &shrikhande),
    );
}

/// Cai–Fürer–Immerman graphs over a 3-regular base graph: one gadget per
/// base vertex, untwisted or with one edge twisted. The two are not
/// isomorphic, and since both are 3-regular, colour refinement sees nothing.
fn cfi(base_n: usize, base_edges: &[(usize, usize)], twist: bool) -> Vec<(usize, usize)> {
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); base_n];
    for (e, &(u, v)) in base_edges.iter().enumerate() {
        incident[u].push(e);
        incident[v].push(e);
    }
    let mut next = 0usize;
    let mut fresh = || {
        next += 1;
        next - 1
    };
    // a[(v, e, bit)] = vertex
    let mut a: HashMap<(usize, usize, usize), usize> = HashMap::new();
    let mut edges = Vec::new();
    for v in 0..base_n {
        let inc = &incident[v];
        assert_eq!(inc.len(), 3, "the base graph is 3-regular");
        for &e in inc {
            for bit in 0..2 {
                a.insert((v, e, bit), fresh());
            }
        }
        for mask in 0..8u32 {
            if mask.count_ones() % 2 == 0 {
                let m = fresh();
                for (i, &e) in inc.iter().enumerate() {
                    let bit = ((mask >> i) & 1) as usize;
                    edges.push((m, a[&(v, e, bit)]));
                }
            }
        }
    }
    for (e, &(u, v)) in base_edges.iter().enumerate() {
        for bit in 0..2 {
            let other = if twist && e == 0 { 1 - bit } else { bit };
            edges.push((a[&(u, e, bit)], a[&(v, e, other)]));
        }
    }
    edges
}

#[test]
fn cfi_over_k4() {
    let k4 = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let n = 4 * (6 + 4);
    let even = graph_net(n, &cfi(4, &k4, false));
    let odd = graph_net(n, &cfi(4, &k4, true));
    assert_separated("CFI(K4) untwisted / twisted", &even, &odd);
}

#[test]
fn cfi_over_k33() {
    let k33: Vec<(usize, usize)> = (0..3).flat_map(|i| (3..6).map(move |j| (i, j))).collect();
    let n = 6 * (6 + 4);
    let even = graph_net(n, &cfi(6, &k33, false));
    let odd = graph_net(n, &cfi(6, &k33, true));
    assert_separated("CFI(K3,3) untwisted / twisted", &even, &odd);
}

#[test]
fn cfi_twist_position_does_not_matter() {
    // Twisting any one edge gives the same (odd) class.
    let k4 = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let n = 4 * (6 + 4);
    let odd0 = graph_net(n, &cfi(4, &k4, true));
    let rotated: Vec<(usize, usize)> = k4.iter().cycle().skip(3).take(6).copied().collect();
    let odd3 = graph_net(n, &cfi(4, &rotated, true));
    assert_eq!(odd0.canonical().shape_cid, odd3.canonical().shape_cid);
}

#[test]
fn arc_kinds_are_told_apart() {
    // One arc, every combination of direction and inhibitor: four shapes.
    let mut cids = std::collections::BTreeSet::new();
    for dir in [ArcDir::PlaceToTransition, ArcDir::TransitionToPlace] {
        for inhibit in [false, true] {
            let mut net = ShapeNet::new();
            let p = net.add_place(vec![], vec![]);
            let t = net.add_transition(0, None);
            net.add_arc(p, t, dir, inhibit, vec![1.0]);
            cids.insert(net.canonical().shape_cid);
        }
    }
    assert_eq!(cids.len(), 4);
}
