//! `bundle_parts` joined to the ontology: pflow-xyz `cmd/webserver/mcp_parts.go`.
//! This port's catalog builds every part; what a part is called in everyday
//! words, the book chapters that cover it, the term that names it and the CID
//! of its net come from the vendored ontology copy (`learn::ontology`). Its
//! law is in both, and the tests refuse a difference.

use serde_json::{json, Map, Value};

use super::read::{self, Kind};
use super::{parts, text::quote};
use crate::learn::{catalog, ontology};

const TOOL: &str = "pflow_bundle_parts";
const KINDS: &[(&str, Kind)] = &[
    ("instances", Kind::Any),
    ("links", Kind::Any),
    ("find", Kind::Str),
];

/// The catalog note about the joined fields, vendored with the lessons.
fn names_note() -> &'static str {
    static NOTE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NOTE.get_or_init(|| {
        let raw = include_str!("../../vendor/pflow-xyz/tutorial_lessons.json");
        serde_json::from_str::<Value>(raw)
            .ok()
            .and_then(|v| v["parts_names"].as_str().map(String::from))
            .unwrap_or_default()
    })
}

fn term(id: &str) -> Result<&'static ontology::Part, String> {
    ontology::load()?.part(id).ok_or_else(|| {
        format!(
            "the part {} has no term in the vendored ontology",
            quote(id)
        )
    })
}

/// Every part with what the ontology says about it.
fn joined() -> Result<Value, String> {
    let mut out = parts::catalog_view();
    for entry in out["parts"].as_array_mut().into_iter().flatten() {
        let p = term(entry["part"].as_str().unwrap_or(""))?;
        entry["term"] = json!(p.iri);
        entry["names"] = json!(p.names);
        entry["net_cid"] = json!(p.cid);
        if !p.chapters.is_empty() {
            entry["chapters"] = json!(p.chapters);
        }
    }
    out["note"] = json!(format!(
        "{} {}",
        out["note"].as_str().unwrap_or(""),
        names_note()
    ));
    Ok(out)
}

fn find(phrase: &str) -> Result<Value, String> {
    if phrase.trim().is_empty() || phrase.len() > 200 {
        return Err(format!("{TOOL}: find: 1 to 200 characters of plain words, such as \"approval desk\"; with no arguments the tool returns the whole catalog"));
    }
    let all = joined()?;
    let entries = all["parts"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut found = vec![];
    for m in ontology::load()?.find(phrase) {
        let Some(entry) = entries.iter().find(|e| e["part"] == m.part.id.as_str()) else {
            continue;
        };
        let mut entry = entry.clone();
        entry["matched"] = json!({"label": m.label, "exact": m.exact, "words": m.words, "words_not_matched": m.missing});
        entry["net"] = catalog::net_by_cid(&m.part.cid).ok_or_else(|| {
            format!(
                "the catalog has no net {} for part {}",
                m.part.cid, m.part.id
            )
        })?;
        found.push(entry);
    }
    let note = if found.is_empty() {
        format!("No part's title or everyday names has these words, which does not mean the catalog has nothing like it. It has {}; with no arguments the tool returns each with its everyday names.", parts::ids().join(", "))
    } else {
        format!("Found by the words of `find` in each part's title and everyday names, not by meaning: `matched` says which label had them and which words no label had. `net` is the part at its defaults and seals to `net_cid`; `instances` [{{part}}] puts it in a composition. {}", names_note())
    };
    Ok(json!({"find": phrase, "parts": found, "note": note}))
}

/// Which term each instance is. The CID and the law are the part's at its
/// defaults, so an instance with its own parameters gets neither: its laws are
/// the constraints in its subnet.
fn instance_terms(instances: &[Value]) -> Result<Vec<Value>, String> {
    instances
        .iter()
        .map(|inst| {
            let part = inst["part"].as_str().unwrap_or("");
            let p = term(part)?;
            let mut row =
                json!({"id": inst["id"].as_str().unwrap_or(part), "part": part, "term": p.iri});
            if inst["params"].as_object().is_none_or(Map::is_empty) {
                row["net_cid"] = json!(p.cid);
                row["laws"] = json!(p.laws);
            }
            if !p.chapters.is_empty() {
                row["chapters"] = json!(p.chapters);
            }
            Ok(row)
        })
        .collect()
}

pub fn parts_tool(a: &Map<String, Value>) -> Result<Value, String> {
    read::check_args(TOOL, a, KINDS)?;
    // null is as good as absent
    let mut a: Map<String, Value> = a
        .iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if let Some(phrase) = a.remove("find") {
        if !a.is_empty() {
            return Err(format!("{TOOL}: find: looks a part up, and instances builds a composition; they are two calls. The part ids find returns go in instances"));
        }
        return find(phrase.as_str().unwrap_or(""));
    }
    let mut out = super::parts_tool(&a)?;
    if out.get("parts").is_some() {
        return joined();
    }
    out["terms"] = json!(instance_terms(
        a.get("instances")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    )?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part this port builds is the part the ontology and the catalog name:
    /// the same set, the same titles and laws, and a net that seals to the
    /// same CID.
    #[test]
    fn this_ports_parts_are_the_ontologys() {
        let cat = ontology::load().unwrap();
        let view = parts::catalog_view();
        let list = view["parts"].as_array().unwrap();
        assert_eq!(list.len(), cat.parts.len());
        for e in list {
            let id = e["part"].as_str().unwrap();
            let p = term(id).unwrap();
            assert_eq!(e["title"], json!(p.title), "{id}");
            let mut laws: Vec<&str> = e["laws"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect();
            laws.sort();
            assert_eq!(laws, p.laws, "{id}");
            let bundle =
                parts::open(&[json!({"id": id, "part": id})], &[]).unwrap()["bundle"].clone();
            let mut net =
                crate::call("bundle_net", &json!({"bundle": bundle})).unwrap()["net"].clone();
            net["name"] = json!(p.title);
            assert_eq!(
                crate::cid::seal(net.as_object().unwrap()).as_ref(),
                Ok(&p.cid),
                "{id}"
            );
            assert_eq!(catalog::net_by_cid(&p.cid), Some(net), "{id}");
        }
    }
}
