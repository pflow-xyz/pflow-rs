//! `check_rewrite`: both reachability graphs, compared edge for edge under
//! the projection onto the original places. go-pflow's `rewrite/check.go`.

use std::collections::{BTreeMap, HashMap, VecDeque};

use pflow_core::PetriNet;
use pflow_reachability::{Analyzer, Graph, Marking};
use serde::{Deserialize, Serialize};

use crate::model_of;

/// Both graphs explored in full, and the projection is a bijection between
/// their states that matches every edge, transition label included.
pub const BISIMILAR: &str = "bisimilar";
/// A counterexample was found.
pub const DIFFER: &str = "differ";
/// A search stopped at `max_states` (or the token limit) first.
pub const INCONCLUSIVE: &str = "inconclusive";
/// The state budget when `max_states` is 0.
pub const DEFAULT_MAX_STATES: usize = 20000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub verdict: String,
    pub original_states: usize,
    pub rewritten_states: usize,
    pub original_edges: usize,
    pub rewritten_edges: usize,
    pub max_states: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterexample: Option<Counterexample>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Where the nets part: `path` fires in both from their initial markings and
/// reaches `marking` (the original's), where they disagree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counterexample {
    pub path: Vec<String>,
    pub marking: BTreeMap<String, i64>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_original: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_rewritten: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub transition: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub original: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rewritten: BTreeMap<String, i64>,
}

fn none_or(s: &str) -> &str {
    if s.is_empty() {
        "complete"
    } else {
        s
    }
}

/// Checks that `rewritten` behaves exactly as `orig`: builds both
/// reachability graphs with pflow-reachability (the shared firing rule),
/// projects every rewritten marking onto the original places, and confirms
/// the projection is a bijection between the reachable states matching the
/// graphs edge for edge with the same labels (a strong bisimulation, in fact
/// an isomorphism). A difference comes back as a replayable counterexample;
/// a search that stopped at `max_states` makes the answer inconclusive.
pub fn check_rewrite(orig: &PetriNet, rewritten: &PetriNet, max_states: usize) -> Check {
    let max_states = if max_states == 0 {
        DEFAULT_MAX_STATES
    } else {
        max_states
    };
    let mut c = Check {
        verdict: String::new(),
        original_states: 0,
        rewritten_states: 0,
        original_edges: 0,
        rewritten_edges: 0,
        max_states,
        counterexample: None,
        note: String::new(),
    };
    let (mo, mr) = match (model_of(orig), model_of(rewritten)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            c.verdict = INCONCLUSIVE.into();
            c.note = e.to_string();
            return c;
        }
    };
    let ro = Analyzer::new(&mo).with_max_states(max_states).build_graph();
    let rr = Analyzer::new(&mr).with_max_states(max_states).build_graph();
    c.original_states = ro.graph.state_count();
    c.rewritten_states = rr.graph.state_count();
    c.original_edges = ro.graph.edge_count();
    c.rewritten_edges = rr.graph.edge_count();
    if ro.truncated || rr.truncated {
        c.verdict = INCONCLUSIVE.into();
        c.note = format!(
            "a search stopped before the end (original: {}; rewritten: {}): raise max_states",
            none_or(&ro.truncate_msg),
            none_or(&rr.truncate_msg)
        );
        return c;
    }
    compare(c, &orig_places(orig), &ro.graph, &rr.graph)
}

fn orig_places(net: &PetriNet) -> Vec<String> {
    let mut v: Vec<String> = net.places.keys().cloned().collect();
    v.sort();
    v
}

