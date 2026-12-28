//! What the server says around a tool's answer: the same finding in plain words
//! (`in_plain_words`), the terms it uses (`glossary`) and, on `info` and
//! `edit`, the net read back (pflow-xyz `cmd/webserver/mcp_plain.go`,
//! `mcp_glossary.go` and `mcp_readback.go`).
//!
//! These are added fields. No field an engine filled is touched, and none of
//! them is ever the reason an answer is cut or a call fails: one with no room
//! goes without. The room is the hosted server's, so both say the same of the
//! same net.

use serde_json::{json, Map, Value};

use super::plain::{self, Ask, Law, Search, Vocabulary, Words};
use super::{engines, guards, ontology, readback};
use crate::bundle::text::json as go_json;
use crate::net::net_arg;

/// What a tool's own answer may take: the hosted 60 KB, less the room its
/// provenance record needs.
const ANSWER_BYTES: usize = (60 << 10) - 2048;
/// An answer that uses more terms names the first ones.
const GLOSSARY_MOST: usize = 6;

/// The concept each top-level field of an answer is about, in the order they
/// are listed.
const FIELD_TERMS: &[(&str, &[(&str, &str)])] = &[
    (
        "reachability",
        &[
            ("deadlocks", "deadlock"),
            ("bounded", "bounded"),
            ("live", "liveness"),
            ("states", "reachability-graph"),
        ],
    ),
    (
        "invariants",
        &[
            ("p_invariants", "p-invariant"),
            ("conservative", "conservation-law"),
            ("structurally_bounded", "bounded"),
        ],
    ),
    ("incidence", &[("matrix", "incidence-matrix")]),
    (
        "fire",
        &[
            ("marking", "marking"),
            ("enabled", "enabled"),
            ("fired", "firing-rule"),
        ],
    ),
    (
        "info",
        &[
            ("marking", "marking"),
            ("enabled", "enabled"),
            ("places", "place"),
            ("transitions", "transition"),
            ("arcs", "arc"),
        ],
    ),
    (
        "simulate",
        &[("rates", "mass-action-kinetics"), ("engine", "ode")],
    ),
    ("sde", &[("final_sd", "sde")]),
    ("cid", &[("cid", "cid")]),
];

/// The concept a property kind is about; the others have none.
fn kind_term(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "deadlock-free" => "deadlock",
        "bounded" => "bounded",
        "live" | "l4-live" => "liveness",
        "reachable" | "unreachable" => "reachability-graph",
        "conserves" => "conservation-law",
        _ => return None,
    })
}

/// One tool's answer with all of it, or its refusal.
pub(crate) fn answer(tool: &str, args: &Value) -> Result<Value, String> {
    // Not a tool, so not in TOOLS: the words for an answer the caller has from
    // the engine itself (the npm package's `reachability` over a loaded net).
    if tool == "words_around" {
        let of = args["tool"].as_str().unwrap_or("");
        let vocab = vocabulary(of, &args["args"])?;
        return Ok(with_words(
            of,
            &args["args"],
            &vocab,
            args["answer"].clone(),
        ));
    }
    // Not a tool either: where a model with guards goes, for the refusals of the
    // package's own tools (`load_net`), which read a net without this crate.
    if tool == "guard_next" {
        return Ok(guards::token_model_next().into());
    }
    // a vocabulary that cannot be read is refused before the tool runs
    let vocab = vocabulary(tool, args)?;
    let out = match tool {
        "verify" => engines::verify(args)?,
        "info" => info(args, &vocab)?,
        "edit" => edit(args)?,
        _ => crate::call(tool, args)?,
    };
    Ok(with_words(tool, args, &vocab, out))
}

/// The names a caller gives the net's parts, for the tools that take them.
fn vocabulary(tool: &str, args: &Value) -> Result<Option<Vocabulary>, String> {
    let takes = matches!(tool, "verify" | "reachability" | "invariants" | "info");
    match args.get("vocabulary").filter(|v| takes && !v.is_null()) {
        Some(v) => plain::read_vocabulary(v)
            .map(Some)
            .map_err(|e| format!("vocabulary: {e}")),
        None => Ok(None),
    }
}

fn with_words(tool: &str, args: &Value, vocab: &Option<Vocabulary>, mut out: Value) -> Value {
    if !out.is_object() {
        return out;
    }
    if let Some(words) = in_plain_words(tool, args, vocab, &out) {
        add(&mut out, "in_plain_words", words);
    }
    if let Some(terms) = glossary(tool, args, &out) {
        add(&mut out, "glossary", terms);
    }
    out
}

/// Adds a field if the answer still fits with it.
fn add(out: &mut Value, key: &str, v: Value) -> bool {
    if out.get(key).is_some_and(|old| !old.is_null()) {
        return false;
    }
    out[key] = v;
    let fits = go_json(out).len() <= ANSWER_BYTES;
    if !fits {
        out.as_object_mut().map(|m| m.remove(key));
    }
    fits
}

