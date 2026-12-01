//! Foundry tests generated from the net.
//!
//! For every transition the generator searches, with the [`Machine`], for
//! a short history after which the transition fires and changes storage,
//! and for one input the net rejects at the same point. It writes both as
//! Foundry tests against the generated contract:
//!
//! - `test_<action>_fires`: replay the history, expect the transition's
//!   event with exactly the arguments the net emits (`vm.expectEmit`),
//!   call the function, then require every storage cell the history touched
//!   to hold what the net holds, plus the epoch and event sequence;
//! - `test_<action>_rejects`: replay the history, `vm.expectRevert()`,
//!   call with the rejected input.
//!
//! The tests need no forge-std: they declare the three cheatcodes they use
//! and read internal storage through a probe contract that inherits the
//! generated one. [`write_project`] lays out a Foundry project (one
//! `src/<Contract>.sol` and one `test/<Contract>.t.sol` per schema) for
//! `forge test`.
//!
//! The search is breadth-first over histories of up to [`MAX_DEPTH`] calls
//! drawn from small value pools (three actors and the zero address; `1`,
//! `2` for ids and `5`, `1` for amounts; both booleans) and, for a vesting
//! schema, an owner `advanceEpoch(200)`. It is deterministic: the same
//! schema always yields the same tests.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use pflow_tokenmodel::guard::{Address, Value};
use pflow_tokenmodel::Schema;

use super::machine::{show, Call, Cell, ConstraintCheck, Emitted, Machine, Outcome, Unmodelled};
use crate::codegen::{
    self, contract_name, has_time_based_features, is_map_type, is_vote_schema, map_key_types,
    map_value_type, to_solidity_type, FunctionAbi, Param,
};

/// The deployer and owner.
pub const OWNER: Address = Address([
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0x00,
]);
/// The first user.
pub const ALICE: Address = Address([
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0x01,
]);
/// The second user.
pub const BOB: Address = Address([
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0x02,
]);

/// Longest setup history searched.
pub const MAX_DEPTH: usize = 4;
const LAYER_CAP: usize = 200;
const SUCCESSORS_PER_ACTION: usize = 6;
const EPOCH_STEP: u128 = 200;

/// One call in a history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Fire(Call),
    /// `advanceEpoch(n)` by the owner.
    AdvanceEpoch(u128),
}

/// A transition fired in the net: the call, its event, every cell to check
/// afterwards with the value the net holds, and the epoch and event
/// sequence after it.
#[derive(Debug, Clone)]
pub struct Firing {
    pub call: Call,
    pub event: Emitted,
    pub checks: Vec<(Cell, Value)>,
    pub epoch: u128,
    pub seq: u128,
}

/// What the generator found for one transition.
#[derive(Debug, Clone)]
pub struct Scenario {
    pub action: String,
    /// Why there is no test, if there is none.
    pub skipped: Option<String>,
    pub setup: Vec<Step>,
    /// The firing call and what the net did.
    pub fires: Option<Firing>,
    /// A call the net rejects after `setup`, and why.
    pub rejects: Option<(Call, String)>,
    /// Schema constraints that do not hold after the firing call. A
    /// property of the model, reported, not tested on chain.
    pub violations: Vec<String>,
}

fn pool(p: &Param) -> Vec<Value> {
    match p.typ.as_str() {
        "address" => vec![
            Value::Address(ALICE),
            Value::Address(BOB),
            Value::Address(Address::ZERO),
        ],
        "bool" => vec![Value::Bool(true), Value::Bool(false)],
        _ if is_id(&p.name) => vec![Value::Uint(1), Value::Uint(2)],
        _ => vec![Value::Uint(5), Value::Uint(1)],
    }
}

fn wide_pool(p: &Param) -> Vec<Value> {
    match p.typ.as_str() {
        "address" => vec![
            Value::Address(Address::ZERO),
            Value::Address(ALICE),
            Value::Address(BOB),
            Value::Address(OWNER),
        ],
        "bool" => vec![Value::Bool(false), Value::Bool(true)],
        _ => vec![
            Value::Uint(0),
            Value::Uint(1000),
            Value::Uint(1),
            Value::Uint(2),
            Value::Uint(5),
        ],
    }
}

