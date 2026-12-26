//! The clean-machine check of scripts/package-check.sh: a project that
//! depends on the five crates only as packaged, never on this repository.
//!
//! 1. Solidity from the ERC-20 token net, by both generators.
//! 2. Every conformance vector and trace through pflow-cel. The vectors are
//!    the copy pflow-solidity's package carries, so the two crates are held
//!    to one file here as they are in the repository.
//!
//! Passing means the packages agree with the vectors, and no more than that.

use pflow_cel::{canonical, propose_firing, validate_firing, Marking, Net, Violation};
use pflow_solidity::standard::vectors::{suite, CONFORMANCE_JSON};
use pflow_tokenmodel::{erc, standards};
use serde_json::Value;

fn object(v: &Value) -> Marking {
    serde_json::from_value(v.clone()).expect("an object")
}

fn array<'a>(doc: &'a Value, key: &str) -> &'a Vec<Value> {
    let a = doc[key].as_array().unwrap_or_else(|| panic!("no {key}"));
    assert!(!a.is_empty(), "{key} is empty: nothing would be checked");
    a
}

/// Whether a refusal is the one `expect` names: rule, place and error.
fn refuses(v: &Violation, expect: &Value) -> bool {
    expect["valid"] == false
        && v.kind.as_str() == expect["violation"]
        && v.at == expect["at"].as_str().unwrap_or("")
        && v.error == expect["error"].as_str().unwrap_or("")
}

fn main() {
    // pflow-core and pflow-metamodel, used directly so that they are linked.
    let queue = pflow_core::PetriNet::build().place("p", 1.0).done();
    assert_eq!(queue.set_state(None)["p"], 1.0);
    assert!(pflow_metamodel::Model::default().initial_marking().is_empty());

    let port = pflow_solidity::generate(&erc::bitwrap::erc020("MyToken")).expect("generate");
    assert!(port.contains("contract MyToken {"));
    assert!(port.contains("function transfer("));
    let net = standards::all()
        .into_iter()
        .find(|s| s.id == "pflow/ERC20")
        .expect("pflow/ERC20");
    let c = pflow_solidity::standard::emit(&net).expect("emit pflow/ERC20");
    assert!(c.source.contains("contract ERC20"));
    assert!(c.source.contains("function transfer("));
    if let Some(dir) = std::env::args().nth(1) {
        let dir = std::path::Path::new(&dir);
        std::fs::write(dir.join("MyToken.sol"), &port).expect("write MyToken.sol");
        std::fs::write(dir.join("ERC20.sol"), &c.source).expect("write ERC20.sol");
    }
    println!(
        "solidity: MyToken.sol {} lines, ERC20.sol {} lines (generated, not compiled here)",
        port.lines().count(),
        c.source.lines().count()
    );

    let doc: Value = serde_json::from_str(CONFORMANCE_JSON).expect("the vectors parse");
    let nets: std::collections::BTreeMap<String, Net> =
        serde_json::from_value(doc["nets"].clone()).expect("nets");
    let net = |v: &Value| &nets[v["net"].as_str().expect("net")];
    let mut failures = Vec::new();

    let firings = array(&doc, "firings");
    for f in firings {
        let got = validate_firing(
            net(f),
            &object(&f["marking_in"]),
            f["transition"].as_str().expect("transition"),
            &object(&f["bindings"]),
            &object(&f["marking_out"]),
        );
        let ok = match &got {
            Ok(()) => f["expect"]["valid"] == true,
            Err(v) => refuses(v, &f["expect"]),
        };
        if !ok {
            failures.push(format!("{}: want {}, got {got:?}", f["name"], f["expect"]));
        }
    }

    let traces = array(&doc, "traces");
    let mut steps = 0;
    for t in traces {
        let n = net(t);
        let mut m = object(&t["initial"]);
        for s in array(t, "steps") {
            steps += 1;
            let name = s["transition"].as_str().expect("transition");
            let ok = match propose_firing(n, &m, name, &object(&s["bindings"])) {
                Ok(out) => {
                    let same = s["expect"]["valid"] == true
                        && out == canonical(n, &object(&s["marking"]));
                    m = out;
                    same
                }
                Err(v) => refuses(&v, &s["expect"]),
            };
            if !ok {
                failures.push(format!("{} step {steps} {name}: want {}", t["name"], s["expect"]));
            }
        }
    }

    if !failures.is_empty() {
        eprintln!("{} disagree with {}:", failures.len(), suite());
        failures.iter().take(20).for_each(|f| eprintln!("  {f}"));
        std::process::exit(1);
    }
    println!(
        "{}: pflow-cel agrees on {} firings and {} traces ({steps} steps)",
        suite(),
        firings.len(),
        traces.len()
    );
}
