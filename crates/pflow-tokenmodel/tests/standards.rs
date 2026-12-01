//! The canonical standards (`pflow_tokenmodel::standards`): every one
//! validates, its guards and access modifiers are portable, its element
//! refs name real elements, its constraints hold over seeded random walks
//! in `Runtime`, every action can fire from genesis, and the dump is the
//! committed `testdata/standards.json`.

use std::collections::{BTreeMap, BTreeSet};

use pflow_tokenmodel::acl;
use pflow_tokenmodel::firing::{self, constraint, eval, value, Bindings, Kind, Marking};
use pflow_tokenmodel::guard::Node;
use pflow_tokenmodel::schema::{BindingSource, Schema};
use pflow_tokenmodel::standards::{self, Standard, MINTER_ROLE_ID};
use pflow_tokenmodel::Runtime;
use serde_json::{json, Value};

const ADMIN: &str = "0x00000000000000000000000000000000000000a1";
const MINTER: &str = "0x00000000000000000000000000000000000000a2";
const B: &str = "0x00000000000000000000000000000000000000b0";
const C: &str = "0x00000000000000000000000000000000000000c3";
const ZERO: &str = "0x0000000000000000000000000000000000000000";
const ADMIN_ROLE: &str = acl::DEFAULT_ADMIN_ROLE_ID;

fn genesis_args() -> BTreeMap<String, Value> {
    [
        ("initialOwner", ADMIN),
        ("defaultAdmin", ADMIN),
        ("minter", MINTER),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), json!(v)))
    .collect()
}

fn deployed(s: &Standard) -> Runtime {
    let schema = s.schema.instantiate(&genesis_args()).expect("instantiate");
    Runtime::new(schema)
}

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
                .chain([firing::arc_value_name(arc)])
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

// ---- random walks ----

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

/// What a free variable of an action is, inferred from the arcs that use
/// it (a map key or a leaf of a place) and, failing that, its name.
#[derive(Debug, Clone, PartialEq)]
enum Ty {
    Address,
    Int,
    Bool,
    Bytes32,
    Struct(String),
    Array,
}

fn scalar_ty(sch: &Schema, name: &str) -> Ty {
    match value::class_of(sch, name) {
        value::LeafClass::Address => Ty::Address,
        value::LeafClass::Bool => Ty::Bool,
        value::LeafClass::Bytes32 => Ty::Bytes32,
        value::LeafClass::Struct => Ty::Struct(name.to_string()),
        _ => Ty::Int,
    }
}

fn free_vars(sch: &Schema, action: &str) -> BTreeMap<String, Ty> {
    let a = sch.action_by_id(action).unwrap();
    let mut out: BTreeMap<String, Ty> = BTreeMap::new();
    for arc in sch
        .arcs
        .iter()
        .filter(|x| x.source == action || x.target == action)
    {
        let place = sch
            .state_by_id(&arc.source)
            .or_else(|| sch.state_by_id(&arc.target))
            .unwrap();
        let mut t = value::state_type(place);
        for k in &arc.keys {
            let value::ValueType::Map { key, elem } = t.clone() else {
                break;
            };
            if k != "caller" {
                let ty = if arc.batch && k.ends_with('s') {
                    Ty::Array
                } else {
                    scalar_ty(sch, &key)
                };
                out.entry(k.clone()).or_insert(ty);
            }
            t = *elem;
        }
        let v = firing::arc_value_name(arc);
        if firing::arc_literal(v).is_none() && v != "caller" && !place.is_token() {
            let ty = if arc.batch {
                Ty::Array
            } else {
                scalar_ty(sch, t.leaf())
            };
            out.entry(v.to_string()).or_insert(ty);
        }
    }
    if let Ok(Some(g)) = acl::effective_guard(sch, a) {
        for i in identifiers(&g) {
            if sch.state_by_id(&i).is_some()
                || i == "caller"
                || a.bindings.iter().any(|b| b.name == i)
            {
                continue;
            }
            let ty = match i.as_str() {
                "role" => Ty::Bytes32,
                n if [
                    "to",
                    "from",
                    "owner",
                    "spender",
                    "account",
                    "operator",
                    "receiver",
                    "beneficiary",
                    "user",
                    "newOwner",
                    "shareOwner",
                    "moved",
                    "callerConfirmation",
                ]
                .contains(&n) =>
                {
                    Ty::Address
                }
                _ => Ty::Int,
            };
            out.entry(i).or_insert(ty);
        }
    }
    out
}