fn is_id(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l == "id" || l.ends_with("id") || matches!(name, "nullifier" | "choice")
}

fn product(params: &[Param], pool: fn(&Param) -> Vec<Value>) -> Vec<BTreeMap<String, Value>> {
    let mut out = vec![BTreeMap::new()];
    for p in params {
        let vals = pool(p);
        out = out
            .into_iter()
            .flat_map(|m| {
                vals.iter().map(move |v| {
                    let mut m = m.clone();
                    m.insert(p.name.clone(), v.clone());
                    m
                })
            })
            .collect();
    }
    out
}

const CALLERS: [Address; 3] = [ALICE, BOB, OWNER];

/// A machine's identity for de-duplicating the search: storage and epoch.
fn key(m: &Machine) -> (Vec<(Cell, Value)>, u128) {
    (
        m.storage
            .iter()
            .map(|(c, v)| (c.clone(), v.clone()))
            .collect(),
        m.epoch,
    )
}

fn apply(m: &mut Machine, step: &Step) -> Result<Outcome, Unmodelled> {
    match step {
        Step::Fire(c) => m.fire(c),
        Step::AdvanceEpoch(n) => Ok(m.advance_epoch(OWNER, *n)),
    }
}

/// States an action's firing depends on: what its guard names (and what
/// the view helpers and template guards it calls read) and what its input
/// arcs consume.
fn reads(schema: &Schema, action: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let is_state = |n: &str| schema.state_by_id(n).is_some();
    let a = schema.action_by_id(action).expect("action exists");
    let mut guards = vec![a.guard.clone()];
    if has_time_based_features(schema) {
        match action {
            "vestClaim" => guards.push("claimAmount <= claimableAmount(tokenId)".into()),
            "vestRevoke" => guards.push("vestSchedules[tokenId].revocable".into()),
            _ => {}
        }
    }
    for g in guards {
        if let Ok(Some(node)) = pflow_tokenmodel::guard::compile(&g) {
            node.walk(&mut |n| match n {
                pflow_tokenmodel::guard::Node::Identifier(id) if is_state(id) => {
                    out.insert(id.clone());
                }
                pflow_tokenmodel::guard::Node::Call { func, .. } => {
                    let touched: &[&str] = match func.as_str() {
                        "maxWithdraw" => &["totalShares", "totalAssets", "balances"],
                        "maxRedeem" => &["balances"],
                        _ => &[],
                    };
                    out.extend(touched.iter().map(|t| t.to_string()));
                    if matches!(func.as_str(), "vestedAmount" | "claimableAmount") {
                        for st in &schema.states {
                            if st.typ.contains("VestingSchedule")
                                || st.id == "claimed"
                                || st.id == "vestClaimed"
                            {
                                out.insert(st.id.clone());
                            }
                        }
                    }
                }
                _ => {}
            });
        }
    }
    for arc in schema.input_arcs(action) {
        out.insert(arc.source.clone());
    }
    out
}

/// The actions a history for `target` may use: those that change a state
/// `target` depends on, closed under the same rule.
fn slice(schema: &Schema, target: &str, modelled: &[&FunctionAbi]) -> Vec<String> {
    let mut need = reads(schema, target);
    let mut chosen: BTreeSet<String> = BTreeSet::new();
    loop {
        let before = chosen.len();
        for f in modelled {
            let writes = schema
                .output_arcs(&f.action)
                .iter()
                .any(|a| need.contains(&a.target))
                || schema
                    .input_arcs(&f.action)
                    .iter()
                    .any(|a| need.contains(&a.source))
                || (is_vote_schema(schema)
                    && matches!(f.action.as_str(), "createPoll" | "closePoll")
                    && need.contains("pollConfig"));
            if writes && chosen.insert(f.action.clone()) {
                need.extend(reads(schema, &f.action));
            }
        }
        if chosen.len() == before {
            break;
        }
    }
    modelled
        .iter()
        .filter(|f| chosen.contains(&f.action))
        .map(|f| f.action.clone())
        .collect()
}

