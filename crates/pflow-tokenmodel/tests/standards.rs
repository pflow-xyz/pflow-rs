//! The canonical standards (`pflow_tokenmodel::standards`): every one
//! validates, its guards and access modifiers are portable, its element
//! refs name real elements, its constraints hold over seeded random walks
//! in `Runtime`, every action can fire from genesis, and the dump is the
//! committed `testdata/standards.json`.

use std::collections::{BTreeMap, BTreeSet};

use pflow_tokenmodel::acl;
use pflow_tokenmodel::firing::{self, constraint, eval, value, Bindings, Kind};
use pflow_tokenmodel::guard::Node;
use pflow_tokenmodel::standards::walk::{self, deploy, genesis_args, ADMIN, B, C, MINTER, ZERO};
use pflow_tokenmodel::standards::{self, MINTER_ROLE_ID};
use pflow_tokenmodel::Runtime;
use serde_json::{json, Value};

const ADMIN_ROLE: &str = acl::DEFAULT_ADMIN_ROLE_ID;

#[test]
fn the_list_is_fixed() {
    let ids: Vec<String> = standards::all().into_iter().map(|s| s.id).collect();
    assert_eq!(
        ids,
        [
            "Ownable",
            "AccessControl",
            "AccessControlEnumerable",
            "ERC20",
            "ERC721",
            "ERC1155",
            "ERC2612",
            "ERC1363",
            "ERC4626",
            "ERC4907",
            "ERC5192",
            "ERC5725",
            "ZKPoll",
            "Combined"
        ]
        .map(|n| format!("pflow/{n}"))
    );
}

#[test]
fn minter_role_is_keccak_of_its_name() {
    use sha3::{Digest, Keccak256};
    let h = Keccak256::digest(b"MINTER_ROLE");
    assert_eq!(format!("0x{}", hex(&h)), MINTER_ROLE_ID);
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn every_standard_validates() {
    for s in standards::all() {
        let sch = &s.schema;
        sch.validate().unwrap_or_else(|e| panic!("{}: {e}", s.id));
        for a in &sch.actions {
            let g =
                acl::effective_guard(sch, a).unwrap_or_else(|e| panic!("{} {}: {e}", s.id, a.id));
            if let Some(g) = &g {
                eval::portable(g).unwrap_or_else(|e| panic!("{} {}: {e}", s.id, a.id));
            }
            // Every declared binding is read by the guard, and none is a place.
            let used = g.as_ref().map(identifiers).unwrap_or_default();
            for b in &a.bindings {
                assert!(
                    used.contains(&b.name),
                    "{} {}: binding {} unused",
                    s.id,
                    a.id,
                    b.name
                );
                assert!(
                    sch.state_by_id(&b.name).is_none(),
                    "{} {}: {}",
                    s.id,
                    a.id,
                    b.name
                );
            }
            if !a.event_id.is_empty() {
                let e = &a.event_id;
                assert!(
                    sch.event_by_id(e).is_some(),
                    "{} {}: no event {e}",
                    s.id,
                    a.id
                );
            }
        }
        // Every arc's leaf matches its arity, and literal values fit.
        for arc in &sch.arcs {
            let place = sch
                .state_by_id(&arc.source)
                .or_else(|| sch.state_by_id(&arc.target))
                .unwrap();
            let t = value::state_type(place);
            assert_eq!(
                arc.keys.len(),
                t.depth(),
                "{} arc {}->{}",
                s.id,
                arc.source,
                arc.target
            );
            // A key or value names a transaction binding, never a place
            // (a binding may not shadow one).
            for n in arc
                .keys
                .iter()
                .map(String::as_str)
                .chain([firing::arc_value_name(sch, arc, &Bindings::new())])
            {
                assert!(
                    sch.state_by_id(n).is_none(),
                    "{} arc {}->{}: {n} is a place",
                    s.id,
                    arc.source,
                    arc.target
                );
            }
        }
        // Every role an action names is declared; every struct type is.
        for st in &sch.states {
            let t = value::state_type(st);
            assert_ne!(
                value::class_of(sch, t.leaf()),
                value::LeafClass::Opaque,
                "{} {}: unknown type {}",
                s.id,
                st.id,
                st.typ
            );
        }
        // The instantiated initial marking is well formed.
        let inst = sch.instantiate(&genesis_args()).unwrap();
        let rt = Runtime::new(inst.clone());
        firing::check_marking(&inst, &rt.marking_json(), "genesis")
            .unwrap_or_else(|e| panic!("{}: {e}", s.id));
        // Refs name real elements.
        let ids = standards::element_ids(&s.id, sch);
        for k in s.element_refs.keys() {
            assert!(ids.contains(k), "{}: ref key {k} is not an element", s.id);
        }
        for inc in &s.includes {
            for l in &inc.links {
                assert!(ids.contains(&l.from), "{}: link from {}", s.id, l.from);
            }
        }
        // Integers stay within int64 by construction (serde would refuse
        // anything else); every initial value is an int64.
        for st in &inst.states {
            if let Some(v) = &st.initial {
                value::check_integers(v).unwrap();
            }
        }
    }
}

fn identifiers(n: &Node) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    n.walk(&mut |x| {
        if let Node::Identifier(i) = x {
            out.insert(i.clone());
        }
    });
    out
}