fn ints_in(v: &Value, out: &mut BTreeSet<i64>) {
    match v {
        Value::Number(n) => {
            out.insert(n.as_i64().unwrap_or(0));
        }
        Value::Object(m) => {
            for (k, e) in m {
                if let Ok(i) = k.parse::<i64>() {
                    out.insert(i);
                }
                ints_in(e, out);
            }
        }
        _ => {}
    }
}

fn random_value(rng: &mut Rng, sch: &Schema, ty: &Ty, ints: &[i64]) -> Value {
    let addrs = [ADMIN, MINTER, B, C, ZERO];
    match ty {
        Ty::Address => json!(rng.pick(&addrs)),
        Ty::Int => json!(rng.pick(ints)),
        Ty::Bool => json!(rng.chance(60)),
        Ty::Bytes32 => {
            let mut ids: Vec<String> = sch.roles.iter().map(|r| r.id.clone()).collect();
            ids.push(format!("0x{}", "11".repeat(32)));
            json!(rng.pick(&ids))
        }
        Ty::Array => {
            let n = rng.below(3);
            json!((0..n).map(|_| *rng.pick(ints)).collect::<Vec<_>>())
        }
        Ty::Struct(name) => {
            let st = sch.struct_type(name).unwrap();
            let mut m = serde_json::Map::new();
            for f in &st.fields {
                m.insert(
                    f.name.clone(),
                    random_value(rng, sch, &scalar_ty(sch, &f.typ), ints),
                );
            }
            Value::Object(m)
        }
    }
}

