//! One firing of a net over a JSON marking: (a) enablement, access, (b)
//! the guard, (c) the effect. The data-arc semantics every contract
//! backend agreed on, in one place.
//!
//! [`propose_firing`] computes the output marking a valid firing must
//! claim, or the first [`Violation`]; [`validate_firing`] checks a claimed
//! one. Both take the guard evaluator as a parameter: [`Native`] (this
//! crate's, CEL semantics over JSON, what [`crate::Runtime`] uses) or
//! pflow-cel's, which translates the guard to CEL text and runs cel-rust.
//! Everything else, the checks and the effect, is this module, so a
//! difference between the two can only be a guard evaluating differently.
//!
//! The checks, in order:
//!
//! 1. the proposal is well formed: the transition exists, the marking and
//!    bindings are integers within `int64` and of their places' types, no
//!    binding is named like a place, every declared [`Binding`] is present
//!    and of its type;
//! 2. (a) the transition is enabled: every normal or read arc from a token
//!    place finds its weight, no inhibitor arc does, no token place ends
//!    above its capacity;
//! 3. the access modifier holds ([`crate::acl::access_guard`]), else
//!    `unauthorized`;
//! 4. (b) the guard holds ([`crate::acl::action_guard`]);
//! 5. (c) the effect, inputs then outputs in arc order: a numeric value
//!    type adds (output) or subtracts (input) the arc's value, checked
//!    against `int64` overflow and, for an unsigned type, underflow; any
//!    other type (address, bytes32, bool, string, struct) is assigned
//!    (output) or cleared to its zero (input). The value is a binding named
//!    by [`Arc::value`] or a literal (an integer, `true` or `false`); a
//!    value-less arc carries `to` into an address place, `isApproved` (or
//!    `true`) into a bool place, `amount` otherwise. A keyless arc on a scalar place applies to the
//!    place itself. A batch arc ([`Arc::batch`]) applies once per element
//!    of its array bindings.
//!
//! [`Binding`]: crate::schema::Binding
//! [`Arc::value`]: crate::schema::Arc::value
//! [`Arc::batch`]: crate::schema::Arc::batch

pub mod constraint;
pub mod eval;
pub mod value;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::acl;
use crate::guard::Node;
use crate::schema::{Arc, ArcType, Schema, State};
use value::{
    canonical_value, check_integers, check_value, class_of, int_keyed, is_zero, parse_int_key,
    state_type, LeafClass, ValueType,
};

/// Each place's value: a token count for a token place; for a data place a
/// value of its declared type or, for a map type, a JSON object keyed by
/// strings (decimal strings for integer keys). An absent place or entry
/// holds its type's zero value.
pub type Marking = BTreeMap<String, Value>;

/// The transaction's named arguments, `caller` among them: what a guard
/// reads and the arc keys and amounts a firing moves.
pub type Bindings = BTreeMap<String, Value>;

/// A schema and capacities for its token places. A place's capacity is the
/// one given here, else its [`State::capacity`]; zero is unbounded.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Net {
    pub schema: Schema,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capacity: BTreeMap<String, i64>,
}

impl Net {
    pub fn new(schema: Schema) -> Self {
        Net {
            schema,
            capacity: BTreeMap::new(),
        }
    }
}

