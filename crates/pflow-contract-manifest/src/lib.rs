//! Contract manifests: the contract set as data for the pflow ontology's
//! contract graph (`ontology.pflow.xyz`, `generated/contracts.ttl`).
//!
//! The format is specified in the ontology repo's `docs/contract-manifest.md`
//! (format `pflow-contract-manifest`, version 1.2; the standards dump is
//! still 1.1, since 1.2 adds only artifact kinds). Two kinds of document:
//!
//! - [`standards`]: every standard in the canonical list as a Petri net, cut
//!   into elements (places, transitions, arcs, guards, guard clauses with
//!   their custom errors, ACL rules, roles, events, constraints, views and
//!   ERC-165 interfaces) with stable ids;
//! - one realization manifest per backend: [`solidity`] (from pflow-solidity's
//!   own `abi()`, guard translator and generated source) and [`cel`] (from
//!   pflow-cel's translator, with every conformance vector run through
//!   `validate_firing`).
//!
//! Nothing here is written by hand: each entry is read off the schema or off
//! what the backend's code emits for it, and an entry is only written when
//! the generated source is seen to contain it. `tests/fresh.rs` holds the
//! committed files in `manifests/` to what this crate generates.
//!
//! The nets are the canonical list, `pflow_tokenmodel::standards::all()`
//! ([`catalog`]); element ids are `standards::element_ids`. pflow-solidity
//! emits its own manifest (`pflow_solidity::standard::manifest`); the CEL
//! one is still assembled here. [`parity_table`] is the README table of
//! what each backend realizes, read off the manifests.

use std::collections::{BTreeMap, BTreeSet};

use pflow_tokenmodel::guard::{self, Node};
use pflow_tokenmodel::schema::ClauseError;
use pflow_tokenmodel::standards::{self as canon, Standard};
use pflow_tokenmodel::{acl, ArcType, Kind, Schema};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The format and its versions, shared with pflow-solidity's manifest: the
/// realization manifests are 1.2 and the standards dump 1.1, written as JSON
/// numbers.
pub use pflow_solidity::standard::manifest::{FORMAT, STANDARDS_VERSION, VERSION};

/// pflow-cel's conformance vectors, the file pflow-solidity pins.
pub use pflow_solidity::standard::vectors::CONFORMANCE_JSON;

/// The suite label of every vector in both realization manifests
/// (`pflow-cel/conformance.json@6`), read off [`CONFORMANCE_JSON`].
pub use pflow_solidity::standard::vectors::suite;

/// The standards, in canonical-list order.
pub fn catalog() -> Vec<Standard> {
    canon::all()
}

/// `<net>#<kind>:<local>`.
pub fn element_id(net: &str, kind: &str, local: &str) -> String {
    format!("{net}#{kind}:{local}")
}

/// Canonical JSON: keys sorted bytewise at every level, two-space indent,
/// one trailing newline. Independent of serde_json's map feature flags.
pub fn to_canonical(v: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, v, 0);
    out.push('\n');
    out
}

