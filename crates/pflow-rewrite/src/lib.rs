//! Remove read arcs and inhibitor arcs from a pflow net, so the net can go to
//! tools and backends that only know ordinary place/transition arcs, and
//! check that each rewrite keeps the behaviour. A port of go-pflow's
//! `rewrite` package: both write the same rewritten net, compared by CID,
//! and `tests/fixtures/golden.json` (a byte-for-byte copy of go-pflow's
//! `rewrite/testdata/golden.json`, pinned in `go-pflow.lock`) is the contract.
//!
//! Arc conventions are pflow.xyz's: a read arc is a transition -> place arc
//! with `inhibitTransition` (the transition needs `m(p) >= w` and leaves `p`
//! as it is); an inhibitor arc is a place -> transition arc with
//! `inhibitTransition` (the transition needs `m(p) < w`).
//!
//! - [`inhibitor_to_complement`] turns each inhibitor on a bounded place `p`
//!   into a read of a complement place `p__bar` holding `k - m(p)`.
//! - [`read_to_loop`] turns each read arc into a consume arc and a produce arc.
//! - [`rewrite`] does both; [`check_rewrite`] builds both reachability graphs
//!   and checks they match edge for edge under the projection onto the
//!   original places; [`rewrite_document`] does it all on the editor's JSON-LD.

mod check;
mod document;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use pflow_core::{PetriNet, Place};
use serde::{Deserialize, Serialize};

pub use check::{
    check_rewrite, Check, Counterexample, BISIMILAR, DEFAULT_MAX_STATES, DIFFER, INCONCLUSIVE,
};
pub use document::{document, net_from_document, rewrite_document, DocumentResult};

/// A complement place is named `<p>__bar`.
pub const COMPLEMENT_SUFFIX: &str = "__bar";
/// How far a complement place is drawn from its place.
const COMPLEMENT_OFFSET: f64 = 40.0;

pub const SOURCE_CAPACITY: &str = "capacity";
pub const SOURCE_INVARIANT: &str = "p-invariant";
pub const DROPPED_ZERO: &str = "weight 0: never blocks";
pub const DROPPED_OVER_BOUND: &str = "weight above the bound: never blocks";

/// Why a net cannot be rewritten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewriteError {
    /// An inhibitor arc on a place with no known bound: a zero test on an
    /// unbounded place cannot be expressed with ordinary arcs.
    Unbounded {
        place: String,
        transitions: Vec<String>,
    },
    /// Anything else the rewrite does not support (colours, fractions, an
    /// arc that joins no place and transition, a name clash).
    Unsupported(String),
}

impl fmt::Display for RewriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RewriteError::Unbounded { place, transitions } => write!(
                f,
                "rewrite: place {} has an inhibitor arc (to [{}]) but no bound: it has no capacity and no semi-positive P-invariant covers it, and a zero test on an unbounded place cannot be expressed with ordinary arcs",
                go_quote(place),
                transitions.join(" ")
            ),
            RewriteError::Unsupported(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for RewriteError {}

/// Go's `%q` for the plain identifiers nets use.
fn go_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

/// A rewritten net with the way back to the original and what was done.
#[derive(Debug, Clone)]
pub struct Rewritten {
    pub net: PetriNet,
    pub mapping: Mapping,
    pub report: Report,
}

/// How the rewritten net relates to the original: every original place and
/// transition keeps its id; the rewrite only adds complement places.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mapping {
    /// Each rewritten place to the original place it stands for: itself, or
    /// for a complement the place it complements.
    pub places: BTreeMap<String, String>,
    /// Each transition to itself.
    pub transitions: BTreeMap<String, String>,
    /// Each complement place: `m(c) = bound - m(of)` on every reachable marking.
    pub complements: BTreeMap<String, Complement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Complement {
    pub of: String,
    pub bound: i64,
}

/// What was rewritten.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// False when the net had no read or inhibitor arc: the result is the
    /// original, unchanged.
    pub changed: bool,
    pub read_arcs: Vec<ReadRewrite>,
    pub inhibitor_arcs: Vec<InhibitorRewrite>,
    pub bounds: Vec<Bound>,
}

/// One read arc turned into a loop; `consume`/`produce` are the transition's
/// arcs on the place afterwards (`max(pre, w)` and `post + max(pre, w) - pre`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRewrite {
    pub transition: String,
    pub place: String,
    pub weight: i64,
    pub consume: i64,
    pub produce: i64,
    /// A read of a complement place that replaced an inhibitor arc.
    pub from_inhibitor: bool,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