/// The rule a proposed firing breaks. [`Kind::as_str`] is the name the
/// conformance vectors use, shared with go-pflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    // The proposal itself.
    UnknownTransition,
    MalformedMarking,
    MalformedBindings,
    BindingShadowsState,
    // (a) enablement.
    InsufficientTokens,
    Inhibited,
    CapacityExceeded,
    // Access.
    Unauthorized,
    // (b) the guard.
    GuardUntranslatable,
    GuardError,
    GuardFalse,
    // (c) the effect.
    MissingBinding,
    UnsupportedArc,
    Underflow,
    Overflow,
    MarkingMismatch,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::UnknownTransition => "unknown_transition",
            Kind::MalformedMarking => "malformed_marking",
            Kind::MalformedBindings => "malformed_bindings",
            Kind::BindingShadowsState => "binding_shadows_state",
            Kind::InsufficientTokens => "insufficient_tokens",
            Kind::Inhibited => "inhibited",
            Kind::CapacityExceeded => "capacity_exceeded",
            Kind::Unauthorized => "unauthorized",
            Kind::GuardUntranslatable => "guard_untranslatable",
            Kind::GuardError => "guard_error",
            Kind::GuardFalse => "guard_false",
            Kind::MissingBinding => "missing_binding",
            Kind::UnsupportedArc => "unsupported_arc",
            Kind::Underflow => "underflow",
            Kind::Overflow => "overflow",
            Kind::MarkingMismatch => "marking_mismatch",
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a proposed firing is not valid. `at` names the place (or, for a
/// binding kind, the binding; for an access or guard kind, the
/// transition) the rule failed at; `detail` is for people and differs
/// between implementations.
///
/// `error` is the custom error the standard mandates for the refusal, when
/// it has one, as every contract backend reverts: for `unauthorized`,
/// OpenZeppelin's `OwnableUnauthorizedAccount` or
/// `AccessControlUnauthorizedAccount` (when the schema declares it); for
/// `guard_false`, the [`ClauseError`] of the first clause (top-level `&&`
/// conjunct, in order) that does not hold. Empty otherwise.
///
/// [`ClauseError`]: crate::schema::ClauseError
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub kind: Kind,
    pub at: String,
    pub detail: String,
    pub error: String,
}

impl Violation {
    pub fn new(kind: Kind, at: impl Into<String>, detail: impl Into<String>) -> Self {
        Violation {
            kind,
            at: at.into(),
            detail: detail.into(),
            error: String::new(),
        }
    }

    /// The same violation, naming the standard's custom error.
    pub fn with_error(mut self, error: impl Into<String>) -> Self {
        self.error = error.into();
        self
    }
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind.as_str())?;
        if !self.at.is_empty() {
            write!(f, " at {}", self.at)?;
        }
        if !self.detail.is_empty() {
            write!(f, ": {}", self.detail)?;
        }
        Ok(())
    }
}

impl std::error::Error for Violation {}

/// What a guard evaluation came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardOutcome {
    True,
    /// False; the string is the guard as the evaluator ran it, for people.
    False(String),
    /// An evaluation error (overflow, division by zero, a missing key).
    Error(String),
    /// The guard has no portable form.
    Untranslatable(String),
}

/// Evaluates a desugared guard (or access conjunct) over the canonical
/// input marking and the bindings.
pub trait GuardEvaluator {
    fn evaluate(
        &self,
        schema: &Schema,
        node: &Node,
        marking: &Marking,
        bindings: &Bindings,
    ) -> GuardOutcome;
}

/// This crate's evaluator: [`eval::portable`], then [`eval::eval_guard`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Native;

impl GuardEvaluator for Native {
    fn evaluate(&self, schema: &Schema, node: &Node, m: &Marking, b: &Bindings) -> GuardOutcome {
        if let Err(e) = eval::portable(node) {
            return GuardOutcome::Untranslatable(e);
        }
        match eval::eval_guard(node, schema, m, b) {
            Ok(true) => GuardOutcome::True,
            Ok(false) => GuardOutcome::False(node.to_string()),
            Err(e) => GuardOutcome::Error(e),
        }
    }
}

/// `m`'s canonical form: every place of the schema present, holding its
/// zero value when `m` does not hold it (an opaque scalar, whose zero is
/// not known, is left out instead), and within each place every zero entry
/// dropped.
pub fn canonical(schema: &Schema, m: &Marking) -> Marking {
    let mut out = Marking::new();
    for st in &schema.states {
        let t = state_type(st);
        let mut c = canonical_value(m.get(&st.id).unwrap_or(&Value::Null));
        if t.is_map() {
            if !c.is_object() {
                c = Value::Object(Map::new());
            }
        } else if is_zero(&c) {
            match t.zero_value(schema) {
                Some(z) => c = z,
                None => continue,
            }
        }
        out.insert(st.id.clone(), c);
    }
    out
}

