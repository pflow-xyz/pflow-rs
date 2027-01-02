//! `design_cid`: an identity for a net as its author named it.
//!
//! It sits between the two others. The document `cid` changes when a box is
//! moved or two arcs are listed the other way round, which change nothing
//! about the net. `shape_cid` survives those, and survives renaming too, so a
//! net whose `sell` and `release` have swapped names keeps its `shape_cid`.
//! `design_cid` drops the layout and the order of the arcs and keeps the
//! names: two nets have the same one exactly when they have the same places,
//! transitions and arcs under the same ids, with the same numbers, guards,
//! roles, rates, labels and colours (up to a SHA-256 collision).
//!
//! With names kept there is nothing to search for: sorting by id is already a
//! canonical order. Colours are named too, so they are sorted as well, and every
//! vector's entries move with them. The net is read by
//! [`ShapeNet::from_shape_a`], so both identities read a document the same way.
//! The definition is `docs/design-cid.md`.

use serde_json::Value;

use crate::encode::{cid_of, cmp_vec, json_string, num, num_vec};
use crate::net::{normalize, number, section, Node, ShapeNet};
use crate::{Error, Result};

/// The version of the design definition, written into the canonical form as
/// `"v"`. A change to what the design includes, or to how it is written, is a
/// new version (and a new `design_cid` for every net).
pub const DESIGN_VERSION: u32 = 1;

/// The one colour of a net that lists none (pflow-xyz `net.schema.json`).
const DEFAULT_TOKEN: &str = "https://pflow.xyz/tokens/black";

/// A net's canonical design and its CID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Design {
    /// The canonical JSON text that is hashed.
    pub design: String,
    /// `cid_of(design)`.
    pub design_cid: String,
}

/// The `design_cid` of a Shape A document given as JSON text.
pub fn design_cid(json: &str) -> Result<String> {
    design_json(json).map(|d| d.design_cid)
}

/// The canonical design and `design_cid` of a Shape A document given as JSON
/// text.
pub fn design_json(json: &str) -> Result<Design> {
    let doc: Value = serde_json::from_str(json).map_err(|e| Error(format!("not JSON: {e}")))?;
    design(&doc)
}