fn compare(mut c: Check, places: &[String], go: &Graph<'_>, gr: &Graph<'_>) -> Check {
    let project = |m: &Marking| -> BTreeMap<String, i64> {
        places
            .iter()
            .map(|p| (p.clone(), m.get(p).copied().unwrap_or(0)))
            .collect()
    };
    let differ = |mut c: Check, path: &[String], at: &Marking, reason: &str| -> Check {
        c.verdict = DIFFER.into();
        c.counterexample = Some(Counterexample {
            path: path.to_vec(),
            marking: project(at),
            reason: reason.into(),
            only_original: vec![],
            only_rewritten: vec![],
            transition: String::new(),
            original: BTreeMap::new(),
            rewritten: BTreeMap::new(),
        });
        c
    };
    let (Some(o0), Some(r0)) = (go.root_key.clone(), gr.root_key.clone()) else {
        c.verdict = INCONCLUSIVE.into();
        c.note = "an empty graph".into();
        return c;
    };
    let so0 = &go.states[&o0];
    let sr0 = &gr.states[&r0];
    if project(&so0.marking) != project(&sr0.marking) {
        let mut cx = differ(
            c,
            &[],
            &so0.marking,
            "the initial markings differ on the original places",
        );
        let ce = cx.counterexample.as_mut().unwrap();
        ce.original = project(&so0.marking);
        ce.rewritten = project(&sr0.marking);
        return cx;
    }
    let mut r_of_o: HashMap<String, String> = HashMap::from([(o0.clone(), r0.clone())]);
    let mut o_of_r: HashMap<String, String> = HashMap::from([(r0.clone(), o0.clone())]);
    let mut queue: VecDeque<(String, String, Vec<String>)> = VecDeque::from([(o0, r0, vec![])]);
    while let Some((ok, rk, path)) = queue.pop_front() {
        let so = &go.states[&ok];
        let sr = &gr.states[&rk];
        let only_o: Vec<String> = so
            .enabled
            .iter()
            .filter(|t| !sr.enabled.contains(t))
            .cloned()
            .collect();
        let only_r: Vec<String> = sr
            .enabled
            .iter()
            .filter(|t| !so.enabled.contains(t))
            .cloned()
            .collect();
        if !only_o.is_empty() || !only_r.is_empty() {
            let mut cx = differ(c, &path, &so.marking, "different transitions are enabled");
            let ce = cx.counterexample.as_mut().unwrap();
            ce.only_original = sorted(only_o);
            ce.only_rewritten = sorted(only_r);
            return cx;
        }
        let r_succ: HashMap<&str, &str> = sr
            .successors
            .iter()
            .map(|&i| (gr.edges[i].transition.as_str(), gr.edges[i].to.as_str()))
            .collect();
        if so.successors.len() != sr.successors.len() || r_succ.len() != sr.successors.len() {
            return differ(
                c,
                &path,
                &so.marking,
                "a different number of edges leave this state",
            );
        }
        for &i in &so.successors {
            let e = &go.edges[i];
            let mut next = path.clone();
            next.push(e.transition.clone());
            let Some(&r_to) = r_succ.get(e.transition.as_str()) else {
                let reason = format!("no edge labelled {} in the rewritten graph", e.transition);
                return differ(c, &path, &so.marking, &reason);
            };
            let o_to = &go.states[&e.to];
            let sr_to = &gr.states[r_to];
            if project(&o_to.marking) != project(&sr_to.marking) {
                let mut cx = differ(
                    c,
                    &path,
                    &so.marking,
                    "the transition leads to different markings",
                );
                let ce = cx.counterexample.as_mut().unwrap();
                ce.transition = e.transition.clone();
                ce.original = project(&o_to.marking);
                ce.rewritten = project(&sr_to.marking);
                return cx;
            }
            if let Some(seen) = o_of_r.get(r_to) {
                if *seen != e.to {
                    return differ(
                        c,
                        &next,
                        &o_to.marking,
                        "one rewritten marking is paired with two original markings",
                    );
                }
                continue;
            }
            if let Some(seen) = r_of_o.get(&e.to) {
                if seen != r_to {
                    return differ(
                        c,
                        &next,
                        &o_to.marking,
                        "two rewritten markings project to this one original marking",
                    );
                }
            }
            o_of_r.insert(r_to.to_string(), e.to.clone());
            r_of_o.insert(e.to.clone(), r_to.to_string());
            queue.push_back((e.to.clone(), r_to.to_string(), next));
        }
    }
    if r_of_o.len() != c.original_states
        || o_of_r.len() != c.rewritten_states
        || c.original_edges != c.rewritten_edges
    {
        c.verdict = DIFFER.into();
        c.note = "the graphs are not the same size".into();
        return c;
    }
    c.verdict = BISIMILAR.into();
    c
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}
