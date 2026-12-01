//! The reference interpreter: a token-model schema fired as a net over
//! typed contract storage.
//!
//! This is the "pflow side" of every harness check. It reads the schema's
//! arcs and guards directly and gives them the token language's meaning; it
//! does not look at the generated Solidity, and it does not call the code
//! generator's arc lowering ([`crate::codegen::arc_ops`]), so a generator
//! bug is not agreed with by the same code that made it.
//!
//! The semantics, per arc of the fired transition:
//!
//! - **Consume** (state → transition). A number (scalar or `uint256`
//!   mapping entry) loses the arc's value: its `value` name, a literal, or
//!   by default `amount` for a mapping entry and `1` for a scalar (one
//!   token, Petri-net weight 1). An address, bool or struct entry is
//!   cleared: the token it held is gone.
//! - **Produce** (transition → state). A number gains the value; an
//!   address or bool entry is set to it (`caller` is the sender, `true` /
//!   `false` are literals; with no value, an address entry takes the `to`
//!   argument and a bool entry `isApproved`); a `VestingSchedule` entry is
//!   built from the
//!   `start`, `cliff`, `end`, `total`, `revocable` arguments.
//! - **Read.** A mapping entry both consumed and produced by the same
//!   transition (same state, same keys) is read, not consumed: only the
//!   produce applies. This is the token language's rule for "look at it and
//!   replace it", from bitwrap-io.
//!
//! A transition fires only if, in order: the sender is the owner when the
//! transition is owner-only; its guard holds, and so does any guard the
//! vesting template adds by name (`vestClaim`, `vestRevoke`) (evaluated with contract
//! semantics, [`pflow_tokenmodel::guard::eval`]); and every number stays in
//! range (checked, as Solidity 0.8 does). Otherwise nothing changes and the
//! call is a revert. A fired transition emits its event with the current
//! epoch and sequence number, and the sequence advances.
//!
//! Values are `u128`, not `uint256`: every scenario the harness builds
//! stays far below either bound.

use std::collections::BTreeMap;
use std::rc::Rc;

use pflow_tokenmodel::guard::{self, Address, Env, EvalError, Node, Value};
use pflow_tokenmodel::{Arc, Schema};

use crate::codegen::{
    self, has_time_based_features, is_map_type, is_vote_schema, map_key_types, map_value_type,
    FunctionAbi,
};

/// A storage cell: a state and, for a mapping, its keys.
pub type Cell = (String, Vec<Value>);

/// The schema's storage: every cell that differs from its type's zero.
pub type Storage = BTreeMap<Cell, Value>;

/// A call: the transition, the sender and the function's arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub action: String,
    pub caller: Address,
    pub args: BTreeMap<String, Value>,
}

/// An emitted event: its name and every argument, `epoch` and `seq` first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emitted {
    pub name: String,
    pub args: Vec<Value>,
}

/// What a call did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It fired: the event, and every cell it wrote.
    Fired { event: Emitted, written: Vec<Cell> },
    /// It reverted, and why (for a test's comment, not for matching).
    Reverted(String),
}

impl Outcome {
    pub fn fired(&self) -> bool {
        matches!(self, Outcome::Fired { .. })
    }
}

/// The schema has something the machine cannot give a meaning to.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Unmodelled(pub String);

/// The net's state, and the rule that fires it.
#[derive(Debug, Clone)]
pub struct Machine<'a> {
    pub schema: &'a Schema,
    /// Shared by every clone: a search clones machines millions of times.
    fixed: Rc<Fixed>,
    pub storage: Storage,
    pub owner: Address,
    pub epoch: u128,
    pub seq: u128,
}

#[derive(Debug)]
struct Fixed {
    abi: BTreeMap<String, FunctionAbi>,
    guards: BTreeMap<String, Option<Node>>,
    time_based: bool,
}

/// The zero of a schema value type.
fn zero_of(typ: &str) -> Result<Value, Unmodelled> {
    Ok(match typ {
        "" | "uint256" | "int" => Value::Uint(0),
        "address" => Value::Address(Address::ZERO),
        "bool" => Value::Bool(false),
        t if t.contains("VestingSchedule") => Value::Struct(schedule(0, 0, 0, 0, false)),
        t => return Err(Unmodelled(format!("no value semantics for type {t:?}"))),
    })
}

