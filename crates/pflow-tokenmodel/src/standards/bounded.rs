//! Bounded reachability of a token model, and the traces cut from it.
//!
//! The net is the oracle: [`explore`] builds its reachability graph from
//! the genesis marking under explicit bounds, level by level. At every state
//! it asks the firing rule (`pflow_tokenmodel::firing`, the one every
//! backend is judged by) what each transaction a [`Domain`] offers comes to:
//! a next marking, or the refusal. A valid transaction leads to a state; a
//! refused one leaves the state alone. Nothing is drawn at random except
//! which combinations to try when a domain offers more than `cap` of them,
//! and that draw is seeded by its inputs.
//!
//! The graph is exhaustive when it fits the bounds (`Graph::complete`) and a
//! *beam* otherwise: each level keeps the `beam` richest new states, and
//! `complete` says it did not keep them all. Either way every kept state's
//! every offered transaction was evaluated.
//!
//! [`select`] then cuts a set of traces (paths from genesis, each step a
//! transaction and what the net says it does) that together cover what a
//! backend can get wrong: every transition fired validly, every way each
//! transition is refused, and each of those at the edges of the domain (the
//! zero address, an account against itself, the integers `0`, `1`,
//! `i64::MAX - 1`, `i64::MAX`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::Value;

use super::enumerate::{enumerate, Domain};
use super::walk::ZERO;
use crate::firing::{propose_firing, Bindings, Marking, Native, Net};

/// What the net says one transaction comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The marking after it.
    Valid(Marking),
    /// The violation kind, where, and the standard's custom error.
    Refused { kind: String, at: String, error: String },
}