/// One inhibitor arc: replaced by a read of `complement` with `read_weight`
/// (`m(p) < w` becomes `m(p__bar) >= k - w + 1`), or `dropped` when it can
/// never block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InhibitorRewrite {
    pub transition: String,
    pub place: String,
    pub weight: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub complement: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bound: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub read_weight: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dropped: String,
}

/// The bound used for one inhibited place and where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
    pub place: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub complement: String,
    pub bound: i64,
    pub source: String,
    pub initial: i64,
    /// For a bound from a P-invariant `y`: `y·m = value` on every reachable
    /// marking, so `m(p) <= floor(value / y[p])`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub invariant: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub value: i64,
}

/// (transition, place): sorts by transition, then place, as go-pflow does.
type Key = (String, String);

/// A single-colour net as integer arc weights per pair, aggregated the way
/// the engine reads them: ordinary arcs add up, several reads need the
/// largest weight, several inhibitors the smallest.
struct Flow<'n> {
    src: &'n PetriNet,
    places: Vec<String>,
    transitions: Vec<String>,
    initial: HashMap<String, i64>,
    capacity: HashMap<String, i64>,
    pre: BTreeMap<Key, i64>,
    post: BTreeMap<Key, i64>,
    read: BTreeMap<Key, i64>,
    inhibit: BTreeMap<Key, i64>,
    extra: BTreeMap<String, Place>,
}

fn whole(v: f64, what: &str) -> Result<i64, RewriteError> {
    if !v.is_finite() || v < 0.0 || v != v.trunc() || v > (1u64 << 40) as f64 {
        return Err(RewriteError::Unsupported(format!(
            "rewrite: {what} is {}; only whole numbers from 0 are supported",
            go_float(v)
        )));
    }
    Ok(v as i64)
}

fn go_float(v: f64) -> String {
    if v.is_finite() && v == v.trunc() && v.abs() < 1e21 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn scalar(v: &[f64], what: &str, empty: f64) -> Result<i64, RewriteError> {
    match v.len() {
        0 => whole(empty, what),
        1 => whole(v[0], what),
        n => Err(RewriteError::Unsupported(format!(
            "rewrite: {what} has {n} colours; only single-colour nets are supported"
        ))),
    }
}

fn load(net: &PetriNet) -> Result<Flow<'_>, RewriteError> {
    if net.token.len() > 1 {
        return Err(RewriteError::Unsupported(format!(
            "rewrite: the net has {} token colours; only single-colour nets are supported",
            net.token.len()
        )));
    }
    let mut f = Flow {
        src: net,
        places: net.places.keys().cloned().collect(),
        transitions: net.transitions.keys().cloned().collect(),
        initial: HashMap::new(),
        capacity: HashMap::new(),
        pre: BTreeMap::new(),
        post: BTreeMap::new(),
        read: BTreeMap::new(),
        inhibit: BTreeMap::new(),
        extra: BTreeMap::new(),
    };
    f.places.sort();
    f.transitions.sort();
    for id in &f.places {
        let p = &net.places[id];
        let m0 = scalar(
            &p.initial,
            &format!("place {}'s initial marking", go_quote(id)),
            0.0,
        )?;
        let c = scalar(
            &p.capacity,
            &format!("place {}'s capacity", go_quote(id)),
            0.0,
        )?;
        if c > 0 && m0 > c {
            return Err(RewriteError::Unsupported(format!(
                "rewrite: place {} starts with {m0} tokens, over its capacity {c}",
                go_quote(id)
            )));
        }
        f.initial.insert(id.clone(), m0);
        f.capacity.insert(id.clone(), c);
    }
    for id in &f.transitions {
        if net.places.contains_key(id) {
            return Err(RewriteError::Unsupported(format!(
                "rewrite: {} is both a place and a transition",
                go_quote(id)
            )));
        }
    }
    for (i, a) in net.arcs.iter().enumerate() {
        let w = scalar(
            &a.weight,
            &format!("arc {i} ({} -> {})'s weight", a.source, a.target),
            1.0,
        )?;
        let src_place = net.places.contains_key(&a.source);
        let src_trans = net.transitions.contains_key(&a.source);
        let dst_place = net.places.contains_key(&a.target);
        let dst_trans = net.transitions.contains_key(&a.target);
        if src_place && dst_trans {
            let k = (a.target.clone(), a.source.clone());
            if a.inhibit_transition {
                let e = f.inhibit.entry(k).or_insert(w);
                if w < *e {
                    *e = w;
                }
            } else {
                *f.pre.entry(k).or_insert(0) += w;
            }
        } else if src_trans && dst_place {
            let k = (a.source.clone(), a.target.clone());
            if a.inhibit_transition {
                let e = f.read.entry(k).or_insert(0);
                if w > *e {
                    *e = w;
                }
            } else {
                *f.post.entry(k).or_insert(0) += w;
            }
        } else {
            return Err(RewriteError::Unsupported(format!(
                "rewrite: arc {i} ({} -> {}) does not join a place and a transition",
                a.source, a.target
            )));
        }
    }
    Ok(f)
}

