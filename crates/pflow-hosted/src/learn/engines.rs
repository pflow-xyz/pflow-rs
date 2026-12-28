//! The hosted net tools the tutorial's lessons run and the ungated part of
//! this crate does not answer: `fire` (`mcpFire`), `reachability`
//! (`mcpReachability`), `simulate` (`mcpSimulate`, continuous runs only) and
//! `ssa` (`mcpSSA`); and [`verify`], which is `crate::verify` with what the
//! server says around it. Arguments, refusals and answer shapes are the hosted
//! ones.

use std::collections::{BTreeMap, HashMap};

use pflow_metamodel::ArcType;
use pflow_reachability::{Analyzer, Verdict, WitnessKind};
use pflow_solver::stochastic::{self, SupplyKind};
use pflow_solver::{methods, ode};
use serde_json::{json, Map, Value};

use crate::bundle::text::quote;
use crate::net::{
    color_count, expand, go_f64, int_map, model_of, net_arg, num_arg, petri_net, MAX_STATES,
};

pub(crate) fn string_list(v: Option<&Value>, name: &str) -> Result<Vec<String>, String> {
    v.and_then(Value::as_array)
        .and_then(|l| l.iter().map(|x| x.as_str().map(String::from)).collect())
        .ok_or_else(|| format!("{name}: a list of strings"))
}

fn sorted_marking<'a>(m: impl IntoIterator<Item = (&'a String, &'a i64)>) -> Value {
    int_map(m.into_iter().collect::<BTreeMap<_, _>>())
}

/// A net's transitions for a refusal about one that is not among them: all of a
/// small net's, the first twenty of a large one's.
pub(crate) fn transition_list<'a>(ids: impl Iterator<Item = &'a String>) -> String {
    let ids: Vec<&str> = ids.map(String::as_str).collect();
    match ids.len() {
        0 => "the net has no transitions".to_string(),
        n if n > 20 => format!("the net has {n}, the first 20 are {}", ids[..20].join(", ")),
        _ => format!("the net has {}", ids.join(", ")),
    }
}

/// Hosted `pflow_fire`: a sequence from the net's marking.
pub(crate) fn fire(args: &Value) -> Result<Value, String> {
    let doc = net_arg(args)?;
    let seq = string_list(args.get("sequence"), "sequence")?;
    let model = model_of(&expand(&petri_net(&doc)).0);
    for t in &seq {
        if model.transition_by_id(t).is_none() {
            let has = transition_list(model.transitions.iter().map(|t| &t.id));
            return Err(format!("sequence: {} is not a transition; {has}", quote(t)));
        }
    }
    let an = Analyzer::new(&model);
    let mut out = Map::new();
    let (ok, mut marking) = an.can_fire(&seq);
    if !ok {
        // the first step that fails, for the message
        let reached = (0..seq.len())
            .find(|&i| !an.can_fire(&seq[..=i]).0)
            .unwrap_or(0);
        out.insert("failed_at".into(), json!(reached));
        out.insert("failed_transition".into(), json!(seq[reached]));
        marking = an.can_fire(&seq[..reached]).1;
    }
    let at = Analyzer::new(&model).with_initial_marking(marking.clone());
    let enabled: Vec<&str> = model
        .transitions
        .iter()
        .filter(|t| at.can_fire(std::slice::from_ref(&t.id)).0)
        .map(|t| t.id.as_str())
        .collect();
    out.insert("fired".into(), json!(ok));
    out.insert("marking".into(), sorted_marking(&marking));
    out.insert("enabled".into(), json!(enabled));
    if color_count(&doc) == 1 {
        let mut moved = doc.clone();
        if let Some(places) = moved.get_mut("places").and_then(Value::as_object_mut) {
            for (id, v) in &marking {
                if let Some(p) = places.get_mut(id).and_then(Value::as_object_mut) {
                    p.insert("initial".into(), json!([v]));
                }
            }
        }
        out.insert("net".into(), Value::Object(moved));
    }
    Ok(Value::Object(out))
}

fn verdict(v: Verdict) -> Value {
    match v {
        Verdict::True => json!(true),
        Verdict::False => json!(false),
        Verdict::Unknown => json!("unknown"),
    }
}

/// A list as Go marshals a slice nothing was appended to.
fn nil_if_empty(l: &[String]) -> Value {
    if l.is_empty() {
        Value::Null
    } else {
        json!(l)
    }
}

