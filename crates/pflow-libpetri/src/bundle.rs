//! `libpetri_compose`: a pflow `PetriNetBundle` composed through libpetri.
//!
//! The answer is the composed pflow net plus witnesses: the libpetri verifier
//! on the composite, and a cross-check against pflow's own `bundle_net` /
//! `bundle_prove` (same shape_cid; do the two engines agree). No model is
//! called anywhere: this is plain Rust over the bundle.

use std::collections::BTreeMap;

use pflow_compose::{resolve_lowering, Bundle, Endpoint, LinkKind, Subnet};
use serde_json::{json, Value};

use crate::compose::{compose, ComposeOptions, Link, PartIn};
use crate::witness::{self, WitnessSpec};

fn net_id(id: &str) -> String {
    id.replace(':', "~")
}

fn shape(doc: &Value) -> String {
    pflow_canon::shape_cid(&doc.to_string()).unwrap_or_else(|e| format!("err:{e}"))
}

fn cid(doc: &Value) -> Option<String> {
    pflow_hosted::call("cid", &json!({ "net": doc }))
        .ok()
        .and_then(|v| v["cid"].as_str().map(String::from))
}

/// `(subnet, element, is_place)` an endpoint names.
fn element(b: &Bundle, e: &Endpoint) -> Result<(String, String, bool), String> {
    let s: &Subnet = b
        .subnet_by_id(&e.subnet)
        .ok_or_else(|| format!("unknown subnet {:?}", e.subnet))?;
    if !e.port.is_empty() {
        let port = s
            .port_by_id(&e.port)
            .cloned()
            .or_else(|| s.derived_ports().into_iter().find(|p| p.id == e.port))
            .ok_or_else(|| format!("subnet {:?} has no port {:?}", e.subnet, e.port))?;
        return Ok(if port.is_transition() {
            (e.subnet.clone(), net_id(&port.transition), false)
        } else {
            (e.subnet.clone(), net_id(&port.place), true)
        });
    }
    if !e.place.is_empty() {
        return Ok((e.subnet.clone(), net_id(&e.place), true));
    }
    if !e.transition.is_empty() {
        return Ok((e.subnet.clone(), net_id(&e.transition), false));
    }
    Err(format!(
        "endpoint on {:?} names no port, place or transition",
        e.subnet
    ))
}

#[derive(Debug, Clone, Default)]
pub struct BundleOptions {
    pub compose: ComposeOptions,
    /// Properties to run on the libpetri verifier. `None` = deadlock freedom and
    /// the bounds pflow's own `bundle_prove` certified.
    pub witness: Option<WitnessSpec>,
    /// Skip the verifier witness (it needs z3).
    pub no_witness: bool,
    /// libpetri timing for transitions, `part -> transition -> spec`. A pflow
    /// document has no timing; this is how a composition gets any.
    pub timing: BTreeMap<String, BTreeMap<String, crate::bridge::TimingSpec>>,
}