/// Every place known, token counts non-negative integers, data values of
/// their declared types (integer keys in canonical decimal).
pub fn check_marking(schema: &Schema, m: &Marking, side: &str) -> Result<(), Violation> {
    for (id, v) in m {
        let bad = |detail: String| {
            Violation::new(Kind::MalformedMarking, id, format!("{side}: {detail}"))
        };
        let st = schema
            .state_by_id(id)
            .ok_or_else(|| bad("no such place".into()))?;
        check_integers(v).map_err(bad)?;
        check_value(schema, &state_type(st), v).map_err(bad)?;
    }
    Ok(())
}

/// Decides whether firing `transition` with `bindings` takes `marking_in` to
/// `marking_out`, guards run by `ev`: `Ok(())` when the firing is valid,
/// otherwise the first [`Violation`].
pub fn validate_firing(
    net: &Net,
    marking_in: &Marking,
    transition: &str,
    bindings: &Bindings,
    marking_out: &Marking,
    ev: &dyn GuardEvaluator,
) -> Result<(), Violation> {
    let expected = propose_firing(net, marking_in, transition, bindings, ev)?;
    check_marking(&net.schema, marking_out, "out")?;
    let got = canonical(&net.schema, marking_out);
    for st in &net.schema.states {
        let (want, have) = (expected.get(&st.id), got.get(&st.id));
        if want != have {
            return Err(Violation::new(
                Kind::MarkingMismatch,
                &st.id,
                format!("want {}, proposed {}", show(want), show(have)),
            ));
        }
    }
    Ok(())
}

/// The output marking a valid firing must propose, in canonical form, or the
/// [`Violation`] that makes any proposal invalid.
pub fn propose_firing(
    net: &Net,
    marking_in: &Marking,
    transition: &str,
    bindings: &Bindings,
    ev: &dyn GuardEvaluator,
) -> Result<Marking, Violation> {
    propose(
        &net.schema,
        &net.capacity,
        marking_in,
        transition,
        bindings,
        ev,
    )
}

