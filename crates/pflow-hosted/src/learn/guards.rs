//! A net with a guard, answered as pflow.xyz/mcp answers it (pflow-xyz #168,
//! `cmd/webserver/mcp_refusal.go`): no engine here evaluates a guard, so every
//! tool that would fire past one refuses the net, names the transition and says
//! which path does evaluate guards. `check` says so in `parse` and `edit` in
//! `warning`; `cid` and `export` still take the net, so a stored one opens.
//!
//! The one sentence of the refusal that states what pflow offers is
//! `status.json`'s, vendored from pflow-xyz as the server reads it. The words
//! around it are Go constants upstream and so constants here, held to the
//! server's by `make wasm-mcp-crosscheck-tools`.
//!
//! [`crate::call`] asks here first in the builds with `learn`. The CID-checked
//! engine builds without it: its module is recorded and moves on its own.

use std::sync::OnceLock;

use serde_json::{json, Map, Value};

use crate::bundle::text::quote;
use crate::net::net_arg;

/// The tools whose hosted twin refuses a net go-pflow's reader refuses.
const READERS: &[&str] = &[
    "info",
    "incidence",
    "invariants",
    "reachability",
    "verify",
    "fire",
    "simulate",
    "validate",
];
const CANNOT_READ: &str = "pflow-rs cannot read the net: ";

/// The path for a model with guards or data (`tokenModelNext`).
pub(crate) fn token_model_next() -> &'static str {
    static NEXT: OnceLock<String> = OnceLock::new();
    NEXT.get_or_init(|| {
        let status: Value =
            serde_json::from_str(include_str!("../../vendor/pflow-xyz/status.json"))
                .unwrap_or(Value::Null);
        let contracts = status["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["id"] == "contracts")
            .and_then(|p| p["text"].as_str());
        let path = match contracts {
            Some(text) => format!(". {text}"),
            None => ", which pflow-rs checks from a source checkout.".to_string(),
        };
        format!("The hosted tools read plain nets (places, transitions, weighted arcs). A guard that only compares a count can be written as an arc weight; a model with guards or data is a token model{path}")
    })
}

/// Why a net with a guard is not read, and what to do about it; `None` for a
/// net without one (go-pflow's `refuseGuards`, then the server's `guardNext`).
pub(crate) fn refusal(doc: &Map<String, Value>) -> Option<String> {
    let mut guarded = vec![];
    for (id, t) in doc.get("transitions")?.as_object()? {
        match t.get("guard") {
            None | Some(Value::Null) => {}
            Some(Value::String(g)) if g.trim().is_empty() => {}
            Some(Value::String(g)) => guarded.push(format!("{} ({})", quote(id), g.trim())),
            Some(_) => return Some(format!("transition {}: guard is not a string", quote(id))),
        }
    }
    let noun = match guarded.len() {
        0 => return None,
        1 => "transition",
        _ => "transitions",
    };
    guarded.sort();
    Some(format!(
        "{noun} {}: guards are not evaluated here, and the net would fire as if unguarded; remove the guard or model it with places and arcs. {}",
        guarded.join(", "),
        token_model_next()
    ))
}

/// `tool`'s answer about a net with a guard; `None` leaves the call to the tool.
/// An `edit` is always answered here: whether its result has a guard is known
/// only after it.
pub(crate) fn answer(tool: &str, args: &Value) -> Option<Result<Value, String>> {
    if tool == "edit" {
        return Some(crate::edit::edit(args).map(edited));
    }
    let why = refusal(&net_arg(args).ok()?)?;
    let refused = Err(format!("{CANNOT_READ}{why}"));
    // these read the net themselves, after their other arguments
    let own = |out: Result<Value, String>| match out {
        Err(e) if e.starts_with(CANNOT_READ) => refused.clone(),
        other => other,
    };
    match tool {
        "check" => Some(crate::check::run(args).map(|mut out| {
            if let Some(m) = out.as_object_mut() {
                m.retain(|k, _| k == "jsonld");
            }
            out["ok"] = json!(false);
            out["parse"] = json!(why);
            out
        })),
        "sde" => Some(own(crate::sde::run(args))),
        "what_if" => Some(own(crate::what_if::run(args))),
        _ if READERS.contains(&tool) => Some(refused),
        _ => None,
    }
}

/// `edit`'s answer, its warning about a guard with the next step in it.
fn edited(mut out: Value) -> Value {
    if let Some(why) = out["net"].as_object().and_then(refusal) {
        out["warning"] = json!(format!("pflow-rs cannot read the result yet: {why}"));
    }
    out
}
