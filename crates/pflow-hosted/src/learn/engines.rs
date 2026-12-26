//! The three hosted net tools this crate did not answer yet, which the
//! tutorial's lessons run: `fire` (`mcpFire`), `reachability`
//! (`mcpReachability`) and `simulate` (`mcpSimulate`, continuous runs only).
//! Arguments, refusals and answer shapes are the hosted ones.

use std::collections::{BTreeMap, HashMap};

use pflow_metamodel::ArcType;
use pflow_reachability::{Analyzer, Verdict, WitnessKind};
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

/// Hosted `pflow_fire`: a sequence from the net's marking.
pub(crate) fn fire(args: &Value) -> Result<Value, String> {
    let doc = net_arg(args)?;
    let seq = string_list(args.get("sequence"), "sequence")?;
    let model = model_of(&expand(&petri_net(&doc)).0);
    for t in &seq {
        if model.transition_by_id(t).is_none() {
            let ids: Vec<&str> = model.transitions.iter().map(|t| t.id.as_str()).collect();
            let has = match ids.len() {
                0 => "the net has no transitions".to_string(),
                n if n > 20 => {
                    format!("the net has {n}, the first 20 are {}", ids[..20].join(", "))
                }
                _ => format!("the net has {}", ids.join(", ")),
            };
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

/// Hosted `pflow_reachability`: the bounded search from the net's marking.
/// The hosted answer to a stopped search also carries `state_budget_note`,
/// where to run the engine with a higher budget; neither this nor `verify`
/// here says that. The verdicts are the same.
pub(crate) fn reachability(args: &Value) -> Result<Value, String> {
    let doc = net_arg(args)?;
    let max = num_arg(args, "max_states", 2000.0, 1.0, MAX_STATES)? as usize;
    let model = model_of(&expand(&petri_net(&doc)).0);
    let r = Analyzer::new(&model).with_max_states(max).analyze();
    let lv = &r.liveness;
    let witness = lv.witness.as_ref().map(|w| {
        json!({
            "kind": match w.kind { WitnessKind::Deadlock => "deadlock", WitnessKind::Livelock => "livelock" },
            "trace": w.trace, "marking": sorted_marking(&w.marking),
            "region_size": w.region_size, "never_fires": w.never_fires,
        })
    });
    let mut out = json!({
        "states": r.state_count, "edges": r.edge_count, "complete": r.is_complete, "bounded": r.bounded,
        "max_tokens": sorted_marking(&r.max_tokens), "deadlocks": r.dead_markings.len(),
        "deadlock_free": verdict(lv.deadlock_free), "live": verdict(lv.live), "quasi_live": verdict(lv.quasi_live),
        "witness": witness, "not_live": nil_if_empty(&lv.not_live), "dead_transitions": nil_if_empty(&r.dead_trans),
        "note": "untimed: rates play no part; a claim about every state holds only when complete is true",
    });
    if r.truncated {
        out["truncated"] = json!(r.truncate_msg);
        out["bound"] = json!({"max_states": r.exploration_stats.states_limit, "max_tokens": r.exploration_stats.tokens_limit});
    }
    if !r.is_complete {
        out["bounded"] = json!("unknown: the search stopped at max_states");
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

/// Hosted `pflow_simulate` for a net with no gate: mass-action ODE, Tsit5,
/// sampled on an even grid. The hosted tool runs a gated net (read arcs,
/// inhibitors, a capacity a firing can reach) on its stochastic engine; here
/// that is another tool, so such a net is refused by name.
pub(crate) fn simulate(args: &Value) -> Result<Value, String> {
    let doc = net_arg(args)?;
    let t_end = num_arg(args, "t_end", 10.0, 1e-9, MAX_T_END)?;
    let n = num_arg(args, "points", 21.0, 2.0, 200.0)? as usize;
    let net = petri_net(&doc);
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
    let start = net.set_state(None);
    let all = net.set_rates(Some(&rates));
    let problem =
        ode::Problem::new(net, start, [0.0, t_end], all).map_err(|e| format!("simulate: {e}"))?;
    let sol = ode::solve(&problem, &methods::tsit5(), &ode::Options::default_opts());
    let times: Vec<f64> = (0..n).map(|i| t_end * i as f64 / (n - 1) as f64).collect();
    let (mut finals, mut series) = (Map::new(), Map::new());
    for p in &sol.state_labels {
        let ys = sol.get_variable(p);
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