const LOCAL_ENGINES: &str = "the same reachability engine (pflow-rs, a port of go-pflow) runs on your own machine with no state ceiling: \
@pflow-xyz/engine on npm (https://www.npmjs.com/package/@pflow-xyz/engine; analyze takes any max_states, and holds at most 1000 tokens a place) \
or the pflow-rs command line, pflow verify --max-states N (https://github.com/pflow-xyz/pflow-rs, built from source)";

/// The note for a search that stopped at `max` states (`stateBudgetNote`).
fn state_budget_note(max: usize) -> String {
    let cap = MAX_STATES as usize;
    if max < cap {
        format!("state budget reached (max_states {max}); this server takes max_states up to {cap}, and {LOCAL_ENGINES}")
    } else {
        format!("state budget reached (max_states {max}, this server's ceiling); {LOCAL_ENGINES}")
    }
}

/// The property kinds `verify` reads, in the order its description lists them.
const KINDS: &str = "deadlock-free, bounded, live, l4-live, terminating, conserves, reachable, unreachable, invariant, mutual-exclusion";

/// Hosted `pflow_verify`: the ungated tool's answer, with the note a stopped
/// search carries and the hosted refusal of a kind there is none of (go-pflow
/// answers such a property "unknown", which reads like a search that stopped).
pub(crate) fn verify(args: &Value) -> Result<Value, String> {
    let mut out = crate::call("verify", args).map_err(|e| {
        if e.starts_with("properties: a non-empty list") {
            format!("properties: a non-empty list of {{kind, …}}; the kinds are {KINDS}")
        } else {
            e
        }
    })?;
    for (i, v) in out["verdicts"].as_array().into_iter().flatten().enumerate() {
        let kind = v["property"]["kind"].as_str().unwrap_or("");
        if !KINDS.split(", ").any(|k| k == kind) {
            return Err(format!(
                "properties[{i}].kind: {} is not a property kind; the kinds are {KINDS}",
                quote(kind)
            ));
        }
    }
    // go-pflow writes an L4 witness at the start as an empty trace, not null
    for v in out["verdicts"].as_array_mut().into_iter().flatten() {
        if v["property"]["kind"] == "l4-live"
            && v["counterexample"].is_object()
            && v["counterexample"]["trace"].is_null()
        {
            v["counterexample"]["trace"] = json!([]);
        }
    }
    if out["truncated"] == true && out["unknown"].as_u64().unwrap_or(0) > 0 {
        let max = num_arg(args, "max_states", 2000.0, 1.0, MAX_STATES)? as usize;
        out["state_budget_note"] = json!(state_budget_note(max));
    }
    Ok(out)
}

/// Hosted `pflow_reachability`: the bounded search from the net's marking.
pub(crate) fn reachability(args: &Value) -> Result<Value, String> {
    let doc = net_arg(args)?;
    let max = num_arg(args, "max_states", 2000.0, 1.0, MAX_STATES)? as usize;
    let model = model_of(&expand(&petri_net(&doc)).0);
    let r = Analyzer::new(&model).with_max_states(max).analyze();
    let lv = &r.liveness;
    // go-pflow notes a place's most tokens when it first exceeds 0, so a place
    // that never holds one has no entry.
    let max_tokens = r.max_tokens.iter().filter(|(_, n)| **n > 0);
    let mut dead_trans = r.dead_trans.clone();
    dead_trans.sort();
    let witness = lv.witness.as_ref().map(|w| {
        json!({
            "kind": match w.kind { WitnessKind::Deadlock => "deadlock", WitnessKind::Livelock => "livelock" },
            "trace": w.trace, "marking": sorted_marking(&w.marking),
            "region_size": w.region_size, "never_fires": w.never_fires,
        })
    });
    let mut out = json!({
        "states": r.state_count, "edges": r.edge_count, "complete": r.is_complete, "bounded": r.bounded,
        "max_tokens": sorted_marking(max_tokens), "deadlocks": r.dead_markings.len(),
        "deadlock_free": verdict(lv.deadlock_free), "live": verdict(lv.live), "quasi_live": verdict(lv.quasi_live),
        "witness": witness, "not_live": nil_if_empty(&lv.not_live), "dead_transitions": nil_if_empty(&dead_trans),
        "note": "untimed: rates play no part; a claim about every state holds only when complete is true",
    });
    if r.truncated {
        out["truncated"] = json!(r.truncate_msg);
        out["bound"] = json!({"max_states": r.exploration_stats.states_limit, "max_tokens": r.exploration_stats.tokens_limit});
    }
    if !r.is_complete {
        out["bounded"] = json!("unknown: the search stopped at max_states");
        out["state_budget_note"] = json!(state_budget_note(max));
    }
    if let Some(first) = r
        .dead_markings
        .first()
        .and_then(|k| r.graph.get_state_by_key(k))
    {
        out["first_deadlock"] = sorted_marking(&first.marking);
    }
    Ok(out)
}