fn schedule(
    start: u128,
    cliff: u128,
    end: u128,
    total: u128,
    revocable: bool,
) -> BTreeMap<String, Value> {
    BTreeMap::from([
        ("start".to_string(), Value::Uint(start)),
        ("cliff".to_string(), Value::Uint(cliff)),
        ("end".to_string(), Value::Uint(end)),
        ("total".to_string(), Value::Uint(total)),
        ("revocable".to_string(), Value::Bool(revocable)),
        ("revokedAt".to_string(), Value::Uint(0)),
    ])
}

impl<'a> Machine<'a> {
    /// A machine at the schema's initial marking, owned by `owner`.
    pub fn new(schema: &'a Schema, owner: Address) -> Result<Self, Unmodelled> {
        let mut guards = BTreeMap::new();
        for a in &schema.actions {
            let g = guard::compile(&a.guard)
                .map_err(|e| Unmodelled(format!("{}: guard: {e}", a.id)))?;
            guards.insert(a.id.clone(), g);
        }
        let abi = codegen::abi(schema)
            .map_err(|e| Unmodelled(e.to_string()))?
            .into_iter()
            .map(|f| (f.action.clone(), f))
            .collect();
        let mut m = Machine {
            schema,
            fixed: Rc::new(Fixed {
                abi,
                guards,
                time_based: has_time_based_features(schema),
            }),
            storage: Storage::new(),
            owner,
            epoch: 0,
            seq: 0,
        };
        for st in &schema.states {
            if is_map_type(&st.typ) {
                zero_of(map_value_type(&st.typ))?;
                continue;
            }
            zero_of(&st.typ)?;
            if let Some(n) = st
                .initial
                .as_ref()
                .and_then(|v| v.as_u64().or(v.as_f64().map(|f| f as u64)))
            {
                if n != 0 {
                    m.storage
                        .insert((st.id.clone(), Vec::new()), Value::Uint(n as u128));
                }
            }
        }
        Ok(m)
    }

    /// The function surface of `action`.
    pub fn function(&self, action: &str) -> Option<&FunctionAbi> {
        self.fixed.abi.get(action)
    }

    /// Whether the machine can fire `action` at all: not the hand-written
    /// ZK `castVote`, whose meaning is a proof the net does not hold.
    pub fn models(&self, action: &str) -> Result<(), Unmodelled> {
        match self.fixed.abi.get(action) {
            None => Err(Unmodelled(format!("no action {action}"))),
            Some(f) if f.special => Err(Unmodelled(format!(
                "{action} is the hand-written ZK-verified function; its effect is a Groth16 proof check, not arcs"
            ))),
            Some(_) => Ok(()),
        }
    }

    fn state_type(&self, id: &str) -> Option<&str> {
        self.schema.state_by_id(id).map(|s| s.typ.as_str())
    }

    /// The zero a cell of `state` reads as when unset.
    pub fn cell_zero(&self, state: &str) -> Result<Value, Unmodelled> {
        let t = self
            .state_type(state)
            .ok_or_else(|| Unmodelled(format!("no state {state}")))?;
        if is_map_type(t) {
            zero_of(map_value_type(t))
        } else {
            zero_of(t)
        }
    }

    /// A cell's value (its zero when unset).
    pub fn read(&self, cell: &Cell) -> Value {
        self.storage
            .get(cell)
            .cloned()
            .unwrap_or_else(|| self.cell_zero(&cell.0).unwrap_or(Value::Uint(0)))
    }

    fn write(storage: &mut Storage, zero: Value, cell: Cell, v: Value) {
        if v == zero {
            storage.remove(&cell);
        } else {
            storage.insert(cell, v);
        }
    }

    /// `advanceEpoch(epochs)`, the owner-only epoch step of a vesting
    /// schema: no transition of the net, but part of its clock.
    pub fn advance_epoch(&mut self, caller: Address, epochs: u128) -> Outcome {
        if !has_time_based_features(self.schema) {
            return Outcome::Reverted("no epoch functions".into());
        }
        if caller != self.owner {
            return Outcome::Reverted("Unauthorized".into());
        }
        match self.epoch.checked_add(epochs) {
            Some(e) => {
                self.epoch = e;
                self.seq = 0;
                Outcome::Fired {
                    event: Emitted {
                        name: String::new(),
                        args: Vec::new(),
                    },
                    written: Vec::new(),
                }
            }
            None => Outcome::Reverted("epoch overflow".into()),
        }
    }