fn get(m: &BTreeMap<Key, i64>, t: &str, p: &str) -> i64 {
    m.get(&(t.to_string(), p.to_string())).copied().unwrap_or(0)
}

impl<'n> Flow<'n> {
    fn read_to_loop(&mut self, from_inhibitor: &BTreeSet<Key>) -> Vec<ReadRewrite> {
        let mut out = Vec::new();
        let reads = std::mem::take(&mut self.read);
        for (k, w) in reads {
            if w <= 0 {
                continue; // the engine skips a weight-0 read
            }
            let pre = self.pre.get(&k).copied().unwrap_or(0);
            let post = self.post.get(&k).copied().unwrap_or(0);
            let consume = pre.max(w);
            let produce = post + consume - pre;
            self.pre.insert(k.clone(), consume);
            self.post.insert(k.clone(), produce);
            out.push(ReadRewrite {
                transition: k.0.clone(),
                place: k.1.clone(),
                weight: w,
                consume,
                produce,
                from_inhibitor: from_inhibitor.contains(&k),
            });
        }
        out
    }

    fn bound(&self, p: &str, inv: &[pflow_reachability::Invariant]) -> Option<Bound> {
        let mut b = Bound {
            place: p.to_string(),
            complement: String::new(),
            bound: 0,
            source: String::new(),
            initial: self.initial[p],
            invariant: BTreeMap::new(),
            value: 0,
        };
        let c = self.capacity[p];
        if c > 0 {
            b.bound = c;
            b.source = SOURCE_CAPACITY.into();
            return Some(b);
        }
        let mut found = false;
        for y in inv {
            let c = y.coefficients.get(p).copied().unwrap_or(0);
            if c <= 0 {
                continue;
            }
            let k = y.value / c;
            if !found || k < b.bound {
                b.bound = k;
                b.source = SOURCE_INVARIANT.into();
                b.value = y.value;
                b.invariant = y
                    .coefficients
                    .iter()
                    .map(|(q, v)| (q.clone(), *v))
                    .collect();
                found = true;
            }
        }
        found.then_some(b)
    }