/// [`propose_firing`] over a borrowed schema and capacities.
pub fn propose(
    s: &Schema,
    capacity: &BTreeMap<String, i64>,
    marking_in: &Marking,
    transition: &str,
    bindings: &Bindings,
    ev: &dyn GuardEvaluator,
) -> Result<Marking, Violation> {
    let Some(action) = s.action_by_id(transition) else {
        return Err(Violation::new(Kind::UnknownTransition, transition, ""));
    };
    check_marking(s, marking_in, "in")?;
    for (name, v) in bindings {
        check_integers(v).map_err(|e| Violation::new(Kind::MalformedBindings, name, e))?;
    }
    for name in bindings.keys() {
        if s.state_by_id(name).is_some() {
            return Err(Violation::new(Kind::BindingShadowsState, name, ""));
        }
    }
    for b in &action.bindings {
        let v = bindings.get(&b.name).ok_or_else(|| {
            Violation::new(
                Kind::MissingBinding,
                &b.name,
                format!("declared {:?} binding of {transition}", b.source),
            )
        })?;
        check_value(s, &ValueType::Scalar(b.typ.clone()), v)
            .map_err(|e| Violation::new(Kind::MalformedBindings, &b.name, e))?;
    }
    let mk = canonical(s, marking_in);
    let tokens = |id: &str| mk.get(id).and_then(Value::as_i64).unwrap_or(0);

    // (a) Enablement: every token arc in, in arc order, then capacities.
    let mut delta: BTreeMap<&str, i64> = BTreeMap::new();
    for arc in &s.arcs {
        if arc.target == transition {
            if let Some(st) = s.state_by_id(&arc.source).filter(|st| st.is_token()) {
                let (have, w) = (tokens(&st.id), arc.effective_weight());
                if arc.typ == ArcType::Inhibitor {
                    if have >= w {
                        return Err(Violation::new(
                            Kind::Inhibited,
                            &st.id,
                            format!("holds {have}, inhibitor weight {w}"),
                        ));
                    }
                } else if have < w {
                    return Err(Violation::new(
                        Kind::InsufficientTokens,
                        &st.id,
                        format!("holds {have}, needs {w}"),
                    ));
                }
                if !arc.is_read_only() {
                    *delta.entry(&st.id).or_default() -= w;
                }
            }
        }
        if arc.source == transition {
            if let Some(st) = s.state_by_id(&arc.target).filter(|st| st.is_token()) {
                *delta.entry(&st.id).or_default() += arc.effective_weight();
            }
        }
    }
    for st in s.states.iter().filter(|st| st.is_token()) {
        let after = tokens(&st.id) + delta.get(st.id.as_str()).copied().unwrap_or(0);
        let cap = capacity.get(&st.id).copied().unwrap_or(st.capacity);
        if cap > 0 && after > cap {
            return Err(Violation::new(
                Kind::CapacityExceeded,
                &st.id,
                format!("would hold {after}, capacity {cap}"),
            ));
        }
    }

    // Access, then (b) the guard, over the input marking and the bindings.
    let untranslatable =
        |e: acl::AclError| Violation::new(Kind::GuardUntranslatable, transition, e.to_string());
    if let Some(node) = acl::access_guard(s, action).map_err(untranslatable)? {
        match ev.evaluate(s, &node, &mk, bindings) {
            GuardOutcome::True => {}
            GuardOutcome::False(src) => {
                let e = access_error(s, action);
                return Err(Violation::new(Kind::Unauthorized, transition, src).with_error(e));
            }
            GuardOutcome::Error(e) => return Err(Violation::new(Kind::GuardError, transition, e)),
            GuardOutcome::Untranslatable(e) => {
                return Err(Violation::new(Kind::GuardUntranslatable, transition, e))
            }
        }
    }
    if let Some(node) = acl::action_guard(s, action).map_err(untranslatable)? {
        match ev.evaluate(s, &node, &mk, bindings) {
            GuardOutcome::True => {}
            GuardOutcome::False(src) => {
                let e = clause_error(s, action, &node, &mk, bindings, ev);
                return Err(Violation::new(Kind::GuardFalse, transition, src).with_error(e));
            }
            GuardOutcome::Error(e) => return Err(Violation::new(Kind::GuardError, transition, e)),
            GuardOutcome::Untranslatable(e) => {
                return Err(Violation::new(Kind::GuardUntranslatable, transition, e))
            }
        }
    }

    // (c) The effect: inputs, then outputs, in arc order, as a contract
    // applies them.
    let mut next = mk.clone();
    for st in s.states.iter().filter(|st| st.is_token()) {
        let after = tokens(&st.id) + delta.get(st.id.as_str()).copied().unwrap_or(0);
        next.insert(st.id.clone(), Value::from(after));
    }
    for output in [false, true] {
        for arc in &s.arcs {
            let id = match output {
                false if arc.target == transition => &arc.source,
                true if arc.source == transition => &arc.target,
                _ => continue,
            };
            if let Some(st) = s.state_by_id(id).filter(|st| !st.is_token()) {
                if arc.batch {
                    apply_batch_arc(s, &mut next, st, arc, bindings, output)?;
                } else {
                    apply_data_arc(s, &mut next, st, arc, bindings, output)?;
                }
            }
        }
    }
    Ok(canonical(s, &next))
}

/// The custom error a refused access modifier reverts with, when the schema
/// declares OpenZeppelin's.
pub fn access_error(s: &Schema, action: &crate::schema::Action) -> String {
    let e = match acl::parse_access(&action.access) {
        Ok(acl::Access::OnlyOwner) => "OwnableUnauthorizedAccount",
        Ok(acl::Access::OnlyRole(_)) => "AccessControlUnauthorizedAccount",
        _ => return String::new(),
    };
    if s.errors.iter().any(|d| d.id == e) {
        e.to_string()
    } else {
        String::new()
    }
}

