//! A Foundry project with every canonical standard's contract and the
//! tests that hold it to the conformance vectors: `make verify` writes it
//! and runs `forge test` in it.
//!
//! Layout: `src/<Name>.sol` per standard (the artifact), `src/vectors/` the
//! contracts for the other nets the vector file names (go-pflow, bitwrap,
//! pflow-cel's own), `test/<Name>.t.sol` the vector tests per net, and
//! `test/oz/` the differential tests against OpenZeppelin (vendored,
//! `tests/oz/` in this crate).

use std::collections::BTreeMap;
use std::path::Path;

use pflow_tokenmodel::firing::Net;
use pflow_tokenmodel::standards::Standard;
use serde_json::Value;

use super::vectors::{self, Case, Vector};
use super::{emit, emit_standard, Contract};

/// The solc and the settings every project uses. `via_ir`: the guards'
/// three-valued conjuncts and the event snapshots need more stack slots
/// than the legacy pipeline gives a function.
pub const FOUNDRY_TOML: &str = "[profile.default]\nsrc = \"src\"\ntest = \"test\"\nout = \"out\"\nlibs = []\nsolc_version = \"0.8.28\"\nvia_ir = true\noptimizer = true\noptimizer_runs = 200\n";

/// The conformance suite's label in the manifest (`pflow-cel/conformance.json@2`).
pub fn suite_label(doc: &Value) -> String {
    format!("pflow-cel/conformance.json@{}", doc["version"])
}

/// One net's results.
#[derive(Debug, Clone)]
pub struct NetReport {
    pub net: String,
    pub contract: Option<Contract>,
    pub refused: Option<String>,
    pub cases: Vec<Case>,
}

impl NetReport {
    pub fn run(&self) -> impl Iterator<Item = &Case> {
        self.cases.iter().filter(|c| c.test.is_ok())
    }
    pub fn not_applicable(&self) -> impl Iterator<Item = (&Case, &String)> {
        self.cases.iter().filter_map(|c| c.test.as_ref().err().map(|e| (c, e)))
    }
    pub fn disagreements(&self) -> impl Iterator<Item = (&Case, &String)> {
        self.cases.iter().filter_map(|c| match &c.test {
            Ok(t) => t.disagreement.as_ref().map(|d| (c, d)),
            Err(_) => None,
        })
    }
}

/// Whether two schemas are the same net (initial markings and genesis
/// aside): the vector file's instantiated standard against the standard.
pub fn same_net(a: &pflow_tokenmodel::Schema, b: &pflow_tokenmodel::Schema) -> bool {
    let strip = |s: &pflow_tokenmodel::Schema| {
        let mut s = s.clone();
        s.genesis.clear();
        for st in &mut s.states {
            st.initial = None;
        }
        serde_json::to_value(&s).unwrap()
    };
    strip(a) == strip(b)
}

/// Every net the suites name, compiled, with its cases. `walk_seeds`
/// adds the walk vectors of each standard.
pub fn reports(conformance: &Value, walk_seeds: u64) -> Result<Vec<NetReport>, String> {
    let label = suite_label(conformance);
    let (nets, vecs) = vectors::load(conformance, &label)?;
    let mut by_net: BTreeMap<String, Vec<Vector>> = BTreeMap::new();
    for v in vecs {
        by_net.entry(v.net.clone()).or_default().push(v);
    }
    let mut out = Vec::new();
    let stds: Vec<Standard> = pflow_tokenmodel::standards::all();
    for std in &stds {
        let mut vs = by_net.remove(&std.id).unwrap_or_default();
        if walk_seeds > 0 {
            vs.extend(vectors::walk_vectors(std, walk_seeds));
        }
        let c = emit_standard(std);
        let net = nets
            .get(&std.id)
            .cloned()
            .unwrap_or_else(|| Net::new(std.schema.clone()));
        out.push(report(&std.id, c, &net, &vs, Some(&std.schema)));
    }
    for (id, vs) in by_net {
        let Some(net) = nets.get(&id) else {
            out.push(NetReport {
                net: id.clone(),
                contract: None,
                refused: Some("the vector file has no such net".into()),
                cases: Vec::new(),
            });
            continue;
        };
        let c = emit(&id, &id, &net.schema, &BTreeMap::new(), &net.capacity);
        out.push(report(&id, c, net, &vs, None));
    }
    Ok(out)
}

fn report(id: &str, c: Result<Contract, String>, net: &Net, vs: &[Vector], canonical: Option<&pflow_tokenmodel::Schema>) -> NetReport {
    match c {
        Err(e) => NetReport {
            net: id.into(),
            contract: None,
            refused: Some(e),
            cases: Vec::new(),
        },
        Ok(c) => {
            let mut cases = Vec::new();
            for (i, v) in vs.iter().enumerate() {
                let file_net_matches = v.suite.starts_with("pflow-solidity/")
                    || canonical.map(|s| same_net(s, &net.schema)).unwrap_or(true);
                if !file_net_matches {
                    cases.push(Case {
                        vector: v.clone(),
                        test: Err("the vector file's net differs from the standard the contract is compiled from".into()),
                    });
                    continue;
                }
                let mut v = v.clone();
                if v.suite.starts_with("pflow-solidity/") {
                    // A walk binds every name its client draws; keep the
                    // ones the transaction carries.
                    if let Some(p) = c.plan(&v.transition) {
                        v.bindings.retain(|k, _| {
                            k == "caller"
                                || p.params.iter().any(|x| &x.name == k)
                                || p.declared.iter().any(|x| &x.name == k)
                                || p.derived.iter().any(|x| &x.name == k)
                        });
                    }
                }
                cases.push(vectors::case(&c, net, &v, i));
            }
            NetReport {
                net: id.into(),
                contract: Some(c),
                refused: None,
                cases,
            }
        }
    }
}

/// Writes the project. Returns the reports.
pub fn write_project(dir: &Path, conformance: &Value, walk_seeds: u64) -> Result<Vec<NetReport>, Box<dyn std::error::Error>> {
    let reports = reports(conformance, walk_seeds)?;
    std::fs::create_dir_all(dir.join("src/vectors"))?;
    std::fs::create_dir_all(dir.join("test"))?;
    std::fs::write(dir.join("foundry.toml"), FOUNDRY_TOML)?;
    for r in &reports {
        let Some(c) = &r.contract else { continue };
        let canonical = r.net.starts_with("pflow/");
        let (src, import) = if canonical {
            (dir.join("src").join(format!("{}.sol", c.name)), format!("../src/{}.sol", c.name))
        } else {
            (dir.join("src/vectors").join(format!("{}.sol", c.name)), format!("../src/vectors/{}.sol", c.name))
        };
        std::fs::write(&src, &c.source)?;
        std::fs::write(
            dir.join("test").join(format!("{}.t.sol", c.name)),
            vectors::test_file(c, &import, &r.cases)?,
        )?;
    }
    super::oz::write(dir)?;
    Ok(reports)
}