#[test]
fn dump_is_committed() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/standards.json");
    let want = std::fs::read_to_string(path).unwrap_or_default();
    let got = standards::dump();
    assert!(
        want == got,
        "testdata/standards.json is stale: cargo run -p pflow-tokenmodel --example standards_dump > crates/pflow-tokenmodel/testdata/standards.json"
    );
}

#[test]
fn constraints_hold_on_random_walks_and_every_action_fires() {
    for s in standards::all() {
        let mut fired: BTreeMap<String, usize> = BTreeMap::new();
        for seed in 1..=40u64 {
            let rt = deploy(&s);
            assert!(
                constraint::violations(&rt.schema, &rt.marking_json()).is_empty(),
                "{} genesis",
                s.id
            );
            walk::walk(&s, seed, walk::steps_for(&s), &mut |rt, st| match st.result {
                Ok(()) => {
                    *fired.entry(st.action.to_string()).or_default() += 1;
                    let v = constraint::violations(&rt.schema, st.after);
                    assert!(
                        v.is_empty(),
                        "{} seed {seed}: {} {:?} broke {v:?}\nbefore {:?}\nafter {:?}",
                        s.id,
                        st.action,
                        st.bindings,
                        st.before,
                        st.after
                    );
                }
                Err(e) => {
                    assert_eq!(st.after, st.before, "{}: a refused {} changed the marking", s.id, st.action);
                    assert!(
                        !matches!(
                            e.kind,
                            Kind::MalformedMarking | Kind::UnsupportedArc | Kind::GuardUntranslatable
                        ),
                        "{} {}: {e}",
                        s.id,
                        st.action
                    );
                }
            });
        }
        let dead: Vec<&String> = s
            .schema
            .actions
            .iter()
            .map(|a| &a.id)
            .filter(|a| !fired.contains_key(*a))
            .collect();
        assert!(
            dead.is_empty(),
            "{}: never fired from genesis: {dead:?} (fired {fired:?})",
            s.id
        );
    }
}

// ---- ACL vectors ----

fn bind(pairs: &[(&str, Value)]) -> Bindings {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

fn kind_of(r: Result<(), firing::Violation>) -> Option<&'static str> {
    r.err().map(|v| v.kind.as_str())
}

#[test]
fn ownable_vectors() {
    let s = standards::get("ERC4626").unwrap();
    let mut rt = deploy(&s);
    let fund = |who: &str| {
        bind(&[
            ("caller", json!(who)),
            ("to", json!(B)),
            ("assets", json!(10)),
        ])
    };
    // The owner may; a stranger may not.
    assert_eq!(kind_of(rt.fire("fundAssets", &fund(ADMIN))), None);
    assert_eq!(
        kind_of(rt.fire("fundAssets", &fund(B))),
        Some("unauthorized")
    );
    // Not to the zero address (OwnableInvalidOwner).
    let xfer = |who: &str, to: &str| bind(&[("caller", json!(who)), ("newOwner", json!(to))]);
    assert_eq!(
        kind_of(rt.fire("transferOwnership", &xfer(ADMIN, ZERO))),
        Some("guard_false")
    );
    assert_eq!(
        kind_of(rt.fire("transferOwnership", &xfer(B, C))),
        Some("unauthorized")
    );
    assert_eq!(kind_of(rt.fire("transferOwnership", &xfer(ADMIN, B))), None);
    assert_eq!(rt.marking_json()["owner"], json!(B));
    assert_eq!(
        kind_of(rt.fire("fundAssets", &fund(ADMIN))),
        Some("unauthorized")
    );
    assert_eq!(kind_of(rt.fire("fundAssets", &fund(B))), None);
    // Renouncing leaves no owner: nobody passes onlyOwner again.
    assert_eq!(
        kind_of(rt.fire("renounceOwnership", &bind(&[("caller", json!(B))]))),
        None
    );
    assert_eq!(rt.marking_json()["owner"], json!(ZERO));
    for who in [ADMIN, B, C] {
        assert_eq!(
            kind_of(rt.fire("fundAssets", &fund(who))),
            Some("unauthorized")
        );
    }
}