    #[allow(clippy::type_complexity)]
    fn inhibitor_to_complement(
        &mut self,
    ) -> Result<(Mapping, Vec<InhibitorRewrite>, Vec<Bound>, BTreeSet<Key>), RewriteError> {
        let mut mapping = identity(self);
        let mut rewrites = Vec::new();
        let mut bounds = Vec::new();
        let mut from_inhibitor = BTreeSet::new();

        let mut inhibited: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for ((t, p), w) in &self.inhibit {
            if *w > 0 {
                inhibited.entry(p.clone()).or_default().push(t.clone());
            }
        }

        let mut inv: Option<Vec<pflow_reachability::Invariant>> = None;
        let mut bound_of: BTreeMap<String, Bound> = BTreeMap::new();
        for (p, ts) in &inhibited {
            if self.capacity[p] == 0 && inv.is_none() {
                // the original net: read and inhibitor arcs move nothing, so
                // they are not in its incidence matrix
                let model = model_of(self.src)?;
                let m0 = model.initial_marking();
                inv =
                    Some(pflow_reachability::InvariantAnalyzer::new(&model).find_p_invariants(&m0));
            }
            match self.bound(p, inv.as_deref().unwrap_or(&[])) {
                Some(b) => {
                    bound_of.insert(p.clone(), b);
                }
                None => {
                    let mut ts = ts.clone();
                    ts.sort();
                    return Err(RewriteError::Unbounded {
                        place: p.clone(),
                        transitions: ts,
                    });
                }
            }
        }

        let mut needs = BTreeSet::new();
        for ((_, p), w) in &self.inhibit {
            if *w > 0 && *w <= bound_of[p].bound {
                needs.insert(p.clone());
            }
        }
        for p in inhibited.keys() {
            let mut b = bound_of[p].clone();
            if !needs.contains(p) {
                bounds.push(b);
                continue;
            }
            let c = format!("{p}{COMPLEMENT_SUFFIX}");
            if self.src.places.contains_key(&c) || self.src.transitions.contains_key(&c) {
                return Err(RewriteError::Unsupported(format!(
                    "rewrite: the complement of {} would be {}, which the net already has",
                    go_quote(p),
                    go_quote(&c)
                )));
            }
            b.complement = c.clone();
            bound_of.insert(p.clone(), b.clone());
            let src = &self.src.places[p];
            let init = b.bound - b.initial;
            self.extra.insert(
                c.clone(),
                Place::new(
                    c.clone(),
                    vec![init as f64],
                    vec![],
                    src.x + COMPLEMENT_OFFSET,
                    src.y + COMPLEMENT_OFFSET,
                    None,
                ),
            );
            self.initial.insert(c.clone(), init);
            mapping.places.insert(c.clone(), p.clone());
            mapping.complements.insert(
                c.clone(),
                Complement {
                    of: p.clone(),
                    bound: b.bound,
                },
            );
            bounds.push(b);
            // mirror arcs, netted per transition (see go-pflow's rewrite.go)
            for t in &self.transitions {
                let d = get(&self.post, t, p) - get(&self.pre, t, p);
                if d > 0 {
                    self.pre.insert((t.clone(), c.clone()), d);
                } else if d < 0 {
                    self.post.insert((t.clone(), c.clone()), -d);
                }
            }
        }

        let inhibits = std::mem::take(&mut self.inhibit);
        for ((t, p), w) in inhibits {
            let mut r = InhibitorRewrite {
                transition: t.clone(),
                place: p.clone(),
                weight: w,
                complement: String::new(),
                bound: 0,
                read_weight: 0,
                dropped: String::new(),
            };
            if w <= 0 {
                r.dropped = DROPPED_ZERO.into();
            } else {
                let b = &bound_of[&p];
                if w > b.bound {
                    r.dropped = DROPPED_OVER_BOUND.into();
                    r.bound = b.bound;
                } else {
                    // m(p) < w  <=>  k - m(p) >= k - w + 1
                    r.complement = b.complement.clone();
                    r.bound = b.bound;
                    r.read_weight = b.bound - w + 1;
                    let ck = (t.clone(), b.complement.clone());
                    let e = self.read.entry(ck.clone()).or_insert(0);
                    if r.read_weight > *e {
                        *e = r.read_weight;
                    }
                    from_inhibitor.insert(ck);
                }
            }
            rewrites.push(r);
        }
        self.places.extend(self.extra.keys().cloned());
        self.places.sort();
        Ok((mapping, rewrites, bounds, from_inhibitor))
    }

    /// The net: places and transitions as the original has them, arcs per
    /// transition in id order (ordinary inputs, inhibitors, ordinary
    /// outputs, reads), each by place id.
    fn build(&self) -> PetriNet {
        let mut out = PetriNet::new();
        out.token = self.src.token.clone();
        for (id, p) in &self.src.places {
            out.places.insert(id.clone(), p.clone());
        }
        for (id, p) in &self.extra {
            out.places.insert(id.clone(), p.clone());
        }
        for (id, t) in &self.src.transitions {
            out.transitions.insert(id.clone(), t.clone());
        }
        for t in &self.transitions {
            let of = |m: &BTreeMap<Key, i64>| -> Vec<(String, i64)> {
                m.range((t.clone(), String::new())..)
                    .take_while(|((tt, _), _)| tt == t)
                    .filter(|(_, w)| **w > 0)
                    .map(|((_, p), w)| (p.clone(), *w))
                    .collect()
            };
            for (p, w) in of(&self.pre) {
                out.add_arc(p, t.clone(), vec![w as f64], false);
            }
            for (p, w) in of(&self.inhibit) {
                out.add_arc(p, t.clone(), vec![w as f64], true);
            }
            for (p, w) in of(&self.post) {
                out.add_arc(t.clone(), p, vec![w as f64], false);
            }
            for (p, w) in of(&self.read) {
                out.add_arc(t.clone(), p, vec![w as f64], true);
            }
        }
        out
    }
}