fn write_value(out: &mut String, v: &Value, depth: usize) {
    let pad = |n: usize| "  ".repeat(n);
    match v {
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Array(a) => {
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                write_value(out, x, depth + 1);
                if i + 1 < a.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push(']');
        }
        Value::Object(m) if m.is_empty() => out.push_str("{}"),
        Value::Object(m) => {
            let keys: BTreeSet<&String> = m.keys().collect();
            out.push_str("{\n");
            for (i, k) in keys.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push_str(": ");
                write_value(out, &m[k.as_str()], depth + 1);
                if i + 1 < keys.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push('}');
        }
        scalar => out.push_str(&serde_json::to_string(scalar).unwrap()),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The EIP a schema version names (`ERC-020:1.0.0` -> EIP-20), as an IRI.
pub fn eip_ref(schema_version: &str) -> Option<String> {
    let rest = schema_version.strip_prefix("ERC-")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: u64 = digits.parse().ok()?;
    Some(format!("https://eips.ethereum.org/EIPS/eip-{n}"))
}

fn sort_by_id(v: &mut [Value]) {
    v.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
}

/// The ACL rule a guard clause states, if it checks the caller
/// (`pflow_tokenmodel::acl::clause_rule`).
pub fn acl_rule(clause: &Node, schema: &Schema) -> Option<(&'static str, Vec<String>)> {
    acl::clause_rule(clause, schema)
}

/// A clause's or view's custom error as the format writes it: the name,
/// the declared signature and the arguments as guard expressions.
fn error_value(e: &ClauseError, schema: &Schema, at: &str) -> Value {
    let decl = schema
        .errors
        .iter()
        .find(|d| d.id == e.error)
        .unwrap_or_else(|| panic!("{at}: error {} is not declared", e.error));
    json!({"error": e.error, "signature": decl.signature, "args": e.args})
}

/// The standards dump.
pub fn standards() -> Value {
    let standards: Vec<Value> = catalog().iter().map(standard).collect();
    json!({
        "format": FORMAT,
        "version": STANDARDS_VERSION,
        "kind": "standards",
        "provenance": {
            "builder": format!("pflow-contract-manifest {}", env!("CARGO_PKG_VERSION")),
            "build_target": "standards",
            "source_repo": "pflow-xyz/pflow-rs",
            "source_path": "crates/pflow-tokenmodel/src/standards",
        },
        "standards": standards,
    })
}

fn standard(st: &Standard) -> Value {
    let net = st.id.as_str();
    let schema = &st.schema;
    let (origin, name) = net.split_once('/').unwrap();
    let id = |kind: &str, local: &str| element_id(net, kind, local);
    let refs =
        |eid: &str| -> Value { json!(st.element_refs.get(eid).cloned().unwrap_or_default()) };
    let mut elements = Vec::new();

    // ACL state: the places the access modifiers and ACL built-ins read,
    // and those the clause rules read (below).
    let mut acl_places: BTreeSet<String> = [
        acl::OWNER,
        acl::ROLES,
        acl::ROLE_ADMIN,
        "roleMembers",
        "roleMemberCount",
    ]
    .into_iter()
    .filter(|p| schema.state_by_id(p).is_some())
    .map(String::from)
    .collect();

    for a in &schema.actions {
        if let Ok(Some(ast)) = guard::compile(&a.guard) {
            let gid = id("guard", &a.id);
            let mut clause_ids = Vec::new();
            for (i, c) in ast.conjuncts().into_iter().enumerate() {
                let local = format!("{}/{}", a.id, i + 1);
                let cid = id("clause", &local);
                clause_ids.push(json!(cid));
                let mut errors = a.errors.iter().filter(|e| e.clause == i + 1);
                let error = errors
                    .next()
                    .map(|e| error_value(e, schema, &cid))
                    .unwrap_or(Value::Null);
                assert!(errors.next().is_none(), "{cid}: two errors");
                elements.push(json!({
                    "id": cid, "kind": "clause", "name": local, "refs": refs(&cid),
                    "guard": gid, "index": i + 1, "expr": c.to_string(), "error": error,
                }));
                if let Some((rule, places)) = acl::clause_rule(c, schema) {
                    acl_places.extend(places);
                    let aid = id("acl", &local);
                    elements.push(json!({
                        "id": aid, "kind": "acl", "name": local, "refs": refs(&aid),
                        "transition": id("transition", &a.id), "clause": cid,
                        "rule": rule, "role": null, "modifier": null,
                    }));
                }
            }
            elements.push(json!({
                "id": gid, "kind": "guard", "name": a.id, "refs": refs(&gid),
                "transition": id("transition", &a.id), "expr": a.guard, "clauses": clause_ids,
            }));
        }
        if let Ok(access) = acl::parse_access(&a.access) {
            if let Some(m) = access.modifier() {
                let local = format!("{}/{m}", a.id);
                let aid = id("acl", &local);
                let role = match &access {
                    acl::Access::OnlyRole(r) => json!(r.to_string()),
                    _ => Value::Null,
                };
                elements.push(json!({
                    "id": aid, "kind": "acl", "name": local, "refs": refs(&aid),
                    "transition": id("transition", &a.id), "clause": null,
                    "rule": if m == "onlyOwner" { "owner" } else { "role" },
                    "role": role, "modifier": m,
                }));
            }
        }
    }
    for r in &schema.roles {
        let rid = id("role", &r.name);
        elements.push(json!({
            "id": rid, "kind": "role", "name": r.name, "refs": refs(&rid),
            "role_id": r.id, "admin": if r.admin.is_empty() { "DEFAULT_ADMIN_ROLE" } else { r.admin.as_str() },
        }));
    }
    for s in &schema.states {
        let pid = id("place", &s.id);
        elements.push(json!({
            "id": pid, "kind": "place", "name": s.id, "refs": refs(&pid),
            "state_kind": if s.kind == Kind::Token { "token" } else { "data" },
            "type": s.typ, "exported": s.exported,
            "initial": s.initial.clone().unwrap_or(Value::Null),
            "acl": acl_places.contains(&s.id),
        }));
    }
    let events: BTreeSet<&str> = schema.events.iter().map(|e| e.id.as_str()).collect();
    for a in &schema.actions {
        let has_guard = matches!(guard::compile(&a.guard), Ok(Some(_)));
        let event = (!a.event_id.is_empty() && events.contains(a.event_id.as_str()))
            .then(|| id("event", &a.event_id));
        let tid = id("transition", &a.id);
        elements.push(json!({
            "id": tid, "kind": "transition", "name": a.id, "refs": refs(&tid),
            "guard": if has_guard { json!(id("guard", &a.id)) } else { Value::Null },
            "event": event,
        }));
    }
    let node = |n: &str| {
        if schema.states.iter().any(|s| s.id == n) {
            id("place", n)
        } else {
            id("transition", n)
        }
    };
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    for arc in &schema.arcs {
        let k = seen
            .entry((arc.source.clone(), arc.target.clone()))
            .or_insert(0);
        *k += 1;
        let mut local = format!("{}->{}", arc.source, arc.target);
        if *k > 1 {
            local.push_str(&format!("~{k}"));
        }
        let aid = id("arc", &local);
        elements.push(json!({
            "id": aid, "kind": "arc", "name": local, "refs": refs(&aid),
            "source": node(&arc.source), "target": node(&arc.target),
            "keys": arc.keys, "value": arc.value, "weight": arc.effective_weight(),
            "batch": arc.batch,
            "arc_type": match arc.typ { ArcType::Normal => "normal", ArcType::Read => "read", ArcType::Inhibitor => "inhibitor" },
        }));
    }
    for e in &schema.events {
        let params: Vec<Value> = e
            .parameters
            .iter()
            .map(|p| json!({"name": p.name, "type": p.typ, "indexed": p.indexed}))
            .collect();
        let eid = id("event", &e.id);
        elements.push(json!({
            "id": eid, "kind": "event", "name": e.id, "refs": refs(&eid),
            "signature": e.signature, "topic": e.topic, "params": params,
        }));
    }
    for c in &schema.constraints {
        let cid = id("constraint", &c.id);
        elements.push(json!({
            "id": cid, "kind": "constraint", "name": c.id, "refs": refs(&cid),
            "expr": c.expr,
        }));
    }
    for v in &schema.views {
        let vid = id("view", &v.name);
        let params: Vec<Value> = v
            .params
            .iter()
            .map(|p| json!({"name": p.name, "type": p.typ}))
            .collect();
        elements.push(json!({
            "id": vid, "kind": "view", "name": v.name, "refs": refs(&vid),
            "params": params, "returns": v.returns, "value": v.value,
            "require": if v.require.trim().is_empty() { Value::Null } else { json!(v.require) },
            "error": v.error.as_ref().map(|e| error_value(e, schema, &vid)).unwrap_or(Value::Null),
        }));
    }
    for i in &schema.interfaces {
        let iid = id("interface", &i.name);
        elements.push(json!({
            "id": iid, "kind": "interface", "name": i.name, "refs": refs(&iid),
            "interface_id": i.id,
        }));
    }
    sort_by_id(&mut elements);
    let includes: Vec<Value> = st
        .includes
        .iter()
        .map(|i| serde_json::to_value(i).expect("include serializes"))
        .collect();
    json!({
        "id": net, "origin": origin, "name": name,
        "title": st.title,
        "schema_version": schema.version,
        "cid": schema.cid(),
        "net_type": null,
        "refs": st.refs,
        "includes": includes,
        "elements": elements,
    })
}

fn sort_rows(v: &mut [Value], first: &str) {
    v.sort_by(|a, b| {
        (
            a[first].as_str(),
            a["artifact_kind"].as_str(),
            a["symbol"].as_str(),
        )
            .cmp(&(
                b[first].as_str(),
                b["artifact_kind"].as_str(),
                b["symbol"].as_str(),
            ))
    });
}

fn realization(element: String, kind: &str, symbol: String, text: Option<String>) -> Value {
    json!({"element": element, "artifact_kind": kind, "symbol": symbol, "text": text})
}

fn manifest(backend: &str, source_path: &str, standards_sha256: &str, nets: Vec<Value>) -> Value {
    json!({
        "format": FORMAT,
        "version": VERSION,
        "kind": "realizations",
        "backend": backend,
        "provenance": {
            "builder": format!("{source_path} {}", env!("CARGO_PKG_VERSION")),
            "build_target": backend,
            "source_repo": "pflow-xyz/pflow-rs",
            "source_path": format!("crates/{source_path}"),
        },
        "standards_sha256": standards_sha256,
        "nets": nets,
    })
}

/// pflow-solidity's realizations: its own manifest
/// (`pflow_solidity::standard::manifest`), emitted as it emits each
/// contract.
pub fn solidity(standards_sha256: &str) -> Value {
    pflow_solidity::standard::manifest::realizations(standards_sha256, env!("CARGO_PKG_VERSION"))
}

/// pflow-cel's realizations: each guard and clause as CEL text, each place
/// as a marking binding, each transition as a `validate_firing` target, and
/// every conformance vector of the net run through `validate_firing`.
pub fn cel(standards_sha256: &str) -> Value {
    let doc: Value = serde_json::from_str(CONFORMANCE_JSON).expect("conformance.json");
    let suite = suite();
    let mut nets = Vec::new();
    for st in catalog() {
        let (net, schema) = (st.id.clone(), st.schema.clone());
        let id = |kind: &str, local: &str| element_id(&net, kind, local);
        let mut rs = Vec::new();
        let mut gaps = Vec::new();
        for st in &schema.states {
            rs.push(realization(
                id("place", &st.id),
                "cel.binding",
                st.id.clone(),
                None,
            ));
        }
        for a in &schema.actions {
            rs.push(realization(
                id("transition", &a.id),
                "cel.firing",
                format!("validate_firing({net}, {})", a.id),
                None,
            ));
            if let Ok(access) = acl::parse_access(&a.access) {
                if let Some(m) = access.modifier() {
                    match pflow_cel::action_access_cel(&schema, &a.id) {
                        Ok(Some(text)) => rs.push(realization(
                            id("acl", &format!("{}/{m}", a.id)),
                            "cel.expression",
                            format!("{net}.{}.access", a.id),
                            Some(text),
                        )),
                        Ok(None) => {}
                        Err(e) => gaps.push(json!({"element": id("acl", &format!("{}/{m}", a.id)), "reason": e.to_string()})),
                    }
                }
            }
            let Ok(Some(ast)) = guard::compile(&a.guard) else {
                continue;
            };
            match pflow_cel::action_guard_cel(&schema, &a.id) {
                Ok(Some(text)) => rs.push(realization(
                    id("guard", &a.id),
                    "cel.expression",
                    format!("{net}.{}.guard", a.id),
                    Some(text),
                )),
                Ok(None) => {}
                Err(e) => {
                    gaps.push(json!({"element": id("guard", &a.id), "reason": e.to_string()}))
                }
            }
            for (i, c) in ast.conjuncts().into_iter().enumerate() {
                let local = format!("{}/{}", a.id, i + 1);
                // Desugared as the whole guard is (`hasRole`, `getRoleAdmin`,
                // role names), so a clause's text is its part of the guard's.
                match pflow_cel::clause_cel(c, &schema) {
                    Ok(text) => {
                        let sym = format!("{net}.{}.guard[{}]", a.id, i + 1);
                        if acl::clause_rule(c, &schema).is_some() {
                            // The clause's CEL is the rule's check too.
                            rs.push(realization(
                                id("acl", &local),
                                "cel.expression",
                                sym.clone(),
                                Some(text.clone()),
                            ));
                        }
                        rs.push(realization(
                            id("clause", &local),
                            "cel.expression",
                            sym,
                            Some(text),
                        ));
                    }
                    Err(e) => {
                        if acl::clause_rule(c, &schema).is_some() {
                            gaps.push(
                                json!({"element": id("acl", &local), "reason": e.to_string()}),
                            );
                        }
                        gaps.push(json!({"element": id("clause", &local), "reason": e.to_string()}))
                    }
                }
            }
        }
        let mut vectors = Vec::new();
        let n: Option<pflow_cel::Net> = serde_json::from_value(doc["nets"][&net].clone()).ok();
        for x in doc["firings"].as_array().unwrap() {
            if x["net"].as_str() != Some(net.as_str()) {
                continue;
            }
            let n = n.as_ref().expect("a net the vectors name");
            let obj =
                |v: &Value| -> pflow_cel::Marking { serde_json::from_value(v.clone()).unwrap() };
            let t = x["transition"].as_str().unwrap();
            let got = pflow_cel::validate_firing(
                n,
                &obj(&x["marking_in"]),
                t,
                &obj(&x["bindings"]),
                &obj(&x["marking_out"]),
            );
            let e = &x["expect"];
            let pass = match (&got, e["valid"].as_bool().unwrap()) {
                (Ok(()), true) => true,
                (Err(v), false) => {
                    v.kind.as_str() == e["violation"]
                        && v.at == e["at"].as_str().unwrap_or("")
                        && v.error == e["error"].as_str().unwrap_or("")
                }
                _ => false,
            };
            let transition = schema.action_by_id(t).map(|_| id("transition", t));
            vectors.push(json!({
                "id": x["name"], "suite": suite, "transition": transition,
                "expect": if e["valid"].as_bool().unwrap() { json!("valid") } else { e["violation"].clone() },
                "result": if pass { "pass" } else { "fail" },
            }));
        }
        sort_rows(&mut rs, "element");
        gaps.sort_by(|a, b| a["element"].as_str().cmp(&b["element"].as_str()));
        sort_by_id(&mut vectors);
        nets.push(json!({
            "net": net, "status": "generated", "reason": null,
            "file": "crates/pflow-cel/testdata/conformance.json",
            "realizations": rs, "extras": [], "gaps": gaps, "vectors": vectors,
        }));
    }
    nets.sort_by(|a, b| a["net"].as_str().cmp(&b["net"].as_str()));
    manifest("cel", "pflow-cel", standards_sha256, nets)
}

/// The three manifests, as `(file name, bytes)`.
pub fn all() -> Vec<(&'static str, String)> {
    let std = to_canonical(&standards());
    let sha = sha256_hex(std.as_bytes());
    vec![
        ("standards.json", std.clone()),
        ("solidity.json", to_canonical(&solidity(&sha))),
        ("cel.json", to_canonical(&cel(&sha))),
    ]
}

/// The backend parity table for the READMEs: one row per canonical
/// standard, one column per backend, each cell "transitions realized ·
/// vectors". Read off the manifests: pflow-solidity's (a vector counts
/// when the contract agrees with it; known disagreements and vectors no
/// contract call can express are noted) and pflow-cel's (a vector counts
/// when `validate_firing` passes it). Anchor and CosmWasm are pending.
pub fn parity_table(solidity: &Value, cel: &Value) -> String {
    let net = |m: &Value, id: &str| -> Option<Value> {
        m["nets"]
            .as_array()?
            .iter()
            .find(|n| n["net"] == id)
            .cloned()
    };
    let transitions = |n: &Value, kind: &str| -> BTreeSet<String> {
        n["realizations"]
            .as_array()
            .map(|rs| {
                rs.iter()
                    .filter(|r| {
                        r["artifact_kind"] == kind
                            && r["element"]
                                .as_str()
                                .is_some_and(|e| e.contains("#transition:"))
                    })
                    .map(|r| r["element"].as_str().unwrap().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut t = String::from(
        "| # | standard | [Solidity](docs/solidity.md) | [Anchor](https://github.com/pflow-xyz/pflow-solana) | [CosmWasm](https://github.com/pflow-xyz/pflow-cosmwasm) | [CEL](docs/cel-validation.md) |\n|---|---|---|---|---|---|\n",
    );
    for (i, st) in catalog().iter().enumerate() {
        let total = st.schema.actions.len();
        let sol = match net(solidity, &st.id) {
            Some(n) => {
                let vs = n["vectors"].as_array().cloned().unwrap_or_default();
                let count = |r: &str| vs.iter().filter(|v| v["result"] == r).count();
                let mut cell = format!(
                    "{}/{total} · {}/{}",
                    transitions(&n, "solidity.function").len(),
                    count("agree"),
                    vs.len()
                );
                let mut notes = Vec::new();
                if count("known_disagreement") > 0 {
                    notes.push(format!("{} known", count("known_disagreement")));
                }
                if count("not_a_contract_call") > 0 {
                    notes.push(format!("{} n/a", count("not_a_contract_call")));
                }
                if !notes.is_empty() {
                    cell.push_str(&format!(" ({})", notes.join(", ")));
                }
                cell
            }
            None => "—".into(),
        };
        let celc = match net(cel, &st.id) {
            Some(n) => {
                let vs = n["vectors"].as_array().cloned().unwrap_or_default();
                let pass = vs.iter().filter(|v| v["result"] == "pass").count();
                format!(
                    "{}/{total} · {pass}/{}",
                    transitions(&n, "cel.firing").len(),
                    vs.len()
                )
            }
            None => "—".into(),
        };
        t.push_str(&format!(
            "| {} | `{}` | {sol} | pending | pending | {celc} |\n",
            i + 1,
            st.id
        ));
    }
    t
}

/// The shared denominator per standard (R3): every backend counts against
/// the same vectors, the standard's conformance vectors, and says how many it
/// ran, how many agree and disagree, and how many it does not run because
/// they are no call for it, by `not_a_call` class. Read from the realization
/// manifests; a backend without one in this repo is pending.
pub fn denominator_table(solidity: &Value, cel: &Value) -> String {
    let net = |m: &Value, id: &str| -> Vec<Value> {
        m["nets"]
            .as_array()
            .and_then(|ns| ns.iter().find(|n| n["net"] == id))
            .and_then(|n| n["vectors"].as_array().cloned())
            .unwrap_or_default()
    };
    let mut t = String::from(
        "| # | standard | vectors | [Solidity](docs/solidity.md): run · agree · disagree | Solidity: not a call | [CEL](docs/cel-validation.md): run · agree · disagree | CEL: not a call | [Anchor](https://github.com/pflow-xyz/pflow-solana) | [CosmWasm](https://github.com/pflow-xyz/pflow-cosmwasm) |\n|---|---|---|---|---|---|---|---|---|\n",
    );
    let mut sums = [0usize; 7];
    for (i, st) in catalog().iter().enumerate() {
        let sol = net(solidity, &st.id);
        let cv = net(cel, &st.id);
        assert_eq!(sol.len(), cv.len(), "{}: the backends count different vectors", st.id);
        let count = |vs: &[Value], r: &str| vs.iter().filter(|v| v["result"] == r).count();
        let mut classes: BTreeMap<String, usize> = BTreeMap::new();
        for v in sol.iter().filter(|v| v["result"] == "not_a_contract_call") {
            *classes.entry(v["not_a_call"].as_str().unwrap_or("?").to_string()).or_default() += 1;
        }
        let na: usize = classes.values().sum();
        let na_cell = if na == 0 {
            "0".to_string()
        } else {
            let by: Vec<String> = classes.iter().map(|(c, n)| format!("`{c}` {n}")).collect();
            format!("{na} ({})", by.join(", "))
        };
        let (sa, sd) = (count(&sol, "agree"), count(&sol, "known_disagreement"));
        let (cp, cf) = (count(&cv, "pass"), count(&cv, "fail"));
        let row = [sol.len(), sa + sd, sa, sd, na, cp + cf, cp];
        for (s, r) in sums.iter_mut().zip(row) {
            *s += r;
        }
        t.push_str(&format!(
            "| {} | `{}` | {} | {} · {sa} · {sd} | {na_cell} | {} · {cp} · {cf} | 0 | pending | pending |\n",
            i + 1,
            st.id,
            sol.len(),
            sa + sd,
            cp + cf,
        ));
    }
    t.push_str(&format!(
        "| | **all** | **{}** | **{} · {} · {}** | **{}** | **{} · {} · {}** | **0** | pending | pending |\n",
        sums[0], sums[1], sums[2], sums[3], sums[4], sums[5], sums[6], sums[5] - sums[6]
    ));
    t
}

/// The denominator table as generated from [`all`]'s manifests.
pub fn current_denominator_table() -> String {
    let all = all();
    let sol: Value = serde_json::from_str(&all[1].1).unwrap();
    let cel: Value = serde_json::from_str(&all[2].1).unwrap();
    denominator_table(&sol, &cel)
}

/// The markers `README.md` keeps the denominator table between.
pub const DENOMINATOR_BEGIN: &str =
    "<!-- denominator table: generated by `make contract-manifests`, do not edit -->";
pub const DENOMINATOR_END: &str = "<!-- end denominator table -->";

/// `doc` with the denominator table between its markers replaced by `table`;
/// `None` when the markers are missing.
pub fn with_denominator_table(doc: &str, table: &str) -> Option<String> {
    let b = doc.find(DENOMINATOR_BEGIN)? + DENOMINATOR_BEGIN.len();
    let e = doc[b..].find(DENOMINATOR_END)? + b;
    Some(format!("{}\n\n{}\n{}", &doc[..b], table, &doc[e..]))
}

/// The parity table as generated from [`all`]'s manifests.
pub fn current_parity_table() -> String {
    let all = all();
    let sol: Value = serde_json::from_str(&all[1].1).unwrap();
    let cel: Value = serde_json::from_str(&all[2].1).unwrap();
    parity_table(&sol, &cel)
}

/// The markers the docs keep the table between.
pub const PARITY_BEGIN: &str =
    "<!-- parity table: generated by `make contract-manifests`, do not edit -->";
pub const PARITY_END: &str = "<!-- end parity table -->";

/// The docs that carry the parity table, relative to the workspace root,
/// with the link prefix their location needs.
pub const PARITY_DOCS: &[(&str, &str)] = &[
    ("README.md", ""),
    ("docs/solidity.md", "../"),
    ("crates/pflow-solidity/README.md", "../../"),
];

/// `doc` with the table between the markers replaced by `table` (links
/// rebased by `prefix`); `None` when the markers are missing.
pub fn with_parity_table(doc: &str, table: &str, prefix: &str) -> Option<String> {
    let b = doc.find(PARITY_BEGIN)? + PARITY_BEGIN.len();
    let e = doc[b..].find(PARITY_END)? + b;
    let table = table.replace("](docs/", &format!("]({prefix}docs/"));
    Some(format!("{}\n\n{}\n{}", &doc[..b], table, &doc[e..]))
}
