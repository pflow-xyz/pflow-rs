//! The rewrite on the editor's JSON-LD: go-pflow's `rewrite/document.go`,
//! writing the same document so the two seal to the same CID.

use serde::Serialize;
use serde_json::{json, Map, Value};

use pflow_core::PetriNet;

use crate::{check_rewrite, rewrite, Check, Mapping, Report, RewriteError, Rewritten};

/// The rewritten net in the editor's JSON-LD, its CID, and the rewrite's
/// mapping, report and check.
#[derive(Debug, Clone, Serialize)]
pub struct DocumentResult {
    pub net: Value,
    pub cid: String,
    pub original_cid: String,
    pub mapping: Mapping,
    pub report: Report,
    pub check: Check,
}

/// Reads a JSON-LD net document with pflow-core's port of go-pflow's parser.
pub fn net_from_document(doc: &Value) -> Result<PetriNet, RewriteError> {
    let raw = serde_json::to_vec(doc)
        .map_err(|e| RewriteError::Unsupported(format!("rewrite: the net is not JSON: {e}")))?;
    pflow_core::from_json(&raw)
        .map_err(|e| RewriteError::Unsupported(format!("rewrite: the net cannot be read: {e}")))
}

fn seal(doc: &Value) -> Result<String, RewriteError> {
    let raw = serde_json::to_vec(doc).map_err(|e| RewriteError::Unsupported(e.to_string()))?;
    pflow_tokenmodel::compute_cid(&raw)
        .map(|(cid, _)| cid)
        .map_err(|e| {
            RewriteError::Unsupported(format!("rewrite: the rewritten net does not seal: {e}"))
        })
}

/// Rewrites a net in the editor's JSON-LD and checks the rewrite at
/// `max_states`. The document keeps everything the original says about its
/// places and transitions and replaces its arcs, written per transition in id
/// order (ordinary inputs, then outputs, by place id) as
/// `{"@type": "Arrow", source, target, weight: [w]}`; a complement place is
/// `{"@type": "Place", initial: [k - m0], x, y}`, 40 right of and below its
/// place; the top-level `@id` is dropped. A net with no read or inhibitor arc
/// comes back unchanged.
pub fn rewrite_document(doc: &Value, max_states: usize) -> Result<DocumentResult, RewriteError> {
    let orig = net_from_document(doc)?;
    let res = rewrite(&orig)?;
    let out = document(doc, &res);
    let cid = seal(&out)?;
    let original_cid = seal(doc).unwrap_or_default();
    let check = check_rewrite(&orig, &res.net, max_states);
    Ok(DocumentResult {
        net: out,
        cid,
        original_cid,
        mapping: res.mapping,
        report: res.report,
        check,
    })
}

/// A coordinate as an integer when it is whole, as JSON and every pflow
/// reader would write it.
fn number(f: f64) -> Value {
    if f == f.trunc() && f.abs() < (1u64 << 53) as f64 {
        json!(f as i64)
    } else {
        json!(f)
    }
}

fn scalar_of(v: &[f64]) -> i64 {
    v.first().copied().unwrap_or(0.0) as i64
}

/// `orig` with `res` written into it (see [`rewrite_document`]).
pub fn document(orig: &Value, res: &Rewritten) -> Value {
    let mut out = orig.clone();
    if !res.report.changed {
        return out;
    }
    let Some(obj) = out.as_object_mut() else {
        return out;
    };
    obj.remove("@id");
    if !obj.get("places").is_some_and(Value::is_object) {
        obj.insert("places".into(), Value::Object(Map::new()));
    }
    let places = obj
        .get_mut("places")
        .and_then(Value::as_object_mut)
        .expect("places");
    for c in res.mapping.complements.keys() {
        let p = &res.net.places[c];
        places.insert(
            c.clone(),
            json!({"@type": "Place", "initial": [scalar_of(&p.initial)], "x": number(p.x), "y": number(p.y)}),
        );
    }
    let arcs: Vec<Value> = res
        .net
        .arcs
        .iter()
        .map(|a| {
            let mut arc = json!({"@type": "Arrow", "source": a.source, "target": a.target, "weight": [scalar_of(&a.weight)]});
            if a.inhibit_transition {
                arc["inhibitTransition"] = json!(true);
            }
            arc
        })
        .collect();
    obj.insert("arcs".into(), Value::Array(arcs));
    out
}
