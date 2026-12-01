//! Contract manifests: the contract set as data for the pflow ontology's
//! contract graph (`ontology.pflow.xyz`, `generated/contracts.ttl`).
//!
//! The format is specified in the ontology repo's `docs/contract-manifest.md`
//! (format `pflow-contract-manifest`, version 1). Two kinds of document:
//!
//! - [`standards`]: every standard in the canonical list as a Petri net, cut
//!   into elements (places, transitions, arcs, guards, guard clauses, ACL
//!   rules, events, constraints) with stable ids;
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
//! This is the interim producer. The canonical list will be
//! `pflow_tokenmodel::standards::all()`; until it lands, [`catalog`] is
//! `erc::all()`. Each backend is meant to emit its own manifest in time.

use std::collections::{BTreeMap, BTreeSet};

use pflow_tokenmodel::guard::{self, Node};
use pflow_tokenmodel::{erc, ArcType, Kind, Schema};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const FORMAT: &str = "pflow-contract-manifest";
pub const VERSION: u64 = 1;

/// The suite the CEL vectors come from, as the manifest names it.
pub const CEL_SUITE: &str = "pflow-cel/conformance.json";

/// pflow-cel's conformance vectors (read at build time from the sibling crate).
pub const CONFORMANCE_JSON: &str = include_str!("../../pflow-cel/testdata/conformance.json");