/// Breadth-first layers of machines reachable with one slice's actions,
/// built a layer at a time as targets need them.
struct Search<'a> {
    actions: Vec<FunctionAbi>,
    time_based: bool,
    layers: Vec<Vec<(Machine<'a>, Vec<Step>)>>,
    seen: BTreeSet<(Vec<(Cell, Value)>, u128)>,
}

impl<'a> Search<'a> {
    fn new(base: &Machine<'a>, actions: Vec<FunctionAbi>, time_based: bool) -> Self {
        Search {
            actions,
            time_based,
            layers: vec![vec![(base.clone(), Vec::new())]],
            seen: BTreeSet::from([key(base)]),
        }
    }

    /// Layer `d` (machines `d` calls from the start), if any exist.
    fn layer(&mut self, d: usize) -> Option<&[(Machine<'a>, Vec<Step>)]> {
        while self.layers.len() <= d {
            let next = self.expand();
            if next.is_empty() {
                return None;
            }
            self.layers.push(next);
        }
        Some(&self.layers[d])
    }

    /// The next layer: up to [`SUCCESSORS_PER_ACTION`] new machines per
    /// (machine, action), taken round-robin (first successor of every
    /// action of every machine, then the second, ...) until [`LAYER_CAP`],
    /// so a capped layer still covers every machine and every action.
    fn expand(&mut self) -> Vec<(Machine<'a>, Vec<Step>)> {
        let last = &self.layers[self.layers.len() - 1];
        let mut buckets: Vec<Vec<(Machine<'a>, Vec<Step>)>> = Vec::new();
        for (m, hist) in last {
            let mut groups: Vec<Vec<Step>> = Vec::new();
            for f in &self.actions {
                let mut g = Vec::new();
                for caller in CALLERS {
                    for args in product(&f.params, pool) {
                        g.push(Step::Fire(Call {
                            action: f.action.clone(),
                            caller,
                            args,
                        }));
                    }
                }
                groups.push(g);
            }
            if self.time_based {
                groups.push(vec![Step::AdvanceEpoch(EPOCH_STEP)]);
            }
            for group in groups {
                let mut bucket = Vec::new();
                let mut local = BTreeSet::new();
                for step in group {
                    let mut n = m.clone();
                    if !matches!(apply(&mut n, &step), Ok(o) if o.fired()) {
                        continue;
                    }
                    let k = key(&n);
                    if self.seen.contains(&k) || !local.insert(k) {
                        continue;
                    }
                    let mut h = hist.clone();
                    h.push(step);
                    bucket.push((n, h));
                    if bucket.len() >= SUCCESSORS_PER_ACTION {
                        break;
                    }
                }
                buckets.push(bucket);
            }
        }
        let mut next = Vec::new();
        let rounds = buckets.iter().map(Vec::len).max().unwrap_or(0);
        let mut iters: Vec<_> = buckets.into_iter().map(Vec::into_iter).collect();
        'fill: for _ in 0..rounds {
            for it in iters.iter_mut() {
                if let Some((n, h)) = it.next() {
                    if self.seen.insert(key(&n)) {
                        next.push((n, h));
                        if next.len() >= LAYER_CAP {
                            break 'fill;
                        }
                    }
                }
            }
        }
        next
    }
}

/// Every transition's scenario, in schema order.
///
/// Each target's history is searched over its slice of the net (the
/// actions that change what it depends on, transitively), so a schema with
/// many unrelated transitions does not crowd the search out, and only as
/// deep as the target needs.
pub fn scenarios(schema: &Schema) -> Result<Vec<Scenario>, Unmodelled> {
    let base = Machine::new(schema, OWNER)?;
    let fns: Vec<FunctionAbi> = codegen::abi(schema).map_err(|e| Unmodelled(e.to_string()))?;
    let modelled: Vec<&FunctionAbi> = fns
        .iter()
        .filter(|f| base.models(&f.action).is_ok())
        .collect();
    let mut searches: BTreeMap<Vec<String>, Search> = BTreeMap::new();

    let mut out = Vec::new();
    for f in &fns {
        if let Err(Unmodelled(why)) = base.models(&f.action) {
            out.push(Scenario {
                action: f.action.clone(),
                skipped: Some(why),
                setup: Vec::new(),
                fires: None,
                rejects: None,
                violations: Vec::new(),
            });
            continue;
        }
        let names = slice(schema, &f.action, &modelled);
        let acts: Vec<FunctionAbi> = modelled
            .iter()
            .filter(|g| names.contains(&g.action))
            .map(|g| (*g).clone())
            .collect();
        let search = searches
            .entry(names)
            .or_insert_with(|| Search::new(&base, acts, has_time_based_features(schema)));
        out.push(
            scenario(f, search).unwrap_or_else(|Unmodelled(why)| Scenario {
                action: f.action.clone(),
                skipped: Some(why),
                setup: Vec::new(),
                fires: None,
                rejects: None,
                violations: Vec::new(),
            }),
        );
    }
    Ok(out)
}

fn scenario(f: &FunctionAbi, search: &mut Search) -> Result<Scenario, Unmodelled> {
    let mut found: Option<(Machine, Vec<Step>, Call)> = None;
    let mut fallback: Option<(Machine, Vec<Step>, Call)> = None;
    'search: for d in 0..=MAX_DEPTH {
        let Some(layer) = search.layer(d) else { break };
        for (m, hist) in layer {
            for caller in CALLERS {
                for args in product(&f.params, pool) {
                    let call = Call {
                        action: f.action.clone(),
                        caller,
                        args,
                    };
                    let mut n = m.clone();
                    if !n.fire(&call)?.fired() {
                        continue;
                    }
                    if n.storage != m.storage {
                        found = Some((m.clone(), hist.clone(), call));
                        break 'search;
                    }
                    if fallback.is_none() {
                        fallback = Some((m.clone(), hist.clone(), call));
                    }
                }
            }
        }
    }
    let Some((pre, hist, call)) = found.or(fallback) else {
        return Ok(Scenario {
            action: f.action.clone(),
            skipped: Some(format!(
                "no history of up to {MAX_DEPTH} calls from the value pools lets the net fire {}",
                f.action
            )),
            setup: Vec::new(),
            fires: None,
            rejects: None,
            violations: Vec::new(),
        });
    };

