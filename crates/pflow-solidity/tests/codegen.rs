//! go-pflow `codegen/solidity/codegen_test.go`, ported: the same schemas
//! (read from the JSON go-pflow marshals them to) and the same checks.

use pflow_tokenmodel::Schema;

fn schema(name: &str) -> Schema {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../pflow-tokenmodel/tests/fixtures/erc/go-pflow")
        .join(format!("{name}.schema.json"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn test_generate_erc020() {
    let sol = pflow_solidity::generate(&schema("TestToken")).unwrap();
    for want in [
        "contract TestToken",
        "mapping(address => uint256) public balances",
        "mapping(address => mapping(address => uint256)) public allowances",
        "function transfer(",
        "function approve(",
        "require(balances[from] >= amount",
        "require(to != address(0)",
        "event Transfer(",
        "function balanceOf(address account)",
    ] {
        assert!(sol.contains(want), "expected {want:?}");
    }
}

#[test]
fn test_generate_simple_schema() {
    let sol = pflow_solidity::generate(&schema("Counter")).unwrap();
    for want in [
        "contract Counter",
        "uint256 public count",
        "function increment(",
        "function decrement(",
        "require(count > 0",
    ] {
        assert!(sol.contains(want), "expected {want:?}");
    }
    // Deliberate differences from go-pflow (docs/solidity.md): the token
    // place starts at its initial marking, its arcs move one token, and the
    // place is not shadowed by a parameter named after it.
    assert!(sol.contains("uint256 public count = 100;"));
    assert!(sol.contains("function decrement() external {"));
    assert!(sol.contains("count -= 1;"));
}

#[test]
fn production_drops_only_the_test_helpers() {
    let s = pflow_tokenmodel::erc::bitwrap::erc020("T");
    let dev = pflow_solidity::generate(&s).unwrap();
    let prod = pflow_solidity::generate_production(&s).unwrap();
    assert!(dev.contains("function unsafeBecomeOwner()"));
    assert!(!prod.contains("unsafe"));
    assert!(dev.starts_with(
        prod.split("    // ============ Testing Helpers")
            .next()
            .unwrap()
            .trim_end_matches("}\n")
    ));
}

#[test]
fn untranslatable_guard_is_an_error_not_a_paste() {
    let mut s = pflow_tokenmodel::erc::bitwrap::erc020("T");
    s.actions[0].guard = "balances[from] / 2 >= amount".into();
    let err = pflow_solidity::generate(&s).unwrap_err();
    assert!(
        err.to_string().contains("operator / is not translated"),
        "{err}"
    );
}

#[test]
fn abi_matches_the_emitted_signatures() {
    for (_, _, s) in pflow_tokenmodel::erc::all() {
        let sol = pflow_solidity::generate(&s).unwrap();
        for f in pflow_solidity::abi(&s).unwrap() {
            if f.special {
                continue;
            }
            let params: Vec<String> = f
                .params
                .iter()
                .map(|p| format!("{} {}", p.typ, p.name))
                .collect();
            let sig = format!("function {}({}) external", f.name, params.join(", "));
            assert!(sol.contains(&sig), "{}: {sig}", s.name);
        }
    }
}