fn in_plain_words(
    tool: &str,
    args: &Value,
    vocab: &Option<Vocabulary>,
    out: &Value,
) -> Option<Value> {
    if !matches!(tool, "verify" | "reachability" | "invariants") {
        return None;
    }
    let table = plain::table().ok()?;
    let none = Vocabulary::default();
    let vocab = vocab.as_ref().unwrap_or(&none);
    let words = Words::new(table, &net_arg(args).ok()?, vocab).ok()?;
    let int = |key: &str| out[key].as_i64().unwrap_or(0);
    let list = |key: &str| out[key].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let ask = Ask {
        words: &words,
        states: int("state_count"),
        goal: "",
    };
    let answers: Vec<String> = match tool {
        "verify" => list("verdicts")
            .iter()
            .map(|v| match table.verdict(v, &ask) {
                Some(a) => table.say(&a),
                // a kind the table does not know: the engine's own line, never
                // a guess
                None => v["detail"].as_str().unwrap_or("").to_string(),
            })
            .collect(),
        "reachability" => {
            let search = Search {
                states: int("states"),
                complete: out["complete"] == true,
                endless: out["bounded"] == false,
                stops: int("deadlocks"),
                never: list("dead_transitions")
                    .iter()
                    .filter_map(|t| t.as_str().map(String::from))
                    .collect(),
            };
            vec![table.say(&table.searched(&search, &ask))]
        }
        // kind t has no p_truncated: runs that come back to where they began,
        // which no sentence here is about
        _ => {
            let truncated = out["p_truncated"].as_bool()?;
            let laws: Vec<Law> = list("p_invariants").iter().map(Law::read).collect();
            vec![table.say(&table.totals(&laws, truncated, &ask))]
        }
    };
    (!answers.is_empty()).then(|| json!({"answers": answers, "about": table.model_note}))
}

/// The terms an answer states something in, with where each is explained. They
/// are read from the fields the tool writes, never from a name a person gave.
fn glossary(tool: &str, args: &Value, out: &Value) -> Option<Value> {
    let slugs: Vec<&str> = if tool == "verify" {
        let kinds = args["properties"].as_array()?.iter();
        kinds
            .filter_map(|p| kind_term(p["kind"].as_str()?))
            .collect()
    } else {
        let (_, fields) = FIELD_TERMS.iter().find(|(t, _)| *t == tool)?;
        fields
            .iter()
            .filter(|(field, _)| out.get(field).is_some_and(|v| !v.is_null()))
            .map(|(_, term)| *term)
            .collect()
    };
    let cat = ontology::load().ok()?;
    let mut seen = vec![];
    let mut terms = vec![];
    for slug in slugs {
        if terms.len() == GLOSSARY_MOST || seen.contains(&slug) {
            continue;
        }
        seen.push(slug);
        if let Some(c) = cat.concept(slug) {
            terms.push(json!({"label": c.label, "term": c.iri}));
        }
    }
    (!terms.is_empty()).then(|| terms.into())
}

/// `info`, with the net read back when it is asked for.
fn info(args: &Value, vocab: &Option<Vocabulary>) -> Result<Value, String> {
    let mut out = crate::call("info", args)?;
    let asked = match args.get("read_back") {
        None => false,
        Some(v) => v.as_bool().ok_or("read_back: true or false")?,
    };
    let scenario = match args.get("scenario") {
        None => None,
        list => Some(engines::string_list(list, "scenario")?),
    };
    if !asked && scenario.is_none() {
        return Ok(out);
    }
    let doc = net_arg(args)?;
    let mut opt = readback::Options {
        scenario,
        ..Default::default()
    };
    if let Some(v) = vocab {
        let words = Words::new(plain::table()?, &doc, v)?;
        (opt.places, opt.steps) = (words.places, words.steps);
    }
    let rb = readback::read(&doc, &opt)?;
    // The words were asked for: on a net whose listing fills the answer, the
    // listing makes room.
    if go_json(&out).len() + go_json(&rb).len() > ANSWER_BYTES - 64 {
        let listing = [
            "places",
            "transitions",
            "arcs",
            "marking",
            "enabled",
            "description",
        ];
        if let Some(m) = out.as_object_mut() {
            m.retain(|k, _| !listing.contains(&k.as_str()));
        }
        out["listing_omitted"] = json!("the listing and the read-back do not fit in one answer; pflow_info without read_back returns the listing");
    }
    add_read_back(&mut out, rb);
    Ok(out)
}

/// `edit`, with what the net now says.
fn edit(args: &Value) -> Result<Value, String> {
    let mut out = crate::call("edit", args)?;
    // a net the engines refuse has nothing to say, as on the server
    let doc: Option<Map<String, Value>> = net_arg(&json!({"net": out["net"]}))
        .ok()
        .filter(|doc| guards::refusal(doc).is_none());
    if let Some(rb) = doc.and_then(|doc| readback::read(&doc, &readback::Options::default()).ok()) {
        add_read_back(&mut out, rb);
    }
    Ok(out)
}

/// Puts a read-back on an answer as far as there is room: whole, or its words
/// alone, or only a line saying it was left out.
fn add_read_back(out: &mut Value, rb: Value) {
    let words = json!({"text": rb["text"], "note": rb["note"], "left_out": {"scenario": 1, "can_happen": 1}});
    if !add(out, "read_back", rb) && !add(out, "read_back", words) {
        add(
            out,
            "read_back_omitted",
            json!("the net fills this answer; pflow_info with read_back returns the words"),
        );
    }
}