    // Fire it, and collect every cell the history or the call touched.
    let mut m = pre.clone();
    let Outcome::Fired { event, written } = m.fire(&call)? else {
        unreachable!("fired a moment ago");
    };
    let mut cells: BTreeSet<Cell> = pre.storage.keys().cloned().collect();
    cells.extend(m.storage.keys().cloned());
    cells.extend(written);
    let checks = cells.into_iter().map(|c| {
        let v = m.read(&c);
        (c, v)
    });

    // A rejected input at the same point: one argument changed, or the
    // sender.
    let mut rejects = None;
    'rej: for p in &f.params {
        for v in wide_pool(p) {
            if call.args.get(&p.name) == Some(&v) {
                continue;
            }
            let mut c = call.clone();
            c.args.insert(p.name.clone(), v);
            if let Outcome::Reverted(why) = pre.clone().fire(&c)? {
                rejects = Some((c, why));
                break 'rej;
            }
        }
    }
    if rejects.is_none() {
        for caller in [OWNER, ALICE, BOB] {
            if caller == call.caller {
                continue;
            }
            let c = Call {
                caller,
                ..call.clone()
            };
            if let Outcome::Reverted(why) = pre.clone().fire(&c)? {
                rejects = Some((c, why));
                break;
            }
        }
    }

    let violations = m
        .check_constraints()
        .into_iter()
        .filter(|(_, c)| *c == ConstraintCheck::Violated)
        .map(|(id, _)| id)
        .collect();

    Ok(Scenario {
        action: f.action.clone(),
        skipped: None,
        violations,
        setup: hist,
        fires: Some(Firing {
            call,
            event,
            checks: checks.collect(),
            epoch: m.epoch,
            seq: m.seq,
        }),
        rejects,
    })
}