/// The standards, as `(net id, schema)`, in canonical-list order.
pub fn catalog() -> Vec<(String, Schema)> {
    erc::all()
        .into_iter()
        .map(|(origin, name, schema)| (format!("{origin}/{name}"), schema))
        .collect()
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

/// The ACL rule a guard clause states, if it checks the caller: `role`
/// (`hasRole(.., caller)`), `owner` (`caller == <scalar place>`),
/// `operator` / `allowance` (a map keyed by the caller), or `caller` (the
/// caller compared with any other address). Returns the rule and the places
/// it reads as access-control state.
pub fn acl_rule(clause: &Node, schema: &Schema) -> Option<(&'static str, Vec<String>)> {
    let is_state = |n: &str| schema.states.iter().any(|s| s.id == n);
    let mut kinds = BTreeSet::new();
    let mut acl_places = BTreeSet::new();
    clause.walk(&mut |n| match n {
        Node::Call { func, args } if func == "hasRole" => {
            if args
                .iter()
                .any(|a| matches!(a, Node::Identifier(x) if x == "caller"))
            {
                kinds.insert(0u8);
            }
        }
        Node::Binary { op, left, right } if op == "==" || op == "!=" => {
            for (a, b) in [(left, right), (right, left)] {
                if matches!(a.as_ref(), Node::Identifier(x) if x == "caller") {
                    match b.as_ref() {
                        Node::Identifier(p) if is_state(p) => {
                            kinds.insert(1);
                            acl_places.insert(p.clone());
                        }
                        _ => {
                            kinds.insert(4);
                        }
                    }
                }
            }
        }
        Node::Index { index, .. } => {
            if matches!(index.as_ref(), Node::Identifier(x) if x == "caller") {
                if let Some(root) = n.root_identifier() {
                    let r = root.to_ascii_lowercase();
                    if r.contains("allowance") {
                        kinds.insert(3);
                    } else if r.contains("operator") || r.contains("approv") {
                        kinds.insert(2);
                        acl_places.insert(root.to_string());
                    } else {
                        kinds.insert(4);
                    }
                }
            }
        }
        _ => {}
    });
    let k = kinds.into_iter().next()?;
    let rule = ["role", "owner", "operator", "allowance", "caller"][k as usize];
    Some((rule, acl_places.into_iter().collect()))
}

/// The standards dump.
pub fn standards() -> Value {
    let standards: Vec<Value> = catalog()
        .iter()
        .map(|(net, schema)| standard(net, schema))
        .collect();
    json!({
        "format": FORMAT,
        "version": VERSION,
        "kind": "standards",
        "provenance": {
            "builder": format!("pflow-contract-manifest {}", env!("CARGO_PKG_VERSION")),
            "build_target": "standards",
            "source_repo": "pflow-xyz/pflow-rs",
            "source_path": "crates/pflow-tokenmodel/src/erc.rs",
        },
        "standards": standards,
    })
}

fn standard(net: &str, schema: &Schema) -> Value {
    let (origin, name) = net.split_once('/').unwrap();
    let id = |kind: &str, local: &str| element_id(net, kind, local);
    let mut elements = Vec::new();
    let mut acl_places = BTreeSet::new();

    // Guards, clauses and ACL rules first, so places know whether they hold ACL state.
    let mut guards = Vec::new();
    for a in &schema.actions {
        let Ok(Some(ast)) = guard::compile(&a.guard) else {
            continue;
        };
        let gid = id("guard", &a.id);
        let mut clause_ids = Vec::new();
        for (i, c) in ast.conjuncts().into_iter().enumerate() {
            let local = format!("{}/{}", a.id, i + 1);
            let cid = id("clause", &local);
            clause_ids.push(json!(cid));
            guards.push(json!({
                "id": cid, "kind": "clause", "name": local, "refs": [],
                "guard": gid, "index": i + 1, "expr": c.to_string(),
            }));
            if let Some((rule, places)) = acl_rule(c, schema) {
                acl_places.extend(places);
                guards.push(json!({
                    "id": id("acl", &local), "kind": "acl", "name": local, "refs": [],
                    "transition": id("transition", &a.id), "clause": cid,
                    "rule": rule, "role": null, "modifier": null,
                }));
            }
        }
        guards.push(json!({
            "id": gid, "kind": "guard", "name": a.id, "refs": [],
            "transition": id("transition", &a.id), "expr": a.guard, "clauses": clause_ids,
        }));
    }

    for st in &schema.states {
        elements.push(json!({
            "id": id("place", &st.id), "kind": "place", "name": st.id, "refs": [],
            "state_kind": if st.kind == Kind::Token { "token" } else { "data" },
            "type": st.typ, "exported": st.exported,
            "initial": st.initial.clone().unwrap_or(Value::Null),
            "acl": acl_places.contains(&st.id),
        }));
    }
    let events: BTreeSet<&str> = schema.events.iter().map(|e| e.id.as_str()).collect();
    for a in &schema.actions {
        let has_guard = matches!(guard::compile(&a.guard), Ok(Some(_)));
        let event = (!a.event_id.is_empty() && events.contains(a.event_id.as_str()))
            .then(|| id("event", &a.event_id));
        elements.push(json!({
            "id": id("transition", &a.id), "kind": "transition", "name": a.id, "refs": [],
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
        elements.push(json!({
            "id": id("arc", &local), "kind": "arc", "name": local, "refs": [],
            "source": node(&arc.source), "target": node(&arc.target),
            "keys": arc.keys, "value": arc.value, "weight": arc.effective_weight(),
            "arc_type": match arc.typ { ArcType::Normal => "normal", ArcType::Read => "read", ArcType::Inhibitor => "inhibitor" },
        }));
    }
    elements.extend(guards);
    for e in &schema.events {
        let params: Vec<Value> = e
            .parameters
            .iter()
            .map(|p| json!({"name": p.name, "type": p.typ, "indexed": p.indexed}))
            .collect();
        elements.push(json!({
            "id": id("event", &e.id), "kind": "event", "name": e.id, "refs": [],
            "signature": e.signature, "topic": e.topic, "params": params,
        }));
    }
    for c in &schema.constraints {
        elements.push(json!({
            "id": id("constraint", &c.id), "kind": "constraint", "name": c.id, "refs": [],
            "expr": c.expr,
        }));
    }
    sort_by_id(&mut elements);
    json!({
        "id": net, "origin": origin, "name": name,
        "schema_version": schema.version,
        "cid": schema.cid(),
        "net_type": null,
        "refs": eip_ref(&schema.version).into_iter().collect::<Vec<_>>(),
        "includes": [],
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

/// pflow-solidity's realizations, read off `abi()`, the guard translator
/// and the generated source (an artifact is listed only when the source
/// holds it).
pub fn solidity(standards_sha256: &str) -> Value {
    use pflow_solidity::codegen::{contract_name, is_map_type, to_solidity_type};
    let mut nets = Vec::new();
    for (net, schema) in catalog() {
        let id = |kind: &str, local: &str| element_id(&net, kind, local);
        let c = contract_name(&schema.name);
        let sol = match pflow_solidity::generate_production(&schema) {
            Ok(s) => s,
            Err(e) => {
                nets.push(
                    json!({"net": net, "status": "refused", "reason": e.to_string(),
                    "file": null, "realizations": [], "extras": [], "gaps": [], "vectors": []}),
                );
                continue;
            }
        };
        let abi = pflow_solidity::abi(&schema).expect("abi of a schema that generates");
        let mut rs = Vec::new();
        let mut extras = Vec::new();
        let mut gaps = Vec::new();
        for st in &schema.states {
            let decl = format!(" {};", st.id);
            let ty = to_solidity_type(&st.typ);
            let line = sol.lines().find(|l| {
                l.trim_start().starts_with(&ty)
                    && (l.ends_with(&decl) || l.contains(&format!(" {} =", st.id)))
            });
            match line {
                Some(l) => rs.push(realization(
                    id("place", &st.id),
                    if is_map_type(&st.typ) { "solidity.mapping" } else { "solidity.state_var" },
                    format!("{c}.{}", st.id),
                    Some(l.trim().to_string()),
                )),
                None => gaps.push(json!({"element": id("place", &st.id), "reason": "no state variable declared for it"})),
            }
        }
        let events: BTreeSet<&str> = schema.events.iter().map(|e| e.id.as_str()).collect();
        let tests = pflow_solidity::harness::foundry::scenarios(&schema).ok();
        for f in &abi {
            let t = id("transition", &f.action);
            let sig = format!("function {}(", f.name);
            if !sol.contains(&sig) {
                gaps.push(json!({"element": t, "reason": "no function in the generated source"}));
                continue;
            }
            rs.push(realization(
                t.clone(),
                "solidity.function",
                format!("{c}.{}", f.name),
                None,
            ));
            if f.privileged {
                extras.push(json!({"attached_to": t, "artifact_kind": "solidity.modifier",
                    "symbol": format!("{c}.onlyOwner"), "text": "onlyOwner",
                    "note": "pflow-solidity adds onlyOwner to the actions on its privileged list (is_privileged_action); the net has no ACL element for it"}));
            }
            let ev = format!("event {}(", f.event);
            if sol.contains(&ev) {
                if events.contains(f.event.as_str()) {
                    rs.push(realization(
                        id("event", &f.event),
                        "solidity.event",
                        format!("{c}.{}", f.event),
                        None,
                    ));
                } else {
                    extras.push(json!({"attached_to": t, "artifact_kind": "solidity.event",
                        "symbol": format!("{c}.{}", f.event), "text": null,
                        "note": "pflow-solidity emits one event per transition; the net declares no event by this name"}));
                }
            }
            let action = schema.action_by_id(&f.action).unwrap();
            if let Ok(Some(ast)) = guard::compile(&action.guard) {
                if f.special {
                    gaps.push(json!({"element": id("guard", &f.action), "reason": "hand-written ZK-verified function: the guard is not translated"}));
                } else {
                    match pflow_solidity::GuardTranslator::new().translate_guard(&action.guard) {
                        Ok(lines) if lines.iter().all(|l| sol.contains(l.as_str())) => {
                            let sym = format!("{c}.{}", f.name);
                            rs.push(realization(id("guard", &f.action), "solidity.require", sym.clone(), Some(lines.join("\n"))));
                            for (i, (line, clause)) in lines.iter().zip(ast.conjuncts()).enumerate() {
                                let local = format!("{}/{}", f.action, i + 1);
                                rs.push(realization(id("clause", &local), "solidity.require", sym.clone(), Some(line.clone())));
                                if acl_rule(clause, &schema).is_some() {
                                    rs.push(realization(id("acl", &local), "solidity.require", sym.clone(), Some(line.clone())));
                                }
                            }
                        }
                        Ok(_) => gaps.push(json!({"element": id("guard", &f.action), "reason": "a require line is not in the generated source"})),
                        Err(e) => gaps.push(json!({"element": id("guard", &f.action), "reason": e.to_string()})),
                    }
                }
            }
            if let Some(sc) = tests
                .as_ref()
                .and_then(|v| v.iter().find(|s| s.action == f.action))
            {
                if sc.fires.is_some() {
                    rs.push(realization(
                        t.clone(),
                        "solidity.test",
                        format!("{c}Test.test_{}_fires", f.action),
                        None,
                    ));
                }
                if sc.rejects.is_some() {
                    rs.push(realization(
                        t.clone(),
                        "solidity.test",
                        format!("{c}Test.test_{}_rejects", f.action),
                        None,
                    ));
                }
            }
        }
        // The contract-level ownership surface every generated contract carries.
        for (kind, sym, needle) in [
            (
                "solidity.state_var",
                "contractOwner",
                "address public contractOwner;",
            ),
            ("solidity.modifier", "onlyOwner", "modifier onlyOwner()"),
            (
                "solidity.function",
                "transferOwnership",
                "function transferOwnership(",
            ),
            (
                "solidity.function",
                "renounceOwnership",
                "function renounceOwnership(",
            ),
            (
                "solidity.event",
                "OwnershipTransferred",
                "event OwnershipTransferred(",
            ),
            ("solidity.error", "Unauthorized", "error Unauthorized();"),
        ] {
            if sol.contains(needle) {
                extras.push(json!({"attached_to": net, "artifact_kind": kind,
                    "symbol": format!("{c}.{sym}"), "text": null,
                    "note": "pflow-solidity's built-in ownership model (an Ownable-like mixin the net does not declare)"}));
            }
        }
        sort_rows(&mut rs, "element");
        sort_rows(&mut extras, "attached_to");
        gaps.sort_by(|a, b| a["element"].as_str().cmp(&b["element"].as_str()));
        nets.push(json!({
            "net": net, "status": "generated", "reason": null,
            "file": format!("target/solidity-verify/production/{c}.sol"),
            "realizations": rs, "extras": extras, "gaps": gaps, "vectors": [],
        }));
    }
    nets.sort_by(|a, b| a["net"].as_str().cmp(&b["net"].as_str()));
    manifest("solidity", "pflow-solidity", standards_sha256, nets)
}

/// pflow-cel's realizations: each guard and clause as CEL text, each place
/// as a marking binding, each transition as a `validate_firing` target, and
/// every conformance vector of the net run through `validate_firing`.
pub fn cel(standards_sha256: &str) -> Value {
    let doc: Value = serde_json::from_str(CONFORMANCE_JSON).expect("conformance.json");
    let suite = format!("{CEL_SUITE}@{}", doc["version"]);
    let mut nets = Vec::new();
    for (net, schema) in catalog() {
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
                match pflow_cel::guard_to_cel(c, &schema) {
                    Ok(text) => {
                        let sym = format!("{net}.{}.guard[{}]", a.id, i + 1);
                        rs.push(realization(
                            id("clause", &local),
                            "cel.expression",
                            sym.clone(),
                            Some(text.clone()),
                        ));
                        if acl_rule(c, &schema).is_some() {
                            rs.push(realization(
                                id("acl", &local),
                                "cel.expression",
                                sym,
                                Some(text),
                            ));
                        }
                    }
                    Err(e) => {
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
                    v.kind.as_str() == e["violation"] && v.at == e["at"].as_str().unwrap_or("")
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
