//! The worked example in docs/cel-validation.md, and the initial-marking
//! constructors.

use pflow_cel::{
    action_guard_cel, initial_marking, point, propose_firing, tensor, unit, validate_firing, Kind,
    Marking, Net,
};
use pflow_tokenmodel::erc;
use serde_json::{json, Value};

const A: &str = "0x00000000000000000000000000000000000000a1";
const B: &str = "0x00000000000000000000000000000000000000b0";

fn obj(v: Value) -> Marking {
    serde_json::from_value(v).unwrap()
}

#[test]
fn erc20_transfer_worked_example() {
    let net = Net::new(erc::go_pflow::erc020("ERC20Token"));
    assert_eq!(
        action_guard_cel(&net.schema, "transfer").unwrap().unwrap(),
        "(((from in balances ? balances[from] : 0) >= amount) && \
         (to != \"0x0000000000000000000000000000000000000000\"))"
    );
    let m_in = obj(json!({"totalSupply": 100, "balances": {A: 60, B: 40}}));
    let b = obj(json!({"from": A, "to": B, "amount": 25}));
    let m_out = obj(json!({"totalSupply": 100, "balances": {A: 35, B: 65}}));
    assert_eq!(validate_firing(&net, &m_in, "transfer", &b, &m_out), Ok(()));
    assert_eq!(
        propose_firing(&net, &m_in, "transfer", &b).unwrap(),
        m_out
            .clone()
            .into_iter()
            .chain([("allowances".to_string(), json!({}))])
            .collect()
    );

    let tampered = obj(json!({"totalSupply": 100, "balances": {A: 35, B: 66}}));
    let v = validate_firing(&net, &m_in, "transfer", &b, &tampered).unwrap_err();
    assert_eq!((v.kind, v.at.as_str()), (Kind::MarkingMismatch, "balances"));

    let overdraft = obj(json!({"from": A, "to": B, "amount": 61}));
    let v = validate_firing(&net, &m_in, "transfer", &overdraft, &m_out).unwrap_err();
    assert_eq!(v.kind, Kind::GuardFalse);
}

#[test]
fn initial_marking_is_the_tensor_of_points() {
    let net = Net::new(erc::bitwrap::erc05725("ERC5725"));
    let mut m = unit();
    for st in &net.schema.states {
        m = tensor(m, point(st)).unwrap();
    }
    assert_eq!(initial_marking(&net).unwrap(), m);
    assert_eq!(m["nextTokenId"], json!(1));
    let st = &net.schema.states[0];
    assert!(
        tensor(point(st), point(st)).is_err(),
        "a place has one initial value"
    );
}