fn actor(a: &Address) -> String {
    if *a == OWNER {
        "OWNER".into()
    } else if *a == ALICE {
        "ALICE".into()
    } else if *a == BOB {
        "BOB".into()
    } else if a.is_zero() {
        "address(0)".into()
    } else {
        format!("address(uint160({a}))")
    }
}

fn lit(v: &Value) -> String {
    match v {
        Value::Uint(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Address(a) => actor(a),
        other => format!("/* {other} */"),
    }
}

fn prank_line(c: &Call) -> String {
    format!("        vm.prank({});\n", actor(&c.caller))
}

fn invoke_line(f: &FunctionAbi, c: &Call) -> String {
    let args: Vec<String> = f.params.iter().map(|p| lit(&c.args[&p.name])).collect();
    format!("        c.{}({});\n", f.name, args.join(", "))
}

fn call_line(f: &FunctionAbi, c: &Call) -> String {
    prank_line(c) + &invoke_line(f, c)
}

fn event_decl(f: &FunctionAbi) -> String {
    let mut s = format!("    event {}(uint256 epoch, uint256 seq", f.event);
    for p in &f.event_params {
        let _ = write!(
            s,
            ", {}{} {}",
            p.typ,
            if p.indexed { " indexed" } else { "" },
            p.name
        );
    }
    s.push_str(");\n");
    s
}

fn probe_name(state: &str, field: Option<&str>) -> String {
    match field {
        Some(f) => format!("probe_{state}_{f}"),
        None => format!("probe_{state}"),
    }
}

const SCHEDULE_FIELDS: [(&str, &str); 6] = [
    ("start", "uint256"),
    ("cliff", "uint256"),
    ("end", "uint256"),
    ("total", "uint256"),
    ("revocable", "bool"),
    ("revokedAt", "uint256"),
];

/// The probe contract: the generated contract plus a view per state (per
/// field, for a struct mapping), so tests can read internal storage.
pub fn probe_contract(schema: &Schema) -> String {
    let name = contract_name(&schema.name);
    let mut s = format!("/// Reads the internal storage of {name} for the generated tests.\ncontract {name}Probe is {name} {{\n");
    if is_vote_schema(schema) {
        let _ = writeln!(
            s,
            "    constructor(uint256 root, uint256 choices, address v) {name}(root, choices, v) {{}}\n"
        );
    }
    s.push_str("    function probe_eventSequence() external view returns (uint256) {\n        return eventSequence;\n    }\n");
    for st in &schema.states {
        if !is_map_type(&st.typ) {
            let _ = write!(
                s,
                "\n    function {}() external view returns ({}) {{\n        return {};\n    }}\n",
                probe_name(&st.id, None),
                to_solidity_type(&st.typ),
                st.id
            );
            continue;
        }
        let keys = map_key_types(&st.typ);
        let params: Vec<String> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| format!("{k} k{i}"))
            .collect();
        let index: String = (0..keys.len()).map(|i| format!("[k{i}]")).collect();
        let vt = map_value_type(&st.typ);
        if vt.contains("VestingSchedule") {
            for (field, typ) in SCHEDULE_FIELDS {
                let _ = write!(
                    s,
                    "\n    function {}({}) external view returns ({typ}) {{\n        return {}{index}.{field};\n    }}\n",
                    probe_name(&st.id, Some(field)),
                    params.join(", "),
                    st.id
                );
            }
        } else {
            let _ = write!(
                s,
                "\n    function {}({}) external view returns ({}) {{\n        return {}{index};\n    }}\n",
                probe_name(&st.id, None),
                params.join(", "),
                to_solidity_type(vt),
                st.id
            );
        }
    }
    s.push_str("}\n");
    s
}

fn check_lines(cell: &Cell, v: &Value) -> Vec<String> {
    let args: Vec<String> = cell.1.iter().map(lit).collect();
    match v {
        Value::Struct(fields) => SCHEDULE_FIELDS
            .iter()
            .map(|(field, _)| {
                let want = fields.get(*field).map(lit).unwrap_or_else(|| "0".into());
                format!(
                    "        require(c.{}({}) == {want}, \"{}.{field}\");\n",
                    probe_name(&cell.0, Some(field)),
                    args.join(", "),
                    show(cell)
                )
            })
            .collect(),
        v => vec![format!(
            "        require(c.{}({}) == {}, \"{}\");\n",
            probe_name(&cell.0, None),
            args.join(", "),
            lit(v),
            show(cell).replace('"', "'")
        )],
    }
}

