//! Canonical labelling by individualisation-refinement (McKay–Piperno 2014,
//! the nauty/Traces scheme), written for this crate.
//!
//! * **Refinement.** An ordered partition of the vertices is refined to an
//!   equitable one: a cell is split by each vertex's sorted multiset of
//!   (neighbour's cell, edge label, edge direction), sub-cells in sorted order of that
//!   signature, in place. This is colour refinement (1-WL), the Lean
//!   `FNet.wl` invariant, and it is *invariant*: refining `γ(G), γ(π)` gives
//!   `γ` of refining `G, π`, because it reads only cells and labels.
//! * **Individualisation.** While the partition is not discrete, take the
//!   first smallest non-singleton cell (the target cell) and, for each vertex
//!   in it, split it off as a singleton in front of its cell and refine
//!   again: the children of a node of the search tree.
//! * **Leaves.** A discrete partition is an ordering of the vertices. Its
//!   certificate is the labelled edge list under that ordering. The
//!   canonical ordering is a leaf with the least certificate.
//!
//! Every leaf of the tree of `γ(G)` is `γ` of a leaf of the tree of `G` with
//! the same certificate, so the least certificate, and the graph written in
//! its ordering, is the same for isomorphic graphs (soundness). Two graphs
//! with the same least certificate are isomorphic, the leaf orderings giving
//! the isomorphism (completeness). Refinement alone would not do
//! (`wl_not_complete` in the Lean); the search over individualisations is
//! what makes the labelling complete.
//!
//! Pruning, both sound (they skip only subtrees whose certificates have all
//! been seen):
//!
//! * two leaves with equal certificates give an automorphism `γ`; `γ` maps
//!   the earlier leaf's path to the later one, so it fixes the nodes the two
//!   paths share and maps the earlier child at the node where they part to
//!   the later child. The later child's subtree is the image of one already
//!   explored: abandon it and go back to that node (nauty's jump back on
//!   finding an automorphism, for the first and for the best leaf);
//! * at a node, a child in the same orbit as an explored child under the
//!   automorphisms found so far that fix the node's path pointwise is
//!   skipped (orbit pruning with a subgroup of the stabiliser, which is
//!   sound for any subgroup).
//!
//! The search is iterative (an explicit stack), so its depth is not bounded
//! by the call stack, which matters in the browser.

use std::cmp::Ordering;

use crate::graph::{Graph, IN};

#[derive(Clone)]
struct Part {
    /// Vertices, cell by cell.
    order: Vec<u32>,
    /// The cell of each vertex, named by the position its cell starts at.
    cell: Vec<u32>,
    ncells: usize,
}

impl Part {
    fn initial(g: &Graph) -> Part {
        let mut order: Vec<u32> = (0..g.n as u32).collect();
        order.sort_by_key(|&v| (g.vlabel[v as usize], v));
        let mut cell = vec![0u32; g.n];
        let mut ncells = 0;
        let mut start = 0u32;
        for i in 0..g.n {
            let v = order[i] as usize;
            if i == 0 || g.vlabel[order[i - 1] as usize] != g.vlabel[v] {
                start = i as u32;
                ncells += 1;
            }
            cell[v] = start;
        }
        Part {
            order,
            cell,
            ncells,
        }
    }

    fn discrete(&self) -> bool {
        self.ncells == self.order.len()
    }

    fn cell_end(&self, start: usize) -> usize {
        let c = self.cell[self.order[start] as usize];
        let mut e = start + 1;
        while e < self.order.len() && self.cell[self.order[e] as usize] == c {
            e += 1;
        }
        e
    }