#[test]
fn access_control_vectors() {
    let s = standards::get("ERC20").unwrap();
    let mut rt = deploy(&s);
    let mint = |who: &str| {
        bind(&[
            ("caller", json!(who)),
            ("to", json!(C)),
            ("amount", json!(5)),
        ])
    };
    // A member may mint; the admin, not a member of MINTER_ROLE, may not.
    assert_eq!(kind_of(rt.fire("mint", &mint(MINTER))), None);
    assert_eq!(kind_of(rt.fire("mint", &mint(ADMIN))), Some("unauthorized"));
    assert_eq!(kind_of(rt.fire("mint", &mint(B))), Some("unauthorized"));
    // The role's admin (DEFAULT_ADMIN_ROLE) grants it; a non-admin cannot.
    let role = |who: &str, t: &str| {
        bind(&[
            ("caller", json!(who)),
            ("role", json!(MINTER_ROLE_ID)),
            (t, json!(B)),
        ])
    };
    assert_eq!(
        kind_of(rt.fire("grantRole", &role(B, "account"))),
        Some("unauthorized")
    );
    assert_eq!(kind_of(rt.fire("grantRole", &role(ADMIN, "account"))), None);
    assert_eq!(
        kind_of(rt.fire("grantRole", &role(ADMIN, "account"))),
        Some("guard_false")
    );
    assert_eq!(kind_of(rt.fire("mint", &mint(B))), None);
    // Renounce: only for yourself (AccessControlBadConfirmation).
    assert_eq!(
        kind_of(rt.fire("renounceRole", &role(C, "callerConfirmation"))),
        Some("guard_false")
    );
    assert_eq!(
        kind_of(rt.fire("renounceRole", &role(B, "callerConfirmation"))),
        None
    );
    assert_eq!(kind_of(rt.fire("mint", &mint(B))), Some("unauthorized"));
    // Revoke by the admin.
    assert_eq!(kind_of(rt.fire("grantRole", &role(ADMIN, "account"))), None);
    assert_eq!(
        kind_of(rt.fire("revokeRole", &role(MINTER, "account"))),
        Some("unauthorized")
    );
    assert_eq!(
        kind_of(rt.fire("revokeRole", &role(ADMIN, "account"))),
        None
    );
    assert_eq!(kind_of(rt.fire("mint", &mint(B))), Some("unauthorized"));
    // The admin role administers itself: the admin may grant it.
    let admin_grant = bind(&[
        ("caller", json!(ADMIN)),
        ("role", json!(ADMIN_ROLE)),
        ("account", json!(C)),
    ]);
    assert_eq!(kind_of(rt.fire("grantRole", &admin_grant)), None);
    let c_grants = bind(&[
        ("caller", json!(C)),
        ("role", json!(MINTER_ROLE_ID)),
        ("account", json!(B)),
    ]);
    assert_eq!(kind_of(rt.fire("grantRole", &c_grants)), None);
}