/// The value of a sampled curve at `t`, by straight lines between samples.
fn interpolate(ts: &[f64], ys: &[f64], t: f64) -> f64 {
    let (Some(&first), Some(&last)) = (ys.first(), ys.last()) else {
        return 0.0;
    };
    let j = ts.partition_point(|&x| x < t);
    if j == 0 {
        return first;
    }
    if j >= ts.len() {
        return last;
    }
    let (t0, t1) = (ts[j - 1], ts[j]);
    if t1 == t0 {
        return ys[j];
    }
    ys[j - 1] + (ys[j] - ys[j - 1]) * (t - t0) / (t1 - t0)
}

/// Longest simulated time (`maxMCPTEnd`).
const MAX_T_END: f64 = 10_000.0;

/// The net's rates, with the ones a call sets instead.
fn rates(doc: &Map<String, Value>, args: &Value) -> Result<HashMap<String, f64>, String> {
    let empty = Map::new();
    let mut rates: HashMap<String, f64> = doc
        .get("transitions")
        .and_then(Value::as_object)
        .unwrap_or(&empty)
        .iter()
        .filter_map(|(id, t)| Some((id.clone(), crate::info::rate_of(t.as_object()?)?)))
        .collect();
    if let Some(over) = args.get("rates").and_then(Value::as_object) {
        for (k, v) in over {
            let r = v
                .as_f64()
                .filter(|f| *f >= 0.0)
                .ok_or_else(|| format!("rates.{k}: a number ≥ 0"))?;
            rates.insert(k.clone(), r);
        }
    }
    Ok(rates)
}

fn go_map(m: &HashMap<String, f64>) -> Value {
    m.iter()
        .map(|(k, v)| (k.clone(), go_f64(*v)))
        .collect::<Map<_, _>>()
        .into()
}

fn go_list(l: &[f64]) -> Value {
    l.iter().map(|&v| go_f64(v)).collect::<Vec<_>>().into()
}

/// Hosted `pflow_ssa`: seeded stochastic runs, in go-pflow's result shape
/// (fields go-pflow leaves out when they are empty are left out).
pub(crate) fn ssa(args: &Value) -> Result<Value, String> {
    let doc = net_arg(args)?;
    let t_end = num_arg(args, "t_end", 10.0, 1e-9, MAX_T_END)?;
    let seed = num_arg(args, "seed", 1.0, 0.0, (1u64 << 53) as f64)?;
    let runs = num_arg(args, "runs", 1.0, 1.0, 50.0)?;
    let points = num_arg(args, "points", 51.0, 2.0, 500.0)?;
    let rates = rates(&doc, args)?;
    let model = model_of(&expand(&petri_net(&doc)).0);
    let start = model
        .places
        .iter()
        .map(|p| (p.id.clone(), p.initial))
        .collect();
    let options = stochastic::Options {
        horizon: t_end,
        samples: points as usize,
        rates,
        seed: seed as u64,
        realizations: runs as usize,
        ..Default::default()
    };
    let r = stochastic::simulate(&model, &start, &options).map_err(|e| format!("ssa: {e}"))?;
    let mut out = Map::new();
    out.insert("method".into(), json!(r.method));
    out.insert("times".into(), go_list(&r.times));
    let series = r.series.iter().map(|s| {
        let mut row = json!({"place": s.place, "values": go_list(&s.values)});
        if let Some(sd) = s.std_dev.as_ref().filter(|sd| !sd.is_empty()) {
            row["std_dev"] = go_list(sd);
        }
        row
    });
    out.insert("series".into(), series.collect::<Vec<_>>().into());
    out.insert("final".into(), go_map(&r.final_));
    if !r.depleted.is_empty() {
        let rows = r.depleted.iter().map(|d| {
            let mut row = json!({"place": d.place, "at": go_f64(d.at)});
            if d.recovered {
                row["recovered"] = json!(true);
            }
            row
        });
        out.insert("depleted".into(), rows.collect::<Vec<_>>().into());
    }
    if !r.contended.is_empty() {
        let rows = r.contended.iter().map(|c| {
            let kind = match c.kind {
                SupplyKind::Conserved => "conserved",
                SupplyKind::Bounded => "bounded",
                SupplyKind::Queue => "queue",
                SupplyKind::State => "state",
            };
            json!({"place": c.place, "fraction": go_f64(c.fraction), "kind": kind, "blocking": c.blocking})
        });
        out.insert("contended".into(), rows.collect::<Vec<_>>().into());
    }
    for (key, list) in [("caveats", &r.caveats), ("assumptions", &r.assumptions)] {
        if !list.is_empty() {
            out.insert(key.into(), json!(list));
        }
    }
    if let Some(m) = &r.metrics {
        let mut row = json!({"throughput": go_map(&m.throughput), "mean": go_map(&m.mean), "p95": go_map(&m.p95)});
        for (key, map) in [("utilization", &m.utilization), ("inFlight", &m.in_flight)] {
            if !map.is_empty() {
                row[key] = go_map(map);
            }
        }
        out.insert("metrics".into(), row);
    }
    Ok(Value::Object(out))
}