    /// Fires `call`. On a revert the machine is unchanged.
    pub fn fire(&mut self, call: &Call) -> Result<Outcome, Unmodelled> {
        self.models(&call.action)?;
        let fixed = Rc::clone(&self.fixed);
        let f = &fixed.abi[&call.action];
        if f.privileged && call.caller != self.owner {
            return Ok(Outcome::Reverted("Unauthorized".into()));
        }
        let env = CallEnv { m: self, call };
        if let Some(g) = &fixed.guards[&call.action] {
            match guard::eval_guard(g, &env) {
                Ok(true) => {}
                Ok(false) => {
                    return Ok(Outcome::Reverted(format!(
                        "guard {}",
                        self.schema.action_by_id(&call.action).unwrap().guard
                    )))
                }
                Err(EvalError::Arithmetic(e)) => {
                    return Ok(Outcome::Reverted(format!("guard: {e}")))
                }
                Err(e) => return Err(Unmodelled(format!("{}: guard: {e}", call.action))),
            }
        }
        if let Some(why) = self.template_guard(call) {
            return Ok(why);
        }
        let mut next = self.storage.clone();
        let mut written = Vec::new();
        let inputs = self.schema.input_arcs(&call.action);
        let outputs = self.schema.output_arcs(&call.action);
        for arc in &inputs {
            let typ = self.state_type(&arc.source).unwrap_or_default();
            let read = is_map_type(typ)
                && outputs
                    .iter()
                    .any(|o| o.target == arc.source && o.keys == arc.keys);
            if read {
                continue;
            }
            match self.consume(&mut next, arc, call)? {
                Ok(cell) => written.push(cell),
                Err(why) => return Ok(Outcome::Reverted(why)),
            }
        }
        for arc in &outputs {
            match self.produce(&mut next, arc, call)? {
                Ok(cell) => written.push(cell),
                Err(why) => return Ok(Outcome::Reverted(why)),
            }
        }
        if is_vote_schema(self.schema) {
            let set = match call.action.as_str() {
                "createPoll" => Some(1),
                "closePoll" => Some(2),
                _ => None,
            };
            if let Some(v) = set {
                let cell = ("pollConfig".to_string(), Vec::new());
                Self::write(&mut next, Value::Uint(0), cell.clone(), Value::Uint(v));
                written.push(cell);
            }
        }
        let mut args = vec![Value::Uint(self.epoch), Value::Uint(self.seq)];
        for a in &f.event_args {
            args.push(self.arg(call, a)?);
        }
        self.storage = next;
        self.seq += 1;
        written.dedup();
        Ok(Outcome::Fired {
            event: Emitted {
                name: f.event.clone(),
                args,
            },
            written,
        })
    }

    /// The guards the vesting template adds by action name, which the net
    /// does not state (`codegen`'s `epoch_guards`): `vestClaim` may claim
    /// at most what has vested, `vestRevoke` needs a revocable schedule.
    /// Like `pollConfig` for the vote template, they are part of what the
    /// schema compiles to, so the machine holds them too.
    fn template_guard(&self, call: &Call) -> Option<Outcome> {
        if !self.fixed.time_based {
            return None;
        }
        let env = CallEnv { m: self, call };
        let src = match call.action.as_str() {
            "vestClaim" => "claimAmount <= claimableAmount(tokenId)",
            "vestRevoke" => "vestSchedules[tokenId].revocable",
            _ => return None,
        };
        let node = guard::parse(src).expect("template guard parses");
        match guard::eval_guard(&node, &env) {
            Ok(true) => None,
            Ok(false) => Some(Outcome::Reverted(format!("template guard {src}"))),
            Err(e) => Some(Outcome::Reverted(format!("template guard {src}: {e}"))),
        }
    }

    fn arg(&self, call: &Call, name: &str) -> Result<Value, Unmodelled> {
        if name == "caller" {
            return Ok(Value::Address(call.caller));
        }
        call.args
            .get(name)
            .cloned()
            .ok_or_else(|| Unmodelled(format!("{}: no argument {name}", call.action)))
    }