/// The canonical design and `design_cid` of a parsed Shape A document.
///
/// ```text
/// {"arcs":[[source,target,inhibit,[w…]],…],
///  "places":{id:{"capacity":[…],"initial":[…],"label":text|null},…},
///  "token":[colour,…],
///  "transitions":{id:{"guard":text|null,"label":text|null,"rate":n,"role":name},…},
///  "v":1}
/// ```
///
/// Ids are sorted by code point; `arcs` by (source, target, inhibit, weight),
/// parallel arcs kept; `token` by name, entry `i` of every vector counting
/// colour `i` of the sorted list. Refused: whatever has no shape, and a `label`, `rate`
/// or `token` that is not what the net schema says it is.
pub fn design(doc: &Value) -> Result<Design> {
    let net = ShapeNet::from_shape_a(doc).map_err(|e| {
        // The reader's refusals of a composition or plan name shape_cid.
        Error(e.0.replace("has no shape: shape_cid", "has no design: design_cid"))
    })?;
    let obj = doc.as_object().expect("from_shape_a read an object");
    // The reader numbers nodes in the order `section` lists them.
    let places = section(obj, "places")?;
    let transitions = section(obj, "transitions")?;
    let listed = tokens(obj.get("token"))?;
    // by_name[i]: where the i-th colour by name was listed. The sort is stable,
    // so colours that share a name keep their listed order.
    let mut by_name: Vec<usize> = (0..listed.len()).collect();
    by_name.sort_by_key(|&i| listed[i]);
    let recolour = |v: &[f64]| -> Vec<f64> {
        // Entries past the named colours have no name to sort by: they stay.
        let from = |i: usize| by_name.get(i).copied().unwrap_or(i);
        let n = v.len().max(by_name.len());
        normalize(
            (0..n)
                .map(|i| v.get(from(i)).copied().unwrap_or(0.0))
                .collect(),
        )
    };

    let mut ps = Vec::with_capacity(places.len());
    for ((id, p), read) in places.iter().zip(&net.places) {
        ps.push((
            id.as_str(),
            format!(
                "{}:{{\"capacity\":{},\"initial\":{},\"label\":{}}}",
                json_string(id),
                num_vec(&recolour(&read.capacity)),
                num_vec(&recolour(&read.initial)),
                label("place", id, p)?,
            ),
        ));
    }
    let mut ts = Vec::with_capacity(transitions.len());
    for (id, t) in &transitions {
        let text = |k: &str| t.get(k).and_then(Value::as_str);
        let guard = match text("guard").map(str::trim) {
            None | Some("") => "null".to_string(),
            Some(g) => json_string(g),
        };
        ts.push((
            id.as_str(),
            format!(
                "{}:{{\"guard\":{},\"label\":{},\"rate\":{},\"role\":{}}}",
                json_string(id),
                guard,
                label("transition", id, t)?,
                num(rate(id, t)?),
                json_string(text("role").unwrap_or("default")),
            ),
        ));
    }
    ps.sort_unstable();
    ts.sort_unstable();

    let name = |n: Node| match n {
        Node::Place(p) => places[p].0.as_str(),
        Node::Transition(t) => transitions[t].0.as_str(),
    };
    let mut arcs: Vec<(&str, &str, u8, Vec<f64>)> = net
        .arcs
        .iter()
        .map(|a| {
            (
                name(a.source),
                name(a.target),
                a.inhibit as u8,
                recolour(&a.weight),
            )
        })
        .collect();
    arcs.sort_by(|a, b| {
        (a.0, a.1, a.2)
            .cmp(&(b.0, b.1, b.2))
            .then_with(|| cmp_vec(&a.3, &b.3))
    });
    let arcs: Vec<String> = arcs
        .iter()
        .map(|a| {
            format!(
                "[{},{},{},{}]",
                json_string(a.0),
                json_string(a.1),
                a.2,
                num_vec(&a.3)
            )
        })
        .collect();
    let token: Vec<String> = by_name.iter().map(|&i| json_string(listed[i])).collect();
    let join = |v: Vec<(&str, String)>| v.into_iter().map(|(_, s)| s).collect::<Vec<_>>().join(",");

    let design = format!(
        "{{\"arcs\":[{}],\"places\":{{{}}},\"token\":[{}],\"transitions\":{{{}}},\"v\":{}}}",
        arcs.join(","),
        join(ps),
        token.join(","),
        join(ts),
        DESIGN_VERSION
    );
    let design_cid = cid_of(design.as_bytes());
    Ok(Design { design, design_cid })
}

/// A node's label, or `null` when it has none or it only repeats the id.
/// Labels are names: in a net whose ids are `p0`, `t0`, … they are the only
/// ones.
fn label(kind: &str, id: &str, node: &Value) -> Result<String> {
    match node.get("label") {
        None | Some(Value::Null) => Ok("null".into()),
        Some(Value::String(s)) if s.trim().is_empty() || s.trim() == id => Ok("null".into()),
        Some(Value::String(s)) => Ok(json_string(s.trim())),
        Some(_) => Err(Error(format!("{kind} {id:?}: label is not a string"))),
    }
}

/// A transition's mass-action rate; missing means 1.
fn rate(id: &str, t: &Value) -> Result<f64> {
    match t.get("rate") {
        None | Some(Value::Null) => Ok(1.0),
        Some(v) => {
            number(v).ok_or_else(|| Error(format!("transition {id:?}: rate is not a number")))
        }
    }
}

/// The colours as listed (entry `i` of every vector counts colour `i`).
/// Missing means one black token; an empty list is kept as one.
fn tokens(v: Option<&Value>) -> Result<Vec<&str>> {
    match v {
        None | Some(Value::Null) => Ok(vec![DEFAULT_TOKEN]),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| {
                x.as_str()
                    .ok_or_else(|| Error("token holds a non-string".into()))
            })
            .collect(),
        Some(_) => Err(Error("token is not an array".into())),
    }
}
