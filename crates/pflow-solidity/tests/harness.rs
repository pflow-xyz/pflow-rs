//! The harness itself: which transitions it builds tests for, and that its
//! machine agrees with pflow-tokenmodel's own runtime where both apply.

use std::collections::{BTreeMap, BTreeSet};

use pflow_solidity::harness::{self, Call, Machine};
use pflow_tokenmodel::guard::{Address, Value};
use pflow_tokenmodel::{erc, Runtime, Schema};

/// Every ERC example transition gets a firing test, except these, and
/// why: the vault's asset balance has no producing transition (its asset
/// lives outside the net, so from the empty marking these four are dead),
/// and the poll's castVote is a Groth16 proof check, not arcs.
#[test]
fn coverage_is_pinned() {
    let expected_untested: BTreeSet<(&str, &str)> = [
        ("ERC4626", "deposit"),
        ("ERC4626", "mint"),
        ("ERC4626", "withdraw"),
        ("ERC4626", "redeem"),
        ("ZKPoll", "castVote"),
    ]
    .into();
    let mut untested = BTreeSet::new();
    let mut fires = 0;
    let mut rejects = 0;
    for (_, name, s) in erc::all() {
        for sc in harness::scenarios(&s).unwrap() {
            if sc.fires.is_some() {
                fires += 1;
            } else {
                untested.insert((name, sc.action.clone()));
            }
            rejects += sc.rejects.is_some() as usize;
        }
    }
    let untested: BTreeSet<(&str, &str)> = untested.iter().map(|(n, a)| (*n, a.as_str())).collect();
    assert_eq!(untested, expected_untested);
    assert_eq!((fires, rejects), (63, 52), "fires/rejects totals moved");
}

/// The harness reports the models whose own conservation constraint their
/// arcs break: go-pflow's ERC-20 and bitwrap's Combined count `totalSupply`
/// by mint calls (a scalar arc with no value moves one token) while the
/// balances move `amount`.
#[test]
fn constraint_violations_are_reported() {
    let mut found = BTreeMap::new();
    for (_, name, s) in erc::all() {
        for sc in harness::scenarios(&s).unwrap() {
            for v in sc.violations {
                found.entry(name).or_insert_with(BTreeSet::new).insert(v);
            }
        }
    }
    let want: BTreeMap<&str, BTreeSet<String>> = [
        ("ERC20Token", BTreeSet::from(["conservation".to_string()])),
        (
            "Combined",
            BTreeSet::from(["fungibleConservation".to_string()]),
        ),
    ]
    .into();
    assert_eq!(found, want);
}

fn call(action: &str) -> Call {
    Call {
        action: action.into(),
        caller: Address::from_u128(0x1001),
        args: BTreeMap::new(),
    }
}

/// On token places the machine and `pflow_tokenmodel::Runtime` (the shared
/// Petri-net firing rule) fire the same way, from go-pflow's Counter.
#[test]
fn machine_agrees_with_tokenmodel_runtime_on_token_places() {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../pflow-tokenmodel/tests/fixtures/erc/go-pflow/Counter.schema.json");
    let s: Schema = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut m = Machine::new(&s, Address::from_u128(0x1000)).unwrap();
    let mut rt = Runtime::new(s.clone());
    rt.check_constraints = false;
    let script = ["decrement", "decrement", "increment", "decrement"]
        .into_iter()
        .chain(std::iter::repeat_n("decrement", 120));
    for action in script {
        let fired = m.fire(&call(action)).unwrap().fired();
        assert_eq!(fired, rt.enabled(action), "{action} enabled");
        if fired {
            rt.execute(action).unwrap();
        }
        let count = match m.read(&("count".into(), vec![])) {
            Value::Uint(n) => n as i64,
            v => panic!("{v}"),
        };
        assert_eq!(count, rt.tokens("count"), "after {action}");
    }
    assert_eq!(rt.tokens("count"), 0);
}

#[test]
fn reverted_call_leaves_the_machine_unchanged() {
    let s = erc::bitwrap::erc020("T");
    let mut m = Machine::new(&s, Address::from_u128(0x1000)).unwrap();
    let before = m.storage.clone();
    let mut c = call("transfer");
    c.args
        .insert("from".into(), Value::Address(Address::from_u128(0x1001)));
    c.args
        .insert("to".into(), Value::Address(Address::from_u128(0x1002)));
    c.args.insert("amount".into(), Value::Uint(5));
    assert!(!m.fire(&c).unwrap().fired());
    assert_eq!((m.storage, m.seq), (before, 0));
}
