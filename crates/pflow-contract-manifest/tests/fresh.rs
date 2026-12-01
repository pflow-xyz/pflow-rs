//! The committed manifests are what the crate generates now, byte for byte.
//! After a change to a schema or a backend, rewrite them with
//! `make contract-manifests` and review the diff.

#[test]
fn manifests_are_fresh() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests");
    let mut stale = Vec::new();
    for (name, body) in pflow_contract_manifest::all() {
        let path = format!("{dir}/{name}");
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        if committed != body {
            stale.push(name);
        }
    }
    assert!(
        stale.is_empty(),
        "stale manifests (run make contract-manifests): {stale:?}"
    );
}

#[test]
fn generation_is_deterministic() {
    assert_eq!(
        pflow_contract_manifest::all(),
        pflow_contract_manifest::all()
    );
}

#[test]
fn every_cel_vector_of_a_standard_passes() {
    let v: serde_json::Value = serde_json::from_str(&pflow_contract_manifest::all()[2].1).unwrap();
    let mut n = 0;
    for net in v["nets"].as_array().unwrap() {
        for x in net["vectors"].as_array().unwrap() {
            assert_eq!(x["result"], "pass", "{}", x["id"]);
            n += 1;
        }
    }
    assert!(n >= 40, "too few vectors: {n}");
}

#[test]
fn every_reference_names_an_element_of_the_dump() {
    let all = pflow_contract_manifest::all();
    let std: serde_json::Value = serde_json::from_str(&all[0].1).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for s in std["standards"].as_array().unwrap() {
        ids.insert(s["id"].as_str().unwrap().to_string());
        for e in s["elements"].as_array().unwrap() {
            ids.insert(e["id"].as_str().unwrap().to_string());
        }
    }
    for (name, body) in &all[1..] {
        let m: serde_json::Value = serde_json::from_str(body).unwrap();
        for net in m["nets"].as_array().unwrap() {
            for r in net["realizations"].as_array().unwrap() {
                assert!(
                    ids.contains(r["element"].as_str().unwrap()),
                    "{name}: {}",
                    r["element"]
                );
            }
            for r in net["extras"].as_array().unwrap() {
                assert!(
                    ids.contains(r["attached_to"].as_str().unwrap()),
                    "{name}: {}",
                    r["attached_to"]
                );
            }
        }
    }
}

#[test]
fn parity_tables_are_fresh() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let table = pflow_contract_manifest::current_parity_table();
    for (doc, prefix) in pflow_contract_manifest::PARITY_DOCS {
        let text = std::fs::read_to_string(root.join(doc)).unwrap();
        let want = pflow_contract_manifest::with_parity_table(&text, &table, prefix)
            .unwrap_or_else(|| panic!("{doc}: no parity table markers"));
        assert_eq!(
            text, want,
            "{doc}: stale parity table (run make contract-manifests)"
        );
    }
}

#[test]
fn every_standard_element_is_in_the_dump() {
    let std: serde_json::Value =
        serde_json::from_str(&pflow_contract_manifest::all()[0].1).unwrap();
    for (st, s) in pflow_tokenmodel::standards::all()
        .iter()
        .zip(std["standards"].as_array().unwrap())
    {
        let dump: std::collections::BTreeSet<String> = s["elements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            dump,
            pflow_tokenmodel::standards::element_ids(&st.id, &st.schema),
            "{}",
            st.id
        );
    }
}

#[test]
fn both_realization_manifests_name_one_suite_and_version() {
    // The label is read off the pinned conformance file, once, for both.
    assert_eq!(
        pflow_contract_manifest::suite(),
        "pflow-cel/conformance.json@5"
    );
    let all = pflow_contract_manifest::all();
    for (name, body) in &all {
        let m: serde_json::Value = serde_json::from_str(body).unwrap();
        // The standards dump is 1.1; format 1.2 adds artifact kinds only, so
        // the realization manifests are 1.2.
        let want = if name == &"standards.json" { 1.1 } else { 1.2 };
        assert_eq!(m["version"], serde_json::json!(want), "{name}");
        assert_eq!(m["format"], "pflow-contract-manifest", "{name}");
        if name == &"standards.json" {
            continue;
        }
        for net in m["nets"].as_array().unwrap() {
            for v in net["vectors"].as_array().unwrap() {
                assert_eq!(v["suite"], pflow_contract_manifest::suite(), "{name}");
            }
        }
    }
}

#[test]
fn clause_acl_rules_are_emitted() {
    let std: serde_json::Value =
        serde_json::from_str(&pflow_contract_manifest::all()[0].1).unwrap();
    let rule = |id: &str| -> Option<String> {
        std["standards"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|s| s["elements"].as_array().unwrap())
            .find(|e| e["id"] == id)
            .map(|e| e["rule"].as_str().unwrap().to_string())
    };
    assert_eq!(
        rule("pflow/ERC20#acl:transferFrom/1").as_deref(),
        Some("allowance")
    );
    assert_eq!(
        rule("pflow/ERC721#acl:transferFrom/3").as_deref(),
        Some("operator")
    );
    assert_eq!(
        rule("pflow/ERC5725#acl:revoke/1").as_deref(),
        Some("caller")
    );
    assert_eq!(
        rule("pflow/ERC20#acl:mint/onlyRole").as_deref(),
        Some("role")
    );
    // A balance check is not an ACL rule.
    assert_eq!(rule("pflow/ERC20#acl:transfer/2"), None);
}