fn identity(f: &Flow<'_>) -> Mapping {
    Mapping {
        places: f.places.iter().map(|p| (p.clone(), p.clone())).collect(),
        transitions: f
            .transitions
            .iter()
            .map(|t| (t.clone(), t.clone()))
            .collect(),
        complements: BTreeMap::new(),
    }
}

fn empty_report() -> Report {
    Report::default()
}

/// Turns each read arc (t reads p with weight w) into a consume arc p -> t
/// and a produce arc t -> p, merged with the arcs t already has on p: t
/// consumes `max(pre, w)` and produces `post + max(pre, w) - pre`. Under
/// interleaving semantics (one transition fires at a time, as every pflow
/// engine fires) the rewritten net reaches exactly the same markings by the
/// same firing sequences. It does NOT preserve step or concurrent semantics:
/// two transitions reading the same place could fire together in one step,
/// but after the rewrite they compete for its tokens.
///
/// Inhibitor arcs are left as they are. A net with no read arc comes back as
/// an unchanged copy.
pub fn read_to_loop(net: &PetriNet) -> Result<(PetriNet, Report), RewriteError> {
    let mut f = load(net)?;
    let mut rep = empty_report();
    if !f.read.values().any(|w| *w > 0) {
        return Ok((net.clone(), rep));
    }
    rep.read_arcs = f.read_to_loop(&BTreeSet::new());
    rep.changed = true;
    Ok((f.build(), rep))
}

/// Removes every inhibitor arc. For an inhibited place `p` with a bound `k`
/// (its capacity, else the smallest `floor(y·m0 / y[p])` over the
/// semi-positive P-invariants `y` of the original net with `y[p] > 0`) it
/// adds `p__bar` with initial `k - m0(p)` and netted mirror arcs, so
/// `p + p__bar == k` is a P-invariant; `m(p) < w` becomes a read of `p__bar`
/// with weight `k - w + 1`, and then [`read_to_loop`] runs on every read arc.
/// With no bound the rewrite is refused with [`RewriteError::Unbounded`].
pub fn inhibitor_to_complement(net: &PetriNet) -> Result<Rewritten, RewriteError> {
    rewrite(net)
}

/// Both rewrites: the net with ordinary arcs only, the mapping back to the
/// original and a report. A net with neither kind of arc comes back as an
/// unchanged copy (`report.changed` false).
pub fn rewrite(net: &PetriNet) -> Result<Rewritten, RewriteError> {
    let mut f = load(net)?;
    let mut rep = empty_report();
    if !f.read.values().any(|w| *w > 0) && f.inhibit.is_empty() {
        let mapping = identity(&f);
        return Ok(Rewritten {
            net: net.clone(),
            mapping,
            report: rep,
        });
    }
    let (mapping, inh, bounds, from_inh) = f.inhibitor_to_complement()?;
    rep.inhibitor_arcs = inh;
    rep.bounds = bounds;
    rep.read_arcs = f.read_to_loop(&from_inh);
    rep.changed = true;
    Ok(Rewritten {
        net: f.build(),
        mapping,
        report: rep,
    })
}

/// The net as a minimal editor document, for the engines that read one.
pub(crate) fn net_doc(net: &PetriNet) -> serde_json::Value {
    use serde_json::{json, Map, Value};
    let mut places = Map::new();
    for (id, p) in &net.places {
        places.insert(
            id.clone(),
            json!({"initial": p.initial, "capacity": p.capacity, "x": p.x, "y": p.y}),
        );
    }
    let mut transitions = Map::new();
    for (id, t) in &net.transitions {
        transitions.insert(id.clone(), json!({"x": t.x, "y": t.y}));
    }
    let arcs: Vec<Value> = net
        .arcs
        .iter()
        .map(|a| json!({"source": a.source, "target": a.target, "weight": a.weight, "inhibitTransition": a.inhibit_transition}))
        .collect();
    json!({"token": net.token, "places": places, "transitions": transitions, "arcs": arcs})
}

pub(crate) fn model_of(net: &PetriNet) -> Result<pflow_metamodel::Model, RewriteError> {
    let raw =
        serde_json::to_vec(&net_doc(net)).map_err(|e| RewriteError::Unsupported(e.to_string()))?;
    pflow_parser::model_from_json(&raw)
        .map(|(m, _)| m)
        .map_err(|e| {
            RewriteError::Unsupported(format!("rewrite: the engine cannot read the net: {e}"))
        })
}