#[test]
fn enumerable_vectors() {
    let s = standards::get("AccessControlEnumerable").unwrap();
    let mut rt = deploy(&s);
    let members = |rt: &Runtime| rt.marking_json()["roleMembers"][ADMIN_ROLE].clone();
    let grant = |acct: &str, index: i64| {
        bind(&[
            ("caller", json!(ADMIN)),
            ("role", json!(ADMIN_ROLE)),
            ("account", json!(acct)),
            ("index", json!(index)),
        ])
    };
    assert_eq!(
        kind_of(rt.fire("grantRole", &grant(B, 3))),
        Some("guard_false")
    );
    assert_eq!(kind_of(rt.fire("grantRole", &grant(B, 2))), None);
    assert_eq!(kind_of(rt.fire("grantRole", &grant(C, 3))), None);
    assert_eq!(members(&rt), json!({"1": ADMIN, "2": B, "3": C}));
    // Revoke B (slot 2 of 3): C, the last, moves into slot 2.
    let revoke = |acct: &str, index: i64, count: i64, moved: &str| {
        bind(&[
            ("caller", json!(ADMIN)),
            ("role", json!(ADMIN_ROLE)),
            ("account", json!(acct)),
            ("index", json!(index)),
            ("count", json!(count)),
            ("moved", json!(moved)),
            ("shift", json!(count - index)),
        ])
    };
    let positions = |rt: &Runtime| rt.marking_json()["roleMemberPositions"][ADMIN_ROLE].clone();
    assert_eq!(positions(&rt), json!({ADMIN: 1, B: 2, C: 3}));
    assert_eq!(
        kind_of(rt.fire("revokeRole", &revoke(B, 2, 3, B))),
        Some("guard_false")
    );
    assert_eq!(kind_of(rt.fire("revokeRole", &revoke(B, 2, 3, C))), None);
    assert_eq!(members(&rt), json!({"1": ADMIN, "2": C}));
    assert_eq!(positions(&rt), json!({ADMIN: 1, C: 2}));
    assert_eq!(rt.marking_json()["roleMemberCount"][ADMIN_ROLE], json!(2));
    // Revoke the last member: nothing moves.
    assert_eq!(kind_of(rt.fire("revokeRole", &revoke(C, 2, 2, ZERO))), None);
    assert_eq!(members(&rt), json!({"1": ADMIN}));
    assert_eq!(positions(&rt), json!({ADMIN: 1}));
    // address(0) is a member like any other (OZ's EnumerableSet holds it):
    // its slot and position are the net's, so a revoke that moves it, and
    // a revoke of it, keep the enumeration OZ's.
    assert_eq!(kind_of(rt.fire("grantRole", &grant(B, 2))), None);
    assert_eq!(kind_of(rt.fire("grantRole", &grant(ZERO, 3))), None);
    assert_eq!(positions(&rt), json!({ADMIN: 1, B: 2, ZERO: 3}));
    // Revoke B: address(0), the last, moves into slot 2 (its slot value is
    // the zero address, which the marking writes as absent).
    assert_eq!(kind_of(rt.fire("revokeRole", &revoke(B, 2, 3, ZERO))), None);
    assert_eq!(rt.marking_json()["roleMemberCount"][ADMIN_ROLE], json!(2));
    assert_eq!(positions(&rt), json!({ADMIN: 1, ZERO: 2}));
    assert_eq!(rt.marking_json()["roles"][ADMIN_ROLE][ZERO], json!(true));
    assert_eq!(kind_of(rt.fire("revokeRole", &revoke(ZERO, 2, 2, ZERO))), None);
    assert_eq!(positions(&rt), json!({ADMIN: 1}));
    assert_eq!(members(&rt), json!({"1": ADMIN}));
    for (_, v) in constraint::violations(&rt.schema, &rt.marking_json()) {
        panic!("{v:?}");
    }
}

#[test]
fn integers_stop_at_int64() {
    let s = standards::get("ERC20").unwrap();
    let mut rt = deploy(&s);
    let mint = |amount: i64| {
        bind(&[
            ("caller", json!(MINTER)),
            ("to", json!(B)),
            ("amount", json!(amount)),
        ])
    };
    assert_eq!(kind_of(rt.fire("mint", &mint(i64::MAX))), None);
    let e = rt.fire("mint", &mint(1)).unwrap_err();
    assert_eq!((e.kind.as_str(), e.at.as_str()), ("overflow", "balances"));
    assert_eq!(rt.marking_json()["totalSupply"], json!(i64::MAX));
}

#[test]
#[ignore]
fn debug_walk() {
    let s = standards::get(&std::env::var("STD").unwrap()).unwrap();
    let act = std::env::var("ACT").unwrap();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for seed in 1..=40u64 {
        walk::walk(&s, seed, walk::steps_for(&s), &mut |_, st| {
            if st.action == act {
                let k = match st.result {
                    Ok(()) => "ok".to_string(),
                    Err(e) => format!("{} {}", e.kind, e.at),
                };
                *kinds.entry(k).or_default() += 1;
            }
        });
    }
    eprintln!("{kinds:?}");
}