/// The Foundry test file for `schema`, and its scenarios.
pub fn test_file(schema: &Schema) -> Result<(String, Vec<Scenario>), Unmodelled> {
    let name = contract_name(&schema.name);
    let fns: BTreeMap<String, FunctionAbi> = codegen::abi(schema)
        .map_err(|e| Unmodelled(e.to_string()))?
        .into_iter()
        .map(|f| (f.action.clone(), f))
        .collect();
    let scen = scenarios(schema)?;

    let mut s = String::new();
    s.push_str("// SPDX-License-Identifier: MIT\n");
    s.push_str(
        "// Generated by pflow-solidity's harness from the net: every transition fired in\n",
    );
    s.push_str("// pflow and called on the contract must leave the same storage, emit the same\n");
    s.push_str("// event and reject the same inputs. Do not edit; regenerate.\n");
    s.push_str("pragma solidity ^0.8.20;\n\n");
    let _ = writeln!(s, "import \"../src/{name}.sol\";\n");
    s.push_str("interface Vm {\n");
    s.push_str("    function prank(address) external;\n");
    s.push_str("    function expectRevert() external;\n");
    s.push_str("    function expectEmit(bool, bool, bool, bool, address) external;\n");
    s.push_str("}\n\n");
    s.push_str(&probe_contract(schema));
    let _ = writeln!(s, "\ncontract {name}NetTest {{");
    s.push_str(
        "    Vm constant vm = Vm(address(uint160(uint256(keccak256(\"hevm cheat code\")))));\n",
    );
    s.push_str("    address constant OWNER = address(uint160(0x1000));\n");
    s.push_str("    address constant ALICE = address(uint160(0x1001));\n");
    s.push_str("    address constant BOB = address(uint160(0x1002));\n");
    let _ = writeln!(s, "    {name}Probe c;\n");
    for f in fns.values().filter(|f| !f.special) {
        s.push_str(&event_decl(f));
    }
    s.push_str("\n    function setUp() public {\n        vm.prank(OWNER);\n");
    if is_vote_schema(schema) {
        let _ = writeln!(
            s,
            "        c = new {name}Probe(0, 10, address(uint160(0xBEEF)));"
        );
    } else {
        let _ = writeln!(s, "        c = new {name}Probe();");
    }
    s.push_str("    }\n");

    let history = |setup: &[Step]| -> String {
        let mut h = String::new();
        for step in setup {
            match step {
                Step::Fire(c) => h.push_str(&call_line(&fns[&c.action], c)),
                Step::AdvanceEpoch(n) => {
                    let _ = write!(
                        h,
                        "        vm.prank(OWNER);\n        c.advanceEpoch({n});\n"
                    );
                }
            }
        }
        h
    };

    for sc in &scen {
        let f = &fns[&sc.action];
        if let Some(why) = &sc.skipped {
            let _ = write!(
                s,
                "\n    // {}: not tested: {}\n",
                sc.action,
                why.replace('\n', " ")
            );
            continue;
        }
        let Firing {
            call,
            event,
            checks,
            epoch,
            seq,
        } = sc.fires.as_ref().unwrap();
        let _ = write!(s, "\n    function test_{}_fires() public {{\n", sc.action);
        s.push_str(&history(&sc.setup));
        s.push_str(&prank_line(call));
        let _ = writeln!(
            s,
            "        vm.expectEmit(true, true, true, true, address(c));"
        );
        let args: Vec<String> = event.args.iter().map(lit).collect();
        let _ = writeln!(s, "        emit {}({});", event.name, args.join(", "));
        s.push_str(&invoke_line(f, call));
        for (cell, v) in checks {
            for line in check_lines(cell, v) {
                s.push_str(&line);
            }
        }
        let _ = writeln!(
            s,
            "        require(c.currentEpoch() == {epoch}, \"currentEpoch\");"
        );
        let _ = writeln!(
            s,
            "        require(c.probe_eventSequence() == {seq}, \"eventSequence\");"
        );
        s.push_str("    }\n");
        match &sc.rejects {
            Some((bad, why)) => {
                let _ = write!(
                    s,
                    "\n    // The net rejects this input: {}\n",
                    why.replace('\n', " ")
                );
                let _ = writeln!(s, "    function test_{}_rejects() public {{", sc.action);
                s.push_str(&history(&sc.setup));
                s.push_str(&prank_line(bad));
                s.push_str("        vm.expectRevert();\n");
                s.push_str(&invoke_line(f, bad));
                s.push_str("    }\n");
            }
            None => {
                let _ = write!(
                    s,
                    "\n    // {}: no rejecting input: every single-argument or sender change tried also fires\n",
                    sc.action
                );
            }
        }
    }
    s.push_str("}\n");
    Ok((s, scen))
}