    fn keys(&self, arc: &Arc, call: &Call) -> Result<Vec<Value>, Unmodelled> {
        arc.keys.iter().map(|k| self.arg(call, k)).collect()
    }

    /// An arc's amount: a literal, a named argument, or the default.
    fn amount(&self, arc: &Arc, typ: &str, call: &Call) -> Result<Value, Unmodelled> {
        let v = &arc.value;
        if v.is_empty() {
            return if is_map_type(typ) {
                self.arg(call, "amount")
            } else {
                Ok(Value::Uint(1))
            };
        }
        if codegen::is_literal_value(v) {
            return Ok(match v.as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                n => Value::Uint(
                    n.parse()
                        .map_err(|_| Unmodelled(format!("literal {n} out of range")))?,
                ),
            });
        }
        self.arg(call, v)
    }

    /// The (cell, value type) an arc touches.
    fn cell(&self, state: &str, arc: &Arc, call: &Call) -> Result<(Cell, String), Unmodelled> {
        let typ = self.state_type(state).unwrap_or_default().to_string();
        let keys = self.keys(arc, call)?;
        let vt = if is_map_type(&typ) {
            if map_key_types(&typ).len() != keys.len() {
                return Err(Unmodelled(format!(
                    "arc {} -> {}: {} keys for {typ}",
                    arc.source,
                    arc.target,
                    keys.len()
                )));
            }
            map_value_type(&typ).to_string()
        } else {
            typ.clone()
        };
        Ok(((state.to_string(), keys), vt))
    }

    fn consume(
        &self,
        next: &mut Storage,
        arc: &Arc,
        call: &Call,
    ) -> Result<Result<Cell, String>, Unmodelled> {
        let (cell, vt) = self.cell(&arc.source, arc, call)?;
        let zero = zero_of(&vt)?;
        let cur = next.get(&cell).cloned().unwrap_or_else(|| zero.clone());
        let new = match (&cur, vt.as_str()) {
            (Value::Uint(c), _) => {
                let Value::Uint(a) =
                    self.amount(arc, self.state_type(&arc.source).unwrap_or_default(), call)?
                else {
                    return Err(Unmodelled(format!(
                        "arc {} -> {}: non-numeric amount",
                        arc.source, arc.target
                    )));
                };
                match c.checked_sub(a) {
                    Some(n) => Value::Uint(n),
                    None => return Ok(Err(format!("{} underflows", show(&cell)))),
                }
            }
            _ => zero.clone(),
        };
        Self::write(next, zero, cell.clone(), new);
        Ok(Ok(cell))
    }

    fn produce(
        &self,
        next: &mut Storage,
        arc: &Arc,
        call: &Call,
    ) -> Result<Result<Cell, String>, Unmodelled> {
        let (cell, vt) = self.cell(&arc.target, arc, call)?;
        let zero = zero_of(&vt)?;
        let cur = next.get(&cell).cloned().unwrap_or_else(|| zero.clone());
        let typ = self.state_type(&arc.target).unwrap_or_default().to_string();
        let new = match vt.as_str() {
            "address" | "bool" => {
                let v = match codegen::default_entry_value(&vt).filter(|_| arc.value.is_empty()) {
                    Some(d) => self.arg(call, d)?,
                    None => self.amount(arc, &typ, call)?,
                };
                if std::mem::discriminant(&v) != std::mem::discriminant(&zero) {
                    return Err(Unmodelled(format!(
                        "arc {} -> {}: {v} into a {vt} entry",
                        arc.source, arc.target
                    )));
                }
                v
            }
            t if t.contains("VestingSchedule") => {
                let u = |n: &str| match self.arg(call, n)? {
                    Value::Uint(x) => Ok(x),
                    v => Err(Unmodelled(format!("{n} = {v} is not a number"))),
                };
                let revocable = match self.arg(call, "revocable")? {
                    Value::Bool(b) => b,
                    v => return Err(Unmodelled(format!("revocable = {v} is not a bool"))),
                };
                Value::Struct(schedule(
                    u("start")?,
                    u("cliff")?,
                    u("end")?,
                    u("total")?,
                    revocable,
                ))
            }
            _ => {
                let (Value::Uint(c), Value::Uint(a)) = (&cur, self.amount(arc, &typ, call)?) else {
                    return Err(Unmodelled(format!(
                        "arc {} -> {}: non-numeric amount",
                        arc.source, arc.target
                    )));
                };
                match c.checked_add(a) {
                    Some(n) => Value::Uint(n),
                    None => return Ok(Err(format!("{} overflows", show(&cell)))),
                }
            }
        };
        Self::write(next, zero, cell.clone(), new);
        Ok(Ok(cell))
    }

    fn vesting_names(&self) -> (String, String) {
        let mut schedules = "vestSchedules".to_string();
        let mut claimed = "vestClaimed".to_string();
        for st in &self.schema.states {
            if st.typ.contains("VestingSchedule") {
                schedules = st.id.clone();
            }
            if st.id == "claimed" || st.id == "vestClaimed" {
                claimed = st.id.clone();
            }
        }
        (schedules, claimed)
    }

    /// The contract's view helpers a guard may call. These are part of the
    /// template the token language compiles to (ERC-4626's `maxWithdraw` /
    /// `maxRedeem`, vesting's `vestedAmount` / `claimableAmount`), so the
    /// machine gives them the same arithmetic.
    fn view(&self, func: &str, args: &[Value]) -> Result<Value, EvalError> {
        let u = |c: &Cell| match self.read(c) {
            Value::Uint(n) => Ok(n),
            v => Err(EvalError::Type(format!("{v} is not a number"))),
        };
        let arith = |what: &str| EvalError::Arithmetic(format!("{func}: {what}"));
        let erc4626 = self.schema.version.starts_with("ERC-04626:");
        match (func, args) {
            ("maxWithdraw", [owner @ Value::Address(_)]) if erc4626 => {
                let shares = u(&("totalShares".into(), vec![]))?;
                if shares == 0 {
                    return Ok(Value::Uint(0));
                }
                let bal = u(&("balances".into(), vec![owner.clone()]))?;
                let assets = u(&("totalAssets".into(), vec![]))?;
                let p = bal.checked_mul(assets).ok_or_else(|| arith("overflow"))?;
                Ok(Value::Uint(p / shares))
            }
            ("maxRedeem", [owner @ Value::Address(_)]) if erc4626 => {
                Ok(Value::Uint(u(&("balances".into(), vec![owner.clone()]))?))
            }
            ("vestedAmount" | "claimableAmount", [id @ Value::Uint(_)])
                if has_time_based_features(self.schema) =>
            {
                let (schedules, claimed) = self.vesting_names();
                let Value::Struct(s) = self.read(&(schedules, vec![id.clone()])) else {
                    return Err(EvalError::Type("schedule is not a struct".into()));
                };
                let f = |k: &str| match s.get(k) {
                    Some(Value::Uint(n)) => *n,
                    _ => 0,
                };
                let vested = if self.epoch < f("cliff") {
                    0
                } else if self.epoch >= f("end") {
                    f("total")
                } else {
                    let elapsed = self
                        .epoch
                        .checked_sub(f("start"))
                        .ok_or_else(|| arith("underflow"))?;
                    let duration = f("end")
                        .checked_sub(f("start"))
                        .ok_or_else(|| arith("underflow"))?;
                    let p = f("total")
                        .checked_mul(elapsed)
                        .ok_or_else(|| arith("overflow"))?;
                    p.checked_div(duration)
                        .ok_or_else(|| arith("division by zero"))?
                };
                if func == "vestedAmount" {
                    return Ok(Value::Uint(vested));
                }
                let done = u(&(claimed, vec![id.clone()]))?;
                Ok(Value::Uint(vested.saturating_sub(done)))
            }
            _ => Err(EvalError::UnknownFunction(func.to_string())),
        }
    }
}

