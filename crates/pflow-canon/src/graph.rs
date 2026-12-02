//! The net as a vertex- and edge-labelled graph, for the canonical labelling.
//!
//! Vertices are the places, then the transitions, then one vertex per role
//! class. A directed edge `u → v` stands for everything that runs from `u`
//! to `v`: the arcs from `u` to `v` and, from a place to a transition, the
//! guard's references to that place, labelled with the sorted multiset of
//! them; a role vertex has an edge to each transition of that role. Labels
//! are replaced by their rank among the net's distinct labels, sorted by
//! (kind, label text): ranks only compare labels within one net, and the
//! canonical form writes the labels themselves, not ranks.

use std::collections::{BTreeMap, BTreeSet};

use crate::encode::{json_string, num_vec};
use crate::net::{Node, ShapeNet};

pub(crate) const KIND_PLACE: u8 = 0;
pub(crate) const KIND_TRANSITION: u8 = 1;
pub(crate) const KIND_ROLE: u8 = 2;

/// An edge from this vertex.
pub(crate) const OUT: u8 = 0;
/// An edge into this vertex.
pub(crate) const IN: u8 = 1;
/// An edge from this vertex to itself.
pub(crate) const LOOP: u8 = 2;

pub(crate) struct Graph {
    pub n: usize,
    /// Rank of each vertex's (kind, label); kinds sort first, so places come
    /// before transitions, transitions before roles, in every ordered
    /// partition.
    pub vlabel: Vec<u32>,
    /// `(neighbour, edge label rank, direction)`, sorted; direction is
    /// [`OUT`], [`IN`] or [`LOOP`].
    pub adj: Vec<Vec<(u32, u32, u8)>>,
}

impl Graph {
    pub fn of(net: &ShapeNet) -> Graph {
        let np = net.places.len();
        let nt = net.transitions.len();
        let roles: BTreeSet<usize> = net.transitions.iter().map(|t| t.role).collect();
        let role_vertex: BTreeMap<usize, usize> = roles
            .iter()
            .enumerate()
            .map(|(i, &r)| (r, np + nt + i))
            .collect();
        let n = np + nt + roles.len();

        let mut vkeys: Vec<(u8, String)> = Vec::with_capacity(n);
        for p in &net.places {
            vkeys.push((
                KIND_PLACE,
                format!("[{},{}]", num_vec(&p.initial), num_vec(&p.capacity)),
            ));
        }
        for t in &net.transitions {
            vkeys.push((
                KIND_TRANSITION,
                t.guard
                    .as_deref()
                    .map(json_string)
                    .unwrap_or_else(|| "null".into()),
            ));
        }
        for _ in &roles {
            vkeys.push((KIND_ROLE, String::new()));
        }
        let vlabel = ranks(&vkeys);

        let vertex = |x: Node| match x {
            Node::Place(p) => p,
            Node::Transition(t) => np + t,
        };
        // Ordered pairs: the multiset of what runs from one to the other.
        let mut pairs: BTreeMap<(usize, usize), Vec<String>> = BTreeMap::new();
        for a in &net.arcs {
            pairs
                .entry((vertex(a.source), vertex(a.target)))
                .or_default()
                .push(format!("[0,{},{}]", a.inhibit as u8, num_vec(&a.weight)));
        }
        for &(t, k, p) in &net.guard_refs {
            pairs
                .entry((p, np + t))
                .or_default()
                .push(format!("[1,{k}]"));
        }
        let mut edges: Vec<(usize, usize, String)> = Vec::new();
        for ((u, v), mut entries) in pairs {
            entries.sort();
            edges.push((u, v, entries.join(",")));
        }
        for (t, tr) in net.transitions.iter().enumerate() {
            edges.push((role_vertex[&tr.role], np + t, "role".into()));
        }
        let elabel = ranks(&edges.iter().map(|e| e.2.clone()).collect::<Vec<_>>());

        let mut adj: Vec<Vec<(u32, u32, u8)>> = vec![Vec::new(); n];
        for ((u, v, _), l) in edges.iter().zip(elabel) {
            if u == v {
                adj[*u].push((*u as u32, l, LOOP));
            } else {
                adj[*u].push((*v as u32, l, OUT));
                adj[*v].push((*u as u32, l, IN));
            }
        }
        for a in adj.iter_mut() {
            a.sort_unstable();
        }
        Graph { n, vlabel, adj }
    }
}

/// Each key's rank among the distinct keys, sorted.
fn ranks<K: Ord + Clone>(keys: &[K]) -> Vec<u32> {
    let distinct: BTreeSet<&K> = keys.iter().collect();
    let index: BTreeMap<&K, u32> = distinct
        .into_iter()
        .enumerate()
        .map(|(i, k)| (k, i as u32))
        .collect();
    keys.iter().map(|k| index[k]).collect()
}
