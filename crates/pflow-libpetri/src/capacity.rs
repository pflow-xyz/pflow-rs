//! A place capacity as a complement place.
//!
//! libpetri places are unbounded; a pflow capacity is a post-firing bound
//! (`tokens - in + out <= cap`, so a full place admits a self-loop). The
//! classical encoding is exact: for each bounded place `p` (capacity `c`) add
//! `p#cap` with `M0(p#cap) = c - M0(p)`, so that `p + p#cap = c` always, and let
//! each transition move `p#cap` by the opposite of what it does to `p`:
//!
//! * net change `k = out - in` on `p`; `k > 0`: consume `k` from `p#cap`
//!   (the transition is enabled only while `tokens(p#cap) >= k`, which is
//!   exactly `tokens(p) + k <= c`);
//! * `k = 0`: nothing (a self-loop on a full place stays enabled);
//! * `k = -1`: produce one token on `p#cap`;
//! * `k <= -2` is **refused**: a libpetri output names a place, not a count, so
//!   `p#cap` cannot be given two tokens at once.
//!
//! The pflow side is unchanged: [`crate::bridge::to_pflow`] leaves the
//! complement places out and writes the capacity back from the residue.

use std::collections::BTreeMap;

use libpetri_core::input::{exactly, one, In};
use libpetri_core::output::{and_places, out_place};
use libpetri_core::petri_net::PetriNet;
use libpetri_core::place::{Place, PlaceRef};
use libpetri_core::transition::Transition;

use crate::bridge::{out_places, Bridged, Unrepresentable};

pub fn complement_name(p: &str) -> String {
    format!("{p}#cap")
}

/// Adds a complement place for every capacity in `b.residue.capacities`.
pub fn encode_capacity(b: &Bridged) -> Result<Bridged, Unrepresentable> {
    let caps = &b.residue.capacities;
    if caps.is_empty() {
        return Ok(b.clone());
    }
    let mut why = vec![];
    let mut marking = b.marking.clone();
    let mut residue = b.residue.clone();
    for (p, c) in caps {
        let m0 = b.marking.get(p).copied().unwrap_or(0);
        if m0 > *c {
            why.push(format!(
                "place {p}: initial marking {m0} is over its capacity {c}"
            ));
            continue;
        }
        let q = complement_name(p);
        if c - m0 > 0 {
            marking.insert(q.clone(), c - m0);
        }
        residue.complements.insert(q, p.clone());
    }
    let mut rebuilt: Vec<Transition> = vec![];
    for t in b.net.transitions() {
        let outs: Vec<String> = match t.output_spec() {
            None => vec![],
            Some(o) => match out_places(o) {
                Ok(v) => v,
                Err(e) => {
                    why.push(format!("transition {:?}: {e}", t.name()));
                    continue;
                }
            },
        };
        let mut inputs: Vec<In> = t.input_specs().to_vec();
        let mut outputs: Vec<String> = outs.clone();
        for p in caps.keys() {
            let i: usize = t
                .input_specs()
                .iter()
                .filter(|s| s.place_name() == p)
                .map(|s| match s {
                    In::One { .. } => 1,
                    In::Exactly { count, .. } => *count,
                    _ => 0,
                })
                .sum();
            let o = usize::from(outs.iter().any(|x| x == p));
            let q = complement_name(p);
            let ql = Place::<()>::new(q.clone());
            if o > i {
                let k = o - i;
                inputs.push(if k == 1 { one(&ql) } else { exactly(k, &ql) });
            } else if i > o {
                if i - o == 1 {
                    outputs.push(q);
                } else {
                    why.push(format!(
                        "transition {:?} takes {} more tokens from {p} than it returns; the complement of its capacity would need an output of weight {}",
                        t.name(),
                        i - o,
                        i - o
                    ));
                }
            }
        }
        let mut tb = Transition::builder(t.name_arc().clone())
            .timing(*t.timing())
            .priority(t.priority())
            .inputs(inputs)
            .inhibitors(t.inhibitors().to_vec())
            .reads(t.reads().to_vec())
            .resets(t.resets().to_vec());
        match outputs.len() {
            0 => tb = tb.action(t.action().clone()),
            1 => {
                tb = tb
                    .output(out_place(&Place::<()>::new(outputs[0].clone())))
                    .action(libpetri_core::action::fork())
            }
            _ => {
                let refs: Vec<PlaceRef> =
                    outputs.iter().map(|p| PlaceRef::new(p.clone())).collect();
                let rr: Vec<&PlaceRef> = refs.iter().collect();
                tb = tb
                    .output(and_places(&rr))
                    .action(libpetri_core::action::fork());
            }
        }
        rebuilt.push(tb.build());
    }
    if !why.is_empty() {
        return Err(Unrepresentable(why));
    }
    let net = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut nb = PetriNet::builder(b.net.name().to_string());
        for p in b.net.places() {
            nb = nb.place(p.clone());
        }
        for q in residue.complements.keys() {
            nb = nb.place(PlaceRef::new(q.clone()));
        }
        for t in rebuilt {
            nb = nb.transition(t);
        }
        nb.build()
    }))
    .map_err(|e| {
        Unrepresentable(vec![format!(
            "libpetri refused the capacity encoding: {}",
            e.downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default()
        )])
    })?;
    let _: BTreeMap<String, usize> = BTreeMap::new();
    Ok(Bridged {
        net,
        marking,
        residue,
    })
}