impl Outcome {
    /// `valid`, or `kind@at#error`.
    pub fn label(&self) -> String {
        match self {
            Outcome::Valid(_) => "valid".into(),
            Outcome::Refused { kind, at, error } => format!("{kind}@{at}#{error}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Edge {
    pub action: String,
    pub bindings: Bindings,
    pub outcome: Outcome,
    /// The "not a call" classes a backend may skip it for (a refusal only:
    /// a valid edge a backend cannot send is left out of the graph).
    pub classes: Vec<String>,
    /// The node a valid edge leads to, when the bounds kept it.
    pub to: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub marking: Marking,
    pub depth: usize,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    /// Levels of valid transactions from genesis.
    pub depth: usize,
    /// New states kept per level.
    pub beam: usize,
    /// Raw combinations tried per action per state.
    pub cap: usize,
}

#[derive(Debug, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    /// Every state reachable within `depth` was kept.
    pub complete: bool,
    /// Valid transactions left out because a backend cannot send them.
    pub excluded: usize,
}

impl Graph {
    pub fn edge_count(&self) -> usize {
        self.nodes.iter().map(|n| n.edges.len()).sum()
    }
    pub fn valid_count(&self) -> usize {
        self.nodes
            .iter()
            .flat_map(|n| &n.edges)
            .filter(|e| matches!(e.outcome, Outcome::Valid(_)))
            .count()
    }
}

fn key(m: &Marking) -> String {
    serde_json::to_string(m).unwrap()
}

/// How much a state holds: numbers at the edge of int64, places in use,
/// then entries.
fn richness(m: &Marking) -> (usize, usize, usize) {
    fn edges(v: &Value) -> usize {
        match v {
            Value::Object(o) => o.values().map(edges).sum(),
            Value::Number(n) => usize::from(n.as_i64().is_some_and(|i| i >= i64::MAX - 3)),
            _ => 0,
        }
    }
    fn leaves(v: &Value) -> usize {
        match v {
            Value::Object(o) => o.values().map(leaves).sum(),
            Value::Number(n) => usize::from(n.as_i64() != Some(0)),
            Value::Null => 0,
            _ => 1,
        }
    }
    let used = m.values().filter(|v| leaves(v) > 0).count();
    (m.values().map(edges).sum(), used, m.values().map(leaves).sum())
}

/// The graph of `net` from `genesis` under `bounds` over `dom`. `classify`
/// names the "not a call" classes of a transaction.
pub fn explore(
    net: &Net,
    genesis: &Marking,
    dom: &Domain,
    bounds: Bounds,
    classify: &dyn Fn(&str, &Bindings, &Marking, &Outcome) -> Vec<String>,
) -> Graph {
    let s = &net.schema;
    let mut g = Graph { complete: true, ..Default::default() };
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    index.insert(key(genesis), 0);
    g.nodes.push(Node { marking: genesis.clone(), depth: 0, edges: Vec::new() });
    let mut level = vec![0usize];
    for depth in 0..=bounds.depth {
        let mut found: BTreeMap<String, Marking> = BTreeMap::new();
        for &ni in &level {
            let m = g.nodes[ni].marking.clone();
            let mut edges = Vec::new();
            for a in &s.actions {
                for b in enumerate(s, &m, &a.id, dom, bounds.cap) {
                    let outcome = match propose_firing(net, &m, &a.id, &b, &Native) {
                        Ok(out) => Outcome::Valid(out),
                        Err(v) => Outcome::Refused { kind: v.kind.as_str().into(), at: v.at, error: v.error },
                    };
                    let classes = classify(&a.id, &b, &m, &outcome);
                    if matches!(outcome, Outcome::Valid(_)) && !classes.is_empty() {
                        g.excluded += 1;
                        continue;
                    }
                    if let Outcome::Valid(next) = &outcome {
                        if depth < bounds.depth && !index.contains_key(&key(next)) {
                            found.entry(key(next)).or_insert_with(|| next.clone());
                        }
                    }
                    edges.push(Edge { action: a.id.clone(), bindings: b, outcome, classes, to: None });
                }
            }
            g.nodes[ni].edges = edges;
        }
        if depth == bounds.depth {
            break;
        }
        let mut fresh: Vec<(String, Marking)> = found.into_iter().collect();
        fresh.sort_by(|a, b| richness(&b.1).cmp(&richness(&a.1)).then_with(|| a.0.cmp(&b.0)));
        if fresh.len() > bounds.beam {
            g.complete = false;
            fresh.truncate(bounds.beam);
        }
        level = Vec::new();
        for (k, m) in fresh {
            index.insert(k, g.nodes.len());
            level.push(g.nodes.len());
            g.nodes.push(Node { marking: m, depth: depth + 1, edges: Vec::new() });
        }
        if level.is_empty() {
            break;
        }
    }
    for ni in 0..g.nodes.len() {
        for ei in 0..g.nodes[ni].edges.len() {
            if let Outcome::Valid(m) = &g.nodes[ni].edges[ei].outcome {
                g.nodes[ni].edges[ei].to = index.get(&key(m)).copied();
            }
        }
    }
    g
}

/// The coverage keys one edge counts toward, with their weights: the
/// action and outcome (heavy), then that with each edge-of-domain flag.
fn keys(e: &Edge) -> Vec<(String, u32)> {
    let primary = format!("{}|{}", e.action, e.outcome.label());
    let mut flags: BTreeSet<&str> = BTreeSet::new();
    let mut addrs: Vec<&str> = Vec::new();
    for v in e.bindings.values() {
        match v {
            Value::String(s) if s.len() == 42 && s.starts_with("0x") => {
                if s == ZERO {
                    flags.insert("zero-address");
                }
                addrs.push(s);
            }
            Value::Number(n) => match n.as_i64() {
                Some(0) => {
                    flags.insert("int-0");
                }
                Some(1) => {
                    flags.insert("int-1");
                }
                Some(i) if i == i64::MAX - 1 => {
                    flags.insert("int-max-1");
                }
                Some(i64::MAX) => {
                    flags.insert("int-max");
                }
                _ => {}
            },
            _ => {}
        }
    }
    if addrs.iter().enumerate().any(|(i, a)| addrs[i + 1..].contains(a)) {
        flags.insert("same-account");
    }
    // What a backend may have to skip counts last: the same action and
    // outcome from a caller it can send is worth more.
    if !e.classes.is_empty() {
        return vec![(format!("{primary}|not-a-call"), 1)];
    }
    // An account against itself, or the zero address, together with each
    // integer edge: a self-transfer of zero moves nothing and shows no fault.
    let mut cross: Vec<String> = Vec::new();
    for a in ["zero-address", "same-account"] {
        for i in ["int-0", "int-1", "int-max-1", "int-max"] {
            if flags.contains(a) && flags.contains(i) {
                cross.push(format!("{a}&{i}"));
            }
        }
    }
    let mut out = vec![(primary.clone(), 1000)];
    out.extend(flags.into_iter().map(|f| (format!("{primary}|{f}"), 1)));
    out.extend(cross.into_iter().map(|f| (format!("{primary}|{f}"), 1)));
    out
}

/// One step of a trace: a node and one of its edges.
pub type StepRef = (usize, usize);

fn gain(e: &Edge, covered: &BTreeSet<String>) -> u32 {
    keys(e).into_iter().filter(|(k, _)| !covered.contains(k)).map(|(_, w)| w).sum()
}

/// Cuts traces from `g` until `budget` steps are spent or every key is
/// covered: each trace starts at genesis and, at each state it reaches,
/// takes the refusals that cover something new (a refusal leaves the state
/// alone), then the valid step that covers the most, or walks toward the
/// nearest state with something left to cover. A trace is at most `maxlen`
/// steps. Every action and outcome is covered first; the keys at the edges of
/// the domain take what budget is left.
pub fn select(g: &Graph, budget: usize, maxlen: usize) -> Selection {
    let offered: BTreeSet<String> = g.nodes.iter().flat_map(|n| &n.edges).flat_map(keys).map(|(k, _)| k).collect();
    let mut covered: BTreeSet<String> = BTreeSet::new();
    let mut traces: Vec<Vec<StepRef>> = Vec::new();
    let mut spent = 0usize;
    let mut min = PRIMARY;
    let take = |covered: &mut BTreeSet<String>, e: &Edge| {
        for (k, _) in keys(e) {
            covered.insert(k);
        }
    };
    loop {
        if spent >= budget {
            break;
        }
        let mut trace: Vec<StepRef> = Vec::new();
        let mut cur = 0usize;
        loop {
            if trace.len() >= maxlen || spent + trace.len() >= budget {
                break;
            }
            // Refusals that cover something new, best first.
            loop {
                let best = g.nodes[cur]
                    .edges
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| matches!(e.outcome, Outcome::Refused { .. }))
                    .map(|(i, e)| (gain(e, &covered), i))
                    .filter(|(gn, _)| *gn >= min)
                    .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
                match best {
                    Some((_, i)) if trace.len() < maxlen && spent + trace.len() < budget => {
                        take(&mut covered, &g.nodes[cur].edges[i]);
                        trace.push((cur, i));
                    }
                    _ => break,
                }
            }
            if trace.len() >= maxlen || spent + trace.len() >= budget {
                break;
            }
            // The valid step that covers the most here...
            let best = g.nodes[cur]
                .edges
                .iter()
                .enumerate()
                .filter(|(_, e)| matches!(e.outcome, Outcome::Valid(_)))
                .map(|(i, e)| (gain(e, &covered), i))
                .filter(|(gn, _)| *gn >= min)
                .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
            if let Some((_, i)) = best {
                let e = &g.nodes[cur].edges[i];
                take(&mut covered, e);
                trace.push((cur, i));
                match e.to {
                    Some(t) => cur = t,
                    None => break,
                }
                continue;
            }
            // ... or the way to the nearest state with something new.
            let mut prev: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
            let mut seen: BTreeSet<usize> = BTreeSet::from([cur]);
            let mut q = VecDeque::from([cur]);
            let mut goal = None;
            while let Some(n) = q.pop_front() {
                if n != cur && g.nodes[n].edges.iter().any(|e| gain(e, &covered) >= min) {
                    goal = Some(n);
                    break;
                }
                for (i, e) in g.nodes[n].edges.iter().enumerate() {
                    if let (Outcome::Valid(_), Some(t)) = (&e.outcome, e.to) {
                        if seen.insert(t) {
                            prev.insert(t, (n, i));
                            q.push_back(t);
                        }
                    }
                }
            }
            let Some(goal) = goal else { break };
            let mut path = Vec::new();
            let mut n = goal;
            while n != cur {
                let (p, i) = prev[&n];
                path.push((p, i));
                n = p;
            }
            path.reverse();
            if trace.len() + path.len() >= maxlen || spent + trace.len() + path.len() >= budget {
                break;
            }
            for (p, i) in path {
                take(&mut covered, &g.nodes[p].edges[i]);
                trace.push((p, i));
            }
            cur = goal;
        }
        if trace.is_empty() {
            // Every action and outcome is covered: now the edges of the domain.
            if min == PRIMARY {
                min = 1;
                continue;
            }
            break;
        }
        spent += trace.len();
        traces.push(trace);
        if covered.len() == offered.len() {
            break;
        }
    }
    let primary = |k: &&String| k.matches('|').count() == 1;
    Selection {
        traces,
        keys_offered: offered.len(),
        keys_covered: covered.len(),
        outcomes_offered: offered.iter().filter(primary).count(),
        outcomes_missing: offered.iter().filter(primary).filter(|k| !covered.contains(*k)).cloned().collect(),
    }
}

/// The weight of a key for an action and outcome: a trace is cut for one of
/// these before any edge-of-domain key.
const PRIMARY: u32 = 1000;

/// What [`select`] cut.
#[derive(Debug)]
pub struct Selection {
    pub traces: Vec<Vec<StepRef>>,
    /// Keys the graph offers and the traces cover.
    pub keys_offered: usize,
    pub keys_covered: usize,
    /// The action-and-outcome keys among them, and those no trace reaches.
    pub outcomes_offered: usize,
    pub outcomes_missing: Vec<String>,
}