    /// Refine to an equitable partition.
    fn refine(&mut self, g: &Graph) {
        let n = g.n;
        let mut sig: Vec<Vec<(u32, u32, u8)>> = vec![Vec::new(); n];
        loop {
            // Only vertices in non-singleton cells can split.
            let mut any = false;
            let mut i = 0;
            while i < n {
                let e = self.cell_end(i);
                if e - i > 1 {
                    any = true;
                    for &v in &self.order[i..e] {
                        let s = &mut sig[v as usize];
                        s.clear();
                        s.extend(
                            g.adj[v as usize]
                                .iter()
                                .map(|&(u, l, d)| (self.cell[u as usize], l, d)),
                        );
                        s.sort_unstable();
                    }
                }
                i = e;
            }
            if !any {
                return;
            }
            let before = self.ncells;
            let mut i = 0;
            while i < n {
                let e = self.cell_end(i);
                if e - i > 1 {
                    let slice = &mut self.order[i..e];
                    slice.sort_by(|&a, &b| sig[a as usize].cmp(&sig[b as usize]).then(a.cmp(&b)));
                    let mut start = i;
                    for j in i..e {
                        let v = self.order[j] as usize;
                        if j > i && sig[self.order[j - 1] as usize] != sig[v] {
                            start = j;
                            self.ncells += 1;
                        }
                        self.cell[v] = start as u32;
                    }
                }
                i = e;
            }
            if self.ncells == before {
                return;
            }
        }
    }

    /// Split `v` off its cell, in front.
    fn individualize(&mut self, v: u32) {
        let s = self.cell[v as usize] as usize;
        let e = self.cell_end(s);
        if e - s == 1 {
            return;
        }
        let at = (s..e)
            .find(|&i| self.order[i] == v)
            .expect("v is in its cell");
        self.order.swap(s, at);
        for i in s + 1..e {
            self.cell[self.order[i] as usize] = (s + 1) as u32;
        }
        self.cell[v as usize] = s as u32;
        self.ncells += 1;
    }

    /// The first smallest non-singleton cell's vertices, by vertex number.
    fn target(&self) -> Vec<u32> {
        let mut best: Option<(usize, usize)> = None;
        let mut i = 0;
        while i < self.order.len() {
            let e = self.cell_end(i);
            let size = e - i;
            if size > 1 && best.is_none_or(|(_, s)| size < s) {
                best = Some((i, size));
            }
            i = e;
        }
        let (s, size) = best.expect("a non-discrete partition has a non-singleton cell");
        let mut c = self.order[s..s + size].to_vec();
        c.sort_unstable();
        c
    }
}

/// The labelled directed edges under a vertex ordering, as a flat list
/// `i, j, label` (an edge from position `i` to position `j`), sorted.
fn certificate(g: &Graph, order: &[u32]) -> Vec<u32> {
    let mut pos = vec![0u32; g.n];
    for (i, &v) in order.iter().enumerate() {
        pos[v as usize] = i as u32;
    }
    let mut edges: Vec<(u32, u32, u32)> = Vec::new();
    for (i, &v) in order.iter().enumerate() {
        for &(u, l, d) in &g.adj[v as usize] {
            if d != IN {
                edges.push((i as u32, pos[u as usize], l));
            }
        }
    }
    edges.sort_unstable();
    let mut out = Vec::with_capacity(edges.len() * 3);
    for (i, j, l) in edges {
        out.extend_from_slice(&[i, j, l]);
    }
    out
}

#[derive(Clone)]
struct Leaf {
    path: Vec<u32>,
    order: Vec<u32>,
    cert: Vec<u32>,
}

struct Frame {
    part: Part,
    cands: Vec<u32>,
    next: usize,
    explored: Vec<u32>,
    /// Orbits under the generators that fix this node's path, and how many
    /// generators they were computed from.
    orbits: Option<(usize, Vec<u32>)>,
}

impl Frame {
    fn new(part: Part) -> Frame {
        let cands = part.target();
        Frame {
            part,
            cands,
            next: 0,
            explored: Vec::new(),
            orbits: None,
        }
    }
}

fn find(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        let p = parent[x as usize];
        parent[x as usize] = parent[p as usize];
        x = p;
    }
    x
}