/// Hosted `pflow_simulate` for a net with no gate: mass-action ODE, Tsit5,
/// sampled on an even grid. The hosted tool runs a gated net (read arcs,
/// inhibitors, a capacity a firing can reach) on its stochastic engine; here
/// that is another tool, so such a net is refused by name.
pub(crate) fn simulate(args: &Value) -> Result<Value, String> {
    let doc = net_arg(args)?;
    let t_end = num_arg(args, "t_end", 10.0, 1e-9, MAX_T_END)?;
    let n = num_arg(args, "points", 21.0, 2.0, 200.0)? as usize;
    let net = petri_net(&doc);
    let rates = rates(&doc, args)?;
    let model = model_of(&expand(&net).0);
    let gated = model.arcs.iter().any(|a| a.typ != ArcType::Normal)
        || model.places.iter().any(|p| {
            p.capacity > 0
                && model.transitions.iter().any(|t| {
                    let sum = |from: &str, to: &str| -> i64 {
                        model
                            .arcs
                            .iter()
                            .filter(|a| a.from == from && a.to == to)
                            .map(|a| a.weight)
                            .sum()
                    };
                    sum(&t.id, &p.id) > sum(&p.id, &t.id)
                })
        });
    if gated {
        return Err("simulate: this net has a gate (a read arc, an inhibitor or a capacity a step can reach), which a continuous run cannot express: use the stochastic tool on the loaded net".into());
    }
    // go-pflow's ODE runs each colour as a place of its own and answers with
    // their sums; pflow-solver's reads a coloured net's totals.
    let (net, colors) = expand(&net);
    let start = net.set_state(None);
    let all = net.set_rates(Some(&rates));
    let problem =
        ode::Problem::new(net, start, [0.0, t_end], all).map_err(|e| format!("simulate: {e}"))?;
    let sol = ode::solve(&problem, &methods::tsit5(), &ode::Options::default_opts());
    let times: Vec<f64> = (0..n).map(|i| t_end * i as f64 / (n - 1) as f64).collect();
    let (mut finals, mut series) = (Map::new(), Map::new());
    let places: BTreeMap<String, Vec<String>> = match colors {
        Some(cm) => cm.expanded.into_iter().collect(),
        None => sol
            .state_labels
            .iter()
            .map(|p| (p.clone(), vec![p.clone()]))
            .collect(),
    };
    for (p, parts) in &places {
        let mut ys = vec![0.0; sol.t.len()];
        for part in parts {
            for (y, v) in ys.iter_mut().zip(sol.get_variable(part)) {
                *y += v;
            }
        }
        let vals: Vec<Value> = times
            .iter()
            .map(|&t| go_f64(interpolate(&sol.t, &ys, t)))
            .collect();
        finals.insert(p.clone(), go_f64(ys.last().copied().unwrap_or(0.0)));
        series.insert(p.clone(), Value::Array(vals));
    }
    let reached = sol.t.last().copied().unwrap_or(0.0);
    let rates: BTreeMap<String, Value> = rates.into_iter().map(|(k, v)| (k, go_f64(v))).collect();
    Ok(json!({
        "engine": "ode (pflow-rs Tsit5)", "t_end": go_f64(t_end), "rates": rates, "final": finals,
        "t": times.iter().map(|&t| go_f64(t)).collect::<Vec<_>>(), "series": series,
        "truncated": reached < t_end * (1.0 - 1e-9),
    }))
}