/// Pins the bindings the guard defines by equality (`current ==
/// allowances[caller][spender]`, `shares == …`, `s.total == total`), as a
/// client builds a transaction; in a disjunction, the first branch that
/// then holds.
fn pin(sch: &Schema, g: &Node, m: &Marking, b: &mut Bindings, free: &BTreeMap<String, Ty>) {
    for c in g.conjuncts() {
        match c {
            Node::Binary { op, left, right } if op == "==" => {
                // `expr == x` pins x as `x == expr` does.
                let (left, right) = match (left.as_ref(), right.as_ref()) {
                    (l, Node::Identifier(x))
                        if free.contains_key(x)
                            && !matches!(l, Node::Identifier(y) if free.contains_key(y)) =>
                    {
                        (right, left)
                    }
                    _ => (left, right),
                };
                let target = match left.as_ref() {
                    Node::Identifier(x) if free.contains_key(x) => Some((x.clone(), None)),
                    Node::Field { object, field } => match object.as_ref() {
                        Node::Identifier(x) if free.contains_key(x) => {
                            Some((x.clone(), Some(field.clone())))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some((x, field)) = target {
                    if let Ok(v) = eval::eval_value(right, sch, m, b) {
                        match field {
                            None => {
                                b.insert(x, v);
                            }
                            Some(f) => {
                                if let Some(Value::Object(o)) = b.get_mut(&x) {
                                    o.insert(f, v);
                                }
                            }
                        }
                    }
                }
            }
            Node::Binary { op, left, right } if op == "||" => {
                for branch in [left, right] {
                    let mut trial = b.clone();
                    pin(sch, branch, m, &mut trial, free);
                    if eval::eval_guard(branch, sch, m, &trial) == Ok(true) {
                        *b = trial;
                        break;
                    }
                }
            }
            _ => {}
        }
    }
}

fn propose_bindings(rng: &mut Rng, rt: &Runtime, action: &str) -> Bindings {
    let sch = &rt.schema;
    let a = sch.action_by_id(action).unwrap();
    let m = rt.marking_json();
    let mut ints: BTreeSet<i64> = [0, 1, 2, 3, 5, 10, 100].into_iter().collect();
    for v in m.values() {
        ints_in(v, &mut ints);
    }
    let ints: Vec<i64> = ints
        .into_iter()
        .filter(|i| (0..=1_000_000).contains(i))
        .collect();
    let free = free_vars(sch, action);
    let mut b = Bindings::new();
    b.insert("caller".into(), json!(rng.pick(&[ADMIN, MINTER, B, C])));
    for (name, ty) in &free {
        b.insert(name.clone(), random_value(rng, sch, ty, &ints));
    }
    for d in &a.bindings {
        let v = match (d.source, d.typ.as_str()) {
            (_, "bool") => json!(rng.chance(85)),
            (BindingSource::Clock, _) => json!(rng.pick(&[1, 5, 50, 1000])),
            _ => json!(rng.pick(&ints)),
        };
        b.insert(d.name.clone(), v);
    }
    if let Ok(Some(g)) = acl::effective_guard(sch, a) {
        // Half the time the transaction comes from whoever the guard asks
        // for (the owner of the token, the role holder): caller is pinned
        // like any other binding.
        let mut pinnable = free.clone();
        if rng.chance(50) {
            pinnable.insert("caller".into(), Ty::Address);
        }
        pin(sch, &g, &m, &mut b, &pinnable);
        pin(sch, &g, &m, &mut b, &pinnable);
    }
    b
}

#[test]
fn constraints_hold_on_random_walks_and_every_action_fires() {
    for s in standards::all() {
        let mut fired: BTreeMap<String, usize> = BTreeMap::new();
        for seed in 1..=40u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let mut rt = deployed(&s);
            assert!(
                constraint::violations(&rt.schema, &rt.marking_json()).is_empty(),
                "{} genesis",
                s.id
            );
            let actions: Vec<String> = rt.schema.actions.iter().map(|a| a.id.clone()).collect();
            for _ in 0..(25 * actions.len()).max(250) {
                let mut t = rng.pick(&actions).clone();
                // Giving up ownership or a role ends most of a walk early:
                // try it a tenth as often as the rest.
                if t.starts_with("renounce") && !rng.chance(10) {
                    t = rng.pick(&actions).clone();
                }
                let b = propose_bindings(&mut rng, &rt, &t);
                let before = rt.marking_json();
                match rt.fire(&t, &b) {
                    Ok(()) => {
                        *fired.entry(t.clone()).or_default() += 1;
                        let v = constraint::violations(&rt.schema, &rt.marking_json());
                        assert!(
                            v.is_empty(),
                            "{} seed {seed}: {t} {b:?} broke {v:?}\nbefore {before:?}\nafter {:?}",
                            s.id,
                            rt.marking_json()
                        );
                    }
                    Err(e) => {
                        assert_eq!(
                            rt.marking_json(),
                            before,
                            "{}: a refused {t} changed the marking",
                            s.id
                        );
                        assert!(
                            !matches!(
                                e.kind,
                                Kind::MalformedMarking
                                    | Kind::UnsupportedArc
                                    | Kind::GuardUntranslatable
                            ),
                            "{} {t}: {e}",
                            s.id
                        );
                    }
                }
            }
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
    let mut rt = deployed(&s);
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
    let mut rt = deployed(&s);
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
    let mut rt = deployed(&s);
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
        ])
    };
    assert_eq!(
        kind_of(rt.fire("revokeRole", &revoke(B, 2, 3, B))),
        Some("guard_false")
    );
    assert_eq!(kind_of(rt.fire("revokeRole", &revoke(B, 2, 3, C))), None);
    assert_eq!(members(&rt), json!({"1": ADMIN, "2": C}));
    assert_eq!(rt.marking_json()["roleMemberCount"][ADMIN_ROLE], json!(2));
    // Revoke the last member: nothing moves.
    assert_eq!(kind_of(rt.fire("revokeRole", &revoke(C, 2, 2, ZERO))), None);
    assert_eq!(members(&rt), json!({"1": ADMIN}));
    for (_, v) in constraint::violations(&rt.schema, &rt.marking_json()) {
        panic!("{v:?}");
    }
}

#[test]
fn integers_stop_at_int64() {
    let s = standards::get("ERC20").unwrap();
    let mut rt = deployed(&s);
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
    let name = std::env::var("STD").unwrap();
    let act = std::env::var("ACT").unwrap();
    let s = standards::get(&name).unwrap();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for seed in 1..=40u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut rt = deployed(&s);
        let actions: Vec<String> = rt.schema.actions.iter().map(|a| a.id.clone()).collect();
        for _ in 0..250 {
            let t = rng.pick(&actions).clone();
            let b = propose_bindings(&mut rng, &rt, &t);
            let r = rt.fire(&t, &b);
            if t == act {
                let k = match &r {
                    Ok(()) => "ok".to_string(),
                    Err(e) => format!("{} {}", e.kind, e.at),
                };
                if kinds.len() < 3 && r.is_err() {
                    eprintln!("{b:?} -> {k}");
                }
                *kinds.entry(k).or_default() += 1;
            }
        }
    }
    eprintln!("{kinds:?}");
}