/// The first clause (1-based top-level `&&` conjunct of the desugared
/// guard, in order) that does not evaluate to true, when the whole guard is
/// false.
pub fn failing_clause(
    s: &Schema,
    guard: &Node,
    m: &Marking,
    b: &Bindings,
    ev: &dyn GuardEvaluator,
) -> Option<usize> {
    guard
        .conjuncts()
        .into_iter()
        .position(|c| ev.evaluate(s, c, m, b) != GuardOutcome::True)
        .map(|i| i + 1)
}

/// The custom error of the first failing clause, if the action maps one.
fn clause_error(
    s: &Schema,
    action: &crate::schema::Action,
    guard: &Node,
    m: &Marking,
    b: &Bindings,
    ev: &dyn GuardEvaluator,
) -> String {
    if action.errors.is_empty() {
        return String::new();
    }
    let Some(n) = failing_clause(s, guard, m, b, ev) else {
        return String::new();
    };
    action
        .errors
        .iter()
        .find(|e| e.clause == n)
        .map(|e| e.error.clone())
        .unwrap_or_default()
}

/// The value name an arc carries: [`Arc::value`] or, when it names none,
/// the default for the place's value type, as every contract backend reads
/// a value-less arc: `to` into an address place, `isApproved` (when the
/// transaction binds it, else the literal `true`) into a bool place, and
/// `amount` otherwise.
pub fn arc_value_name<'a>(schema: &Schema, arc: &'a Arc, binds: &Bindings) -> &'a str {
    if !arc.value.is_empty() {
        return arc.value.as_str();
    }
    let place = schema
        .state_by_id(&arc.target)
        .or_else(|| schema.state_by_id(&arc.source));
    let leaf = place.map(|st| state_type(st).leaf().to_string());
    match leaf.as_deref().map(|l| class_of(schema, l)) {
        Some(LeafClass::Address) => "to",
        Some(LeafClass::Bool) if binds.contains_key("isApproved") => "isApproved",
        Some(LeafClass::Bool) => "true",
        _ => "amount",
    }
}

/// A literal arc value: an integer, `true` or `false`.
pub fn arc_literal(v: &str) -> Option<Value> {
    match v {
        "true" => Some(Value::Bool(true)),
        "false" => Some(Value::Bool(false)),
        _ => v.parse::<i64>().ok().map(Value::from),
    }
}

/// Applies a batch arc once per element of its array bindings, scalar
/// bindings repeated.
fn apply_batch_arc(
    schema: &Schema,
    m: &mut Marking,
    st: &State,
    arc: &Arc,
    binds: &Bindings,
    output: bool,
) -> Result<(), Violation> {
    let vname = arc_value_name(schema, arc, binds);
    let names: Vec<&str> = arc
        .keys
        .iter()
        .map(String::as_str)
        .chain((arc_literal(vname).is_none()).then_some(vname))
        .collect();
    let mut len: Option<(usize, &str)> = None;
    for n in &names {
        if let Some(Value::Array(a)) = binds.get(*n) {
            match len {
                None => len = Some((a.len(), n)),
                Some((l, first)) if l != a.len() => {
                    return Err(Violation::new(
                        Kind::MalformedBindings,
                        *n,
                        format!("{} elements, {first} has {l}", a.len()),
                    ))
                }
                _ => {}
            }
        }
    }
    let Some((n, _)) = len else {
        return apply_data_arc(schema, m, st, arc, binds, output);
    };
    for i in 0..n {
        let mut b = binds.clone();
        for name in &names {
            if let Some(Value::Array(a)) = binds.get(*name) {
                b.insert(name.to_string(), a[i].clone());
            }
        }
        apply_data_arc(schema, m, st, arc, &b, output)?;
    }
    Ok(())
}