pub fn compose_bundle(bundle: &Value, opts: &BundleOptions) -> Result<Value, String> {
    let b: Bundle = serde_json::from_value(bundle.clone()).map_err(|e| format!("bundle: {e}"))?;
    if b.subnets.is_empty() {
        return Err("bundle: no subnets".into());
    }
    let res = b.validate();
    if !res.valid {
        return Err(b.must_validate().unwrap_err());
    }

    // Each subnet as a pflow net: the identity flatten of a bundle holding just it.
    let mut parts = vec![];
    for s in &b.subnets {
        let single = json!({
            "@context": "https://pflow.xyz/schema", "@type": "PetriNetBundle",
            "name": s.id, "subnets": [serde_json::to_value(s).map_err(|e| e.to_string())?], "links": []
        });
        let ans = pflow_hosted::call("bundle_net", &json!({ "bundle": single }))
            .map_err(|e| format!("subnet {:?}: {e}", s.id))?;
        if ans["ok"] != json!(true) {
            return Err(format!(
                "subnet {:?} is not a pflow net: {}",
                s.id, ans["unrepresentable"]
            ));
        }
        parts.push(PartIn {
            id: s.id.clone(),
            doc: ans["net"].clone(),
            timing: opts.timing.get(&s.id).cloned().unwrap_or_default(),
        });
    }

    let mut links = vec![];
    for l in &b.links {
        let (f, t) = (element(&b, &l.from)?, element(&b, &l.to)?);
        let r = |x: &(String, String, bool)| (x.0.clone(), x.1.clone());
        match l.kind {
            LinkKind::Token | LinkKind::Data => links.push(Link::Fuse { a: r(&f), b: r(&t) }),
            LinkKind::Event => links.push(Link::Event { a: r(&f), b: r(&t) }),
            LinkKind::Guard => {
                let low = resolve_lowering(l)?;
                if low.strategy != "structural" {
                    return Err(format!("guard link {:?}: {:?} lowers to a guard expression, which libpetri cannot hold", l.id, l.condition));
                }
                let read = match (low.read, low.inhibit) {
                    (1, 0) => true,
                    (0, 1) => false,
                    (rd, ih) => {
                        return Err(format!(
                            "guard link {:?} ({:?}) needs a read threshold {rd} / inhibitor threshold {ih}; libpetri's tests are 'at least one token' and 'none'",
                            l.id, l.condition
                        ))
                    }
                };
                links.push(Link::Guard {
                    transition: r(&f),
                    place: r(&t),
                    read,
                });
            }
        }
    }

    let name = if b.name.is_empty() {
        "composition"
    } else {
        b.name.as_str()
    };
    let comp = compose(name, &parts, &links, &opts.compose).map_err(|e| e.to_string())?;

    // Cross-check against pflow's own flatten.
    let theirs = pflow_hosted::call("bundle_net", &json!({ "bundle": bundle })).ok();
    let their_net = theirs
        .as_ref()
        .filter(|a| a["ok"] == json!(true))
        .map(|a| a["net"].clone());
    let (mine_shape, their_shape) = (shape(&comp.doc), their_net.as_ref().map(shape));
    let cross = json!({
        "pflow_bundle_net": their_net.is_some(),
        "libpetri_shape_cid": mine_shape,
        "pflow_shape_cid": their_shape,
        "same_shape": their_shape.as_deref() == Some(mine_shape.as_str()),
    });

    // pflow's own proof, for the side-by-side and for the bounds to witness.
    let prove = pflow_hosted::call("bundle_prove", &json!({ "bundle": bundle })).ok();
    let mut spec = opts.witness.clone().unwrap_or_else(|| WitnessSpec {
        deadlock_free: true,
        ..Default::default()
    });
    if opts.witness.is_none() {
        if let (Some(p), Some(a)) = (&prove, &theirs) {
            let flat_to_part = |flat: &str| -> Option<String> {
                let want = net_id(flat);
                a["members"]["places"]
                    .as_object()?
                    .iter()
                    .find(|(k, _)| net_id(k) == want)
                    .and_then(|(_, v)| v.get(0)?.as_str().map(String::from))
            };
            if let Some(cert) = p["claims"]
                .as_array()
                .and_then(|c| c.iter().find(|c| c["id"] == "bounded"))
                .and_then(|c| c["certificate"]["places"].as_object())
            {
                for (flat, v) in cert {
                    if let (Some(bound), Some(member)) = (v["bound"].as_u64(), flat_to_part(flat)) {
                        if let Some(mine) = comp.places.get(&member) {
                            spec.bounds.insert(mine.clone(), bound as usize);
                        }
                    }
                }
            }
        }
    }
    let wit = if opts.no_witness {
        json!({"engine": "libpetri", "skipped": true})
    } else {
        witness::run(&comp.bridged, &spec)
    };

    // Agreement on deadlock freedom (pflow: exhaustive; libpetri: no quiescent marking holds a token).
    let pflow_dl = prove
        .as_ref()
        .and_then(|p| p["claims"].as_array())
        .and_then(|c| c.iter().find(|c| c["id"] == "deadlock_free"))
        .map(|c| c["status"].clone());
    let lp_dl = wit["results"]
        .as_array()
        .and_then(|r| r.iter().find(|x| x["property"] == "deadlock_free"))
        .map(|x| x["verdict"].clone());
    let agreement = json!({
        "deadlock_free": {"pflow_bundle_prove": pflow_dl, "libpetri": lp_dl,
            "note": "libpetri's DeadlockFree is violated by a quiescent marking that still holds a token; the empty marking is not a violation (pflow counts it as dead)"},
    });

    let mut residue = serde_json::to_value(&comp.bridged.residue).map_err(|e| e.to_string())?;
    residue.as_object_mut().map(|o| {
        o.remove("header");
        o.remove("places");
        o.remove("transitions");
        o.remove("arcs");
    });
    Ok(json!({
        "ok": true,
        "net": comp.doc,
        "cid": cid(&comp.doc),
        "shape_cid": mine_shape,
        "operators": comp.operators,
        "places": comp.places,
        "transitions": comp.transitions,
        "residue": residue,
        "cross_check": cross,
        "witness": wit,
        "agreement": agreement,
    }))
}

/// `libpetri_bridge`: a pflow net held as a libpetri net. Reports what the
/// libpetri net is, what stayed in the residue, and the round trip back.
pub fn bridge_net(
    doc: &Value,
    lenient: bool,
    encode_capacity: bool,
    timing: BTreeMap<String, crate::bridge::TimingSpec>,
) -> Result<Value, String> {
    use crate::bridge::{to_libpetri, to_pflow, Options};
    let opts = Options {
        lenient,
        defer_capacity: encode_capacity,
        timing,
    };
    let mut b = to_libpetri(doc, &opts).map_err(|e| e.to_string())?;
    if encode_capacity {
        b = crate::capacity::encode_capacity(&b).map_err(|e| e.to_string())?;
    }
    let back = to_pflow(&b).map_err(|e| e.to_string())?;
    let same_doc = &back == doc;
    let (c0, c1) = (cid(doc), cid(&back));
    let places: Vec<&str> = b.net.places().iter().map(|p| p.name()).collect();
    let transitions: Vec<Value> = b
        .net
        .transitions()
        .iter()
        .map(|t| {
            json!({
                "name": t.name(),
                "inputs": t.input_specs().iter().map(|i| i.place_name()).collect::<Vec<_>>(),
                "inhibitors": t.inhibitors().iter().map(|i| i.place.name()).collect::<Vec<_>>(),
                "reads": t.reads().iter().map(|i| i.place.name()).collect::<Vec<_>>(),
                "timing": serde_json::to_value(crate::bridge::TimingSpec::from(*t.timing())).unwrap_or(Value::Null),
            })
        })
        .collect();
    let mut residue = serde_json::to_value(&b.residue).map_err(|e| e.to_string())?;
    residue.as_object_mut().map(|o| {
        o.remove("header");
        o.remove("places");
        o.remove("transitions");
        o.remove("arcs");
    });
    Ok(json!({
        "ok": true,
        "libpetri": {"places": places, "transitions": transitions, "marking": b.marking},
        "residue": residue,
        "round_trip": {
            "same_document": same_doc,
            "cid": c0, "cid_after": c1, "same_cid": c0 == c1,
            "shape_cid": shape(doc), "shape_cid_after": shape(&back), "same_shape_cid": shape(doc) == shape(&back),
        },
        "exact": b.residue.approximations.is_empty(),
        "approximations": b.residue.approximations,
    }))
}