/// A schema constraint's verdict at one marking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstraintCheck {
    Holds,
    Violated,
    /// Outside what the machine evaluates (`forall`, `=>`, aggregates
    /// other than `sum`), with the reason.
    NotChecked(String),
}

impl Machine<'_> {
    /// Every schema constraint, evaluated at the current marking. `sum(m)`
    /// (or `sum("m")`) adds every entry of mapping `m`, or of the
    /// sub-mapping `m[k]...`.
    pub fn check_constraints(&self) -> Vec<(String, ConstraintCheck)> {
        let call = Call {
            action: String::new(),
            caller: Address::ZERO,
            args: BTreeMap::new(),
        };
        let env = ConstraintEnv(CallEnv {
            m: self,
            call: &call,
        });
        self.schema
            .constraints
            .iter()
            .map(|c| {
                let v = match guard::parse(&c.expr) {
                    Err(e) => ConstraintCheck::NotChecked(e.message),
                    Ok(node) => match guard::eval_guard(&node, &env) {
                        Ok(true) => ConstraintCheck::Holds,
                        Ok(false) => ConstraintCheck::Violated,
                        Err(e) => ConstraintCheck::NotChecked(e.to_string()),
                    },
                };
                (c.id.clone(), v)
            })
            .collect()
    }
}