/// Moves an arc's value into (output) or out of (input) a data place: added
/// or subtracted for a numeric value type, assigned (output) or cleared
/// (input) for the others.
fn apply_data_arc(
    schema: &Schema,
    m: &mut Marking,
    st: &State,
    arc: &Arc,
    binds: &Bindings,
    output: bool,
) -> Result<(), Violation> {
    let t = state_type(st);
    if arc.keys.len() != t.depth() {
        return Err(Violation::new(
            Kind::UnsupportedArc,
            &st.id,
            format!("{} keys for {t} ({} map levels)", arc.keys.len(), t.depth()),
        ));
    }
    // The path of map keys, as the marking spells them.
    let mut path = Vec::with_capacity(arc.keys.len());
    let mut lvl = &t;
    for name in &arc.keys {
        let ValueType::Map { key, elem } = lvl else {
            unreachable!("depth checked")
        };
        let bv = binds.get(name).ok_or_else(|| {
            Violation::new(
                Kind::MissingBinding,
                name,
                format!("an arc key of {}", st.id),
            )
        })?;
        let k = match bv {
            Value::Number(n) => {
                if !int_keyed(key) {
                    return Err(Violation::new(
                        Kind::MalformedBindings,
                        name,
                        format!("an integer key for a {key} key"),
                    ));
                }
                n.as_i64().expect("integers checked").to_string()
            }
            Value::String(k) => {
                if int_keyed(key) && parse_int_key(k).is_none() {
                    return Err(Violation::new(
                        Kind::MalformedBindings,
                        name,
                        "not an integer key",
                    ));
                }
                k.clone()
            }
            _ => {
                return Err(Violation::new(
                    Kind::MalformedBindings,
                    name,
                    "a map key must be an integer or a string",
                ))
            }
        };
        path.push(k);
        lvl = elem;
    }
    let leaf = ValueType::Scalar(t.leaf().to_string());
    let class = class_of(schema, t.leaf());

    // The value the arc carries: a literal, or a binding.
    let vname = arc_value_name(schema, arc, binds);
    let value: Option<Value> = arc_literal(vname).or_else(|| binds.get(vname).cloned());
    let numeric = class.is_numeric();
    if value.is_none() && (numeric || output) {
        return Err(Violation::new(
            Kind::MissingBinding,
            vname,
            format!("the value of an arc on {}", st.id),
        ));
    }

    // The slot the leaf lives in, creating maps on the way.
    let slot: &mut Value = if path.is_empty() {
        m.entry(st.id.clone()).or_insert(Value::Null)
    } else {
        let mut cur = m
            .entry(st.id.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        for k in &path {
            if !cur.is_object() {
                *cur = Value::Object(Map::new());
            }
            cur = cur
                .as_object_mut()
                .expect("object")
                .entry(k.clone())
                .or_insert(Value::Null);
        }
        cur
    };
    if numeric {
        let n = value.as_ref().and_then(Value::as_i64).ok_or_else(|| {
            Violation::new(
                Kind::MalformedBindings,
                vname,
                "an amount must be an integer",
            )
        })?;
        if class == LeafClass::Unsigned && n < 0 {
            return Err(Violation::new(
                Kind::MalformedBindings,
                vname,
                "a negative amount for an unsigned place",
            ));
        }
        let cur = slot.as_i64().unwrap_or(0);
        let r = if output {
            cur.checked_add(n)
        } else {
            cur.checked_sub(n)
        }
        .ok_or_else(|| Violation::new(Kind::Overflow, &st.id, ""))?;
        if class == LeafClass::Unsigned && r < 0 {
            return Err(Violation::new(
                Kind::Underflow,
                &st.id,
                format!("{cur} - {n}"),
            ));
        }
        *slot = Value::from(r);
    } else if !output {
        *slot = leaf.zero_value(schema).unwrap_or(Value::Null);
    } else {
        let v = value.expect("checked above");
        check_value(schema, &leaf, &v)
            .map_err(|e| Violation::new(Kind::MalformedBindings, vname, e))?;
        *slot = canonical_value(&v);
    }
    Ok(())
}

fn show(v: Option<&Value>) -> String {
    match v {
        None => "nothing".into(),
        Some(v) => v.to_string(),
    }
}