/// One schema's results, for the project's `REPORT.md`.
#[derive(Debug, Clone)]
pub struct Coverage {
    pub contract: String,
    pub fires: Vec<String>,
    pub rejects: Vec<String>,
    pub skipped: Vec<(String, String)>,
    /// Constraints some tested firing leaves violated.
    pub violations: Vec<String>,
}

/// Writes a Foundry project for `schemas` into `dir`: `foundry.toml`,
/// `src/<Contract>.sol` (the generated contract), `test/<Contract>.t.sol`
/// (the net's tests) and `REPORT.md` (which transitions have which test).
pub fn write_project(
    dir: &Path,
    schemas: &[Schema],
) -> Result<Vec<Coverage>, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir.join("src"))?;
    std::fs::create_dir_all(dir.join("test"))?;
    std::fs::write(
        dir.join("foundry.toml"),
        "[profile.default]\nsrc = \"src\"\ntest = \"test\"\nout = \"out\"\nlibs = []\nsolc_version = \"0.8.28\"\n",
    )?;
    let mut report = String::from("# pflow-solidity harness report\n\nfires/rejects: a generated Foundry test exists. constraints broken: schema constraints the net itself violates after the tested firing (a model property, not a contract bug).\n\n| Contract | Transition | fires | rejects | constraints broken | note |\n|---|---|---|---|---|---|\n");
    let mut out = Vec::new();
    for schema in schemas {
        let name = contract_name(&schema.name);
        let sol = match crate::generate(schema) {
            Ok(sol) => sol,
            Err(e) => {
                let _ = writeln!(report, "| {name} | — | — | — | — | not generated: {e} |");
                out.push(Coverage {
                    contract: name,
                    fires: Vec::new(),
                    rejects: Vec::new(),
                    skipped: vec![("*".into(), e.to_string())],
                    violations: Vec::new(),
                });
                continue;
            }
        };
        std::fs::write(dir.join("src").join(format!("{name}.sol")), sol)?;
        let (test, scen) = test_file(schema)?;
        std::fs::write(dir.join("test").join(format!("{name}.t.sol")), test)?;
        let mut cov = Coverage {
            contract: name.clone(),
            fires: Vec::new(),
            rejects: Vec::new(),
            skipped: Vec::new(),
            violations: Vec::new(),
        };
        for sc in scen {
            let note = sc.skipped.clone().unwrap_or_default();
            let _ = writeln!(
                report,
                "| {name} | {} | {} | {} | {} | {} |",
                sc.action,
                if sc.fires.is_some() { "yes" } else { "—" },
                if sc.rejects.is_some() { "yes" } else { "—" },
                sc.violations.join(", "),
                note
            );
            for v in &sc.violations {
                if !cov.violations.contains(v) {
                    cov.violations.push(v.clone());
                }
            }
            if sc.fires.is_some() {
                cov.fires.push(sc.action.clone());
            }
            if sc.rejects.is_some() {
                cov.rejects.push(sc.action.clone());
            }
            if let Some(why) = sc.skipped {
                cov.skipped.push((sc.action, why));
            }
        }
        out.push(cov);
    }
    std::fs::write(dir.join("REPORT.md"), report)?;
    Ok(out)
}