struct ConstraintEnv<'m, 'a>(CallEnv<'m, 'a>);

impl Env for ConstraintEnv<'_, '_> {
    fn ident(&self, name: &str) -> Result<Value, EvalError> {
        self.0.ident(name)
    }
    fn index(&self, object: &Value, index: &Value) -> Result<Value, EvalError> {
        self.0.index(object, index)
    }
    fn call(&self, func: &str, args: &[Value]) -> Result<Value, EvalError> {
        if func != "sum" {
            return self.0.call(func, args);
        }
        let (root, keys) = match args {
            [Value::Ref { root, keys }] => (root.clone(), keys.clone()),
            [Value::Str(name)] => (name.clone(), Vec::new()),
            _ => return Err(EvalError::Type("sum() takes one mapping".into())),
        };
        let mut total: u128 = 0;
        for ((state, k), v) in &self.0.m.storage {
            if *state == root && k.starts_with(&keys) {
                if let Value::Uint(n) = v {
                    total = total
                        .checked_add(*n)
                        .ok_or_else(|| EvalError::Arithmetic("sum overflow".into()))?;
                }
            }
        }
        Ok(Value::Uint(total))
    }
}

/// Renders a cell as `state[k1][k2]`.
pub fn show(cell: &Cell) -> String {
    let mut s = cell.0.clone();
    for k in &cell.1 {
        s.push_str(&format!("[{k}]"));
    }
    s
}

struct CallEnv<'m, 'a> {
    m: &'m Machine<'a>,
    call: &'m Call,
}

impl Env for CallEnv<'_, '_> {
    fn ident(&self, name: &str) -> Result<Value, EvalError> {
        if name == "caller" {
            return Ok(Value::Address(self.call.caller));
        }
        if let Some(v) = self.call.args.get(name) {
            return Ok(v.clone());
        }
        match self.m.state_type(name) {
            Some(t) if is_map_type(t) => Ok(Value::Ref {
                root: name.to_string(),
                keys: Vec::new(),
            }),
            Some(_) => Ok(self.m.read(&(name.to_string(), Vec::new()))),
            None => Err(EvalError::UnknownIdentifier(name.to_string())),
        }
    }

    fn index(&self, object: &Value, index: &Value) -> Result<Value, EvalError> {
        let Value::Ref { root, keys } = object else {
            return Err(EvalError::Type(format!("cannot index {object}")));
        };
        let typ = self.m.state_type(root).unwrap_or_default();
        let key_types = map_key_types(typ);
        let mut keys = keys.clone();
        let want = key_types.get(keys.len()).copied().unwrap_or("");
        let ok = matches!(
            (want, index),
            ("address", Value::Address(_)) | ("uint256", Value::Uint(_)) | ("bool", Value::Bool(_))
        );
        if !ok {
            return Err(EvalError::Type(format!(
                "{root}: key {index} for a {want} key"
            )));
        }
        keys.push(index.clone());
        if keys.len() == key_types.len() {
            Ok(self.m.read(&(root.clone(), keys)))
        } else {
            Ok(Value::Ref {
                root: root.clone(),
                keys,
            })
        }
    }

    fn call(&self, func: &str, args: &[Value]) -> Result<Value, EvalError> {
        if func == "address" {
            return guard::eval::builtin_address(args);
        }
        self.m.view(func, args)
    }
}