fn orbits(n: usize, gens: &[Vec<u32>], path: &[u32]) -> Vec<u32> {
    let mut parent: Vec<u32> = (0..n as u32).collect();
    for g in gens {
        if path.iter().all(|&v| g[v as usize] == v) {
            for v in 0..n as u32 {
                let (a, b) = (find(&mut parent, v), find(&mut parent, g[v as usize]));
                if a != b {
                    parent[a.max(b) as usize] = a.min(b);
                }
            }
        }
    }
    for v in 0..n as u32 {
        let r = find(&mut parent, v);
        parent[v as usize] = r;
    }
    parent
}

fn common_prefix(a: &[u32], b: &[u32]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// The automorphism taking leaf ordering `from` to leaf ordering `to`.
fn perm(from: &[u32], to: &[u32]) -> Vec<u32> {
    let mut g = vec![0u32; from.len()];
    for (&a, &b) in from.iter().zip(to) {
        g[a as usize] = b;
    }
    g
}

/// Statistics of one canonical labelling, for tests and benchmarks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchStats {
    pub vertices: usize,
    pub leaves: usize,
    pub nodes: usize,
    pub generators: usize,
}

/// The canonical ordering of `g`'s vertices.
pub(crate) fn canonical_order(g: &Graph) -> (Vec<u32>, SearchStats) {
    let mut stats = SearchStats {
        vertices: g.n,
        ..Default::default()
    };
    let mut root = Part::initial(g);
    root.refine(g);
    stats.nodes = 1;
    if root.discrete() {
        stats.leaves = 1;
        return (root.order, stats);
    }
    let mut stack = vec![Frame::new(root)];
    let mut path: Vec<u32> = Vec::new();
    let mut first: Option<Leaf> = None;
    let mut best: Option<Leaf> = None;
    let mut gens: Vec<Vec<u32>> = Vec::new();

    while !stack.is_empty() {
        let depth = stack.len() - 1;
        let chosen = {
            let f = stack.last_mut().expect("non-empty");
            let mut chosen = None;
            while f.next < f.cands.len() {
                let w = f.cands[f.next];
                f.next += 1;
                if !f.explored.is_empty() && !gens.is_empty() {
                    let stale = f.orbits.as_ref().is_none_or(|(k, _)| *k != gens.len());
                    if stale {
                        f.orbits = Some((gens.len(), orbits(g.n, &gens, &path[..depth])));
                    }
                    let orb = &f.orbits.as_ref().expect("computed").1;
                    if f.explored
                        .iter()
                        .any(|&x| orb[x as usize] == orb[w as usize])
                    {
                        continue;
                    }
                }
                f.explored.push(w);
                chosen = Some(w);
                break;
            }
            chosen
        };
        let Some(w) = chosen else {
            stack.pop();
            path.pop();
            continue;
        };

        let mut child = stack.last().expect("non-empty").part.clone();
        child.individualize(w);
        child.refine(g);
        stats.nodes += 1;
        path.push(w);
        if !child.discrete() {
            stack.push(Frame::new(child));
            continue;
        }

        stats.leaves += 1;
        let leaf = Leaf {
            path: path.clone(),
            cert: certificate(g, &child.order),
            order: child.order,
        };
        path.pop();
        let Some(fst) = first.as_ref() else {
            first = Some(leaf.clone());
            best = Some(leaf);
            continue;
        };
        let jump_to = if leaf.cert == fst.cert {
            gens.push(perm(&fst.order, &leaf.order));
            Some(common_prefix(&leaf.path, &fst.path))
        } else {
            let b = best.as_ref().expect("set with first");
            match leaf.cert.cmp(&b.cert) {
                Ordering::Less => {
                    best = Some(leaf);
                    None
                }
                Ordering::Equal => {
                    gens.push(perm(&b.order, &leaf.order));
                    Some(common_prefix(&leaf.path, &b.path))
                }
                Ordering::Greater => None,
            }
        };
        if let Some(c) = jump_to {
            stack.truncate(c + 1);
            path.truncate(c);
        }
    }
    stats.generators = gens.len();
    (best.expect("a non-discrete root has a leaf").order, stats)
}