/// The kinds of element pflow-cel realizes: every place (a binding), every
/// transition (a `validate_firing` target), every guard, guard clause and
/// ACL rule (CEL text).
const CEL_KINDS: [&str; 5] = ["place", "transition", "guard", "clause", "acl"];

fn realized(manifest: &str) -> std::collections::BTreeSet<String> {
    let m: serde_json::Value = serde_json::from_str(manifest).unwrap();
    m["nets"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|n| n["realizations"].as_array().unwrap())
        .map(|r| r["element"].as_str().unwrap().to_string())
        .collect()
}

fn kind_of(id: &str) -> &str {
    id.split_once('#')
        .and_then(|(_, rest)| rest.split_once(':'))
        .map(|(k, _)| k)
        .unwrap()
}

#[test]
fn every_clause_is_realized_by_both_backends() {
    // Every guard clause in standards::element_ids, hasRole and
    // getRoleAdmin ones included, has a CEL and a Solidity realization;
    // and the CEL manifest realizes every element of the kinds it covers,
    // with no gaps.
    let all = pflow_contract_manifest::all();
    let (sol, cel) = (realized(&all[1].1), realized(&all[2].1));
    let mut missing = Vec::new();
    let mut clauses = 0;
    for st in pflow_tokenmodel::standards::all() {
        for id in pflow_tokenmodel::standards::element_ids(&st.id, &st.schema) {
            let kind = kind_of(&id);
            if kind == "clause" {
                clauses += 1;
                if !sol.contains(&id) {
                    missing.push(format!("solidity: {id}"));
                }
            }
            if CEL_KINDS.contains(&kind) && !cel.contains(&id) {
                missing.push(format!("cel: {id}"));
            }
        }
    }
    assert!(clauses >= 300, "too few clauses: {clauses}");
    assert!(missing.is_empty(), "unrealized elements: {missing:#?}");
    let m: serde_json::Value = serde_json::from_str(&all[2].1).unwrap();
    for net in m["nets"].as_array().unwrap() {
        assert_eq!(net["gaps"], serde_json::json!([]), "{}", net["net"]);
    }
}

#[test]
fn clause_cel_is_the_guard_cel_conformance_carries() {
    // A transition's clauses, joined left to right with `&&`, are the CEL
    // text conformance.json's `guards` carry for it, byte for byte.
    let conf: serde_json::Value =
        serde_json::from_str(pflow_contract_manifest::CONFORMANCE_JSON).unwrap();
    let all = pflow_contract_manifest::all();
    let m: serde_json::Value = serde_json::from_str(&all[2].1).unwrap();
    let mut checked = 0;
    for net in m["nets"].as_array().unwrap() {
        let id = net["net"].as_str().unwrap();
        let mut clauses: std::collections::BTreeMap<&str, Vec<(usize, &str)>> = Default::default();
        for r in net["realizations"].as_array().unwrap() {
            let e = r["element"].as_str().unwrap();
            let Some(local) = e.strip_prefix(&format!("{id}#clause:")) else {
                continue;
            };
            let (t, i) = local.rsplit_once('/').unwrap();
            clauses
                .entry(t)
                .or_default()
                .push((i.parse().unwrap(), r["text"].as_str().unwrap()));
        }
        for (t, mut cs) in clauses {
            cs.sort();
            let joined = cs
                .iter()
                .map(|(_, c)| c.to_string())
                .reduce(|acc, c| format!("({acc} && {c})"))
                .unwrap();
            let want = conf["guards"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["net"] == id && g["transition"] == t)
                .unwrap_or_else(|| panic!("{id}.{t}: no guard in conformance.json"));
            assert_eq!(want["cel"].as_str().unwrap(), joined, "{id}.{t}");
            checked += 1;
        }
    }
    assert!(checked >= 100, "too few guards checked: {checked}");
}

/// B9: a vector Solidity does not run names the "not a call" class it was
/// skipped for, one the vector carries, from the file's vocabulary.
#[test]
fn not_a_contract_call_names_its_class() {
    let doc: serde_json::Value = serde_json::from_str(pflow_contract_manifest::CONFORMANCE_JSON).unwrap();
    let classes = doc["not_a_call_classes"].as_object().unwrap();
    let carried = |id: &str| -> Vec<String> {
        doc["firings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == id)
            .and_then(|f| f["not_a_call"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|c| c.as_str().unwrap().to_string())
            .collect()
    };
    let all = pflow_contract_manifest::all();
    let sol: serde_json::Value = serde_json::from_str(&all[1].1).unwrap();
    let mut n = 0;
    for net in sol["nets"].as_array().unwrap() {
        for v in net["vectors"].as_array().unwrap() {
            let id = v["id"].as_str().unwrap();
            if v["result"] == "not_a_contract_call" {
                let c = v["not_a_call"].as_str().unwrap_or_else(|| panic!("{id}: no class"));
                assert!(classes.contains_key(c), "{id}: {c} is not in the vocabulary");
                assert!(carried(id).iter().any(|x| x == c), "{id}: the vector does not carry {c}");
                n += 1;
            } else {
                assert!(v.get("not_a_call").is_none(), "{id}");
            }
        }
    }
    assert!(n > 0);
}

/// R3: README.md's denominator table is what the manifests say.
#[test]
fn denominator_table_is_fresh() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join("README.md")).unwrap();
    let table = pflow_contract_manifest::current_denominator_table();
    let want = pflow_contract_manifest::with_denominator_table(&text, &table)
        .expect("README.md: no denominator table markers");
    assert_eq!(text, want, "README.md: stale denominator table (run make contract-manifests)");
}
