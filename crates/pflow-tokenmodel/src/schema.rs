//! Token model schema types.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

/// Discriminates between token-counting and data-holding states.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Token,
    #[default]
    Data,
}

/// A named container in a schema.
///
/// `initial` may name a [`Schema::genesis`] parameter as the string
/// `"$name"`, as a value or as an object key at any depth (an Ownable
/// `owner` starts as `"$initialOwner"`); [`Schema::instantiate`] replaces
/// it with the deployment's argument.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub id: String,

    #[serde(default, skip_serializing_if = "is_default_kind")]
    pub kind: Kind,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<serde_json::Value>,

    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[serde(rename = "type")]
    pub typ: String,

    #[serde(default, skip_serializing_if = "is_false")]
    pub exported: bool,

    /// A token place's capacity: no firing may leave it holding more.
    /// Zero (absent from JSON) is unbounded, as in the metamodel firing
    /// rule. [`crate::firing`] enforces it (`capacity_exceeded`).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub capacity: i64,
}

fn sorted_bindings<S: serde::Serializer>(
    m: &Option<HashMap<String, String>>,
    s: S,
) -> Result<S::Ok, S::Error> {
    match m {
        Some(m) => s.serialize_some(&m.iter().collect::<std::collections::BTreeMap<_, _>>()),
        None => s.serialize_none(),
    }
}

fn is_default_kind(k: &Kind) -> bool {
    *k == Kind::Data
}

fn is_false(b: &bool) -> bool {
    !b
}

impl State {
    pub fn is_token(&self) -> bool {
        self.kind == Kind::Token
    }

    pub fn is_data(&self) -> bool {
        self.kind == Kind::Data
    }

    /// Returns the initial token count (for TokenState).
    pub fn initial_tokens(&self) -> i64 {
        if !self.is_token() {
            return 0;
        }
        match &self.initial {
            Some(v) => v.as_i64().unwrap_or(0),
            None => 0,
        }
    }
}

/// A state-changing operation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Action {
    pub id: String,

    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub guard: String,

    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub event_id: String,

    /// Serialized in key order, so a schema's JSON (and [`Schema::cid`])
    /// does not depend on the map's iteration order.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "sorted_bindings"
    )]
    pub event_bindings: Option<HashMap<String, String>>,

    /// Who may fire the action, as an OpenZeppelin modifier: `onlyOwner`
    /// (the caller is the `owner` place) or `onlyRole(R)` (`hasRole(R,
    /// caller)`, where `R` is a declared [`Role`] name or a guard
    /// expression of type bytes32, such as `roleAdmin[role]`). Empty: anyone.
    /// [`crate::acl`] desugars it to a guard conjunct over the ACL places;
    /// it is checked before [`Action::guard`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub access: String,

    /// Values the transaction carries that come from outside the net (the
    /// clock, a view of the contract, a signature check, a callback's
    /// answer). The guard reads each by its name; every backend computes it
    /// as [`Binding::source`] says and feeds it in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<Binding>,

    /// The custom error a guard clause reverts with, where the standard
    /// mandates one (OpenZeppelin's `ERC20InsufficientBalance`): clause `n`
    /// is the n-th top-level `&&` conjunct of [`Action::guard`] as written,
    /// 1-based. A refused firing names the error of the first clause that
    /// does not hold ([`crate::firing::Violation::error`]); a clause with no
    /// entry has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ClauseError>,

    /// Events emitted after the declared one ([`Action::event_id`]), each
    /// only when its condition holds over the input marking and the
    /// bindings (EIP-5192's `Locked` on a mint that locks).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emits: Vec<Emit>,
}

/// A clause's custom error: the [`ErrorDecl`] it names and its arguments,
/// guard expressions over the input marking and the bindings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClauseError {
    pub clause: usize,
    pub error: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

/// An event emission: the event, a guard expression per parameter, and an
/// optional condition (empty: always).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Emit {
    pub event: String,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub bindings: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub when: String,
}

/// A read-only function the contract declares: a constant from a genesis
/// parameter (ERC-20 `name()`, `"$name"`), or OpenZeppelin's `tokenURI`
/// rule `concat($baseURI, tokenId)`: the base followed by the decimal id,
/// or the empty string when the base is empty. `require` (a guard over the
/// marking and the parameters) must hold, else the view reverts with
/// `error`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    pub returns: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub require: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ClauseError>,
}

/// An ERC-165 interface the contract reports in `supportsInterface`: its
/// name and its id, the XOR of its function selectors.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Interface {
    pub name: String,
    pub id: String,
}

/// Where a declared [`Binding`]'s value comes from. Each backend computes
/// it its own way (`docs/standards.md`, "The binding contract"); a
/// validator is handed the value and cannot recompute it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BindingSource {
    /// The block time in seconds (`now`).
    #[default]
    Clock,
    /// A view of the contract's own state the net does not spell out
    /// (`maxWithdraw(owner)`, `vestedPayout(tokenId)`).
    View,
    /// Whether a signature over the transaction is valid (ERC-2612 permit).
    Signature,
    /// Whether a called contract accepted the call (ERC-1363
    /// `onTransferReceived`, ERC-721/1155 receiver hooks).
    Callback,
    /// Whether a proof verifies (a Groth16 verifier).
    Verifier,
}

/// A typed value the transaction supplies from outside the net.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub name: String,
    #[serde(rename = "type")]
    pub typ: String,
    pub source: BindingSource,
    /// What the value is, as a call in the standard's own terms
    /// (`maxWithdraw(owner)`): the backend's specification, not code.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub call: String,
    /// For a `callback` binding, the argument the hook is called on (`to`,
    /// `spender`): the receiver, an account distinct from the caller in
    /// every conformance vector, so a backend whose receiver is a program
    /// that cannot sign (Solana) can run them. Standards v2.2.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub receiver: String,
}

/// An access-control role: OpenZeppelin `AccessControl`'s `bytes32` role
/// id, its name for guards, and the role that administers it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Role {
    /// The name guards and `onlyRole` use (`MINTER_ROLE`).
    pub name: String,
    /// The bytes32 id, `0x` and 64 lowercase hex digits:
    /// `keccak256("MINTER_ROLE")`, or all zeros for `DEFAULT_ADMIN_ROLE`.
    pub id: String,
    /// The administering role's name; empty means `DEFAULT_ADMIN_ROLE`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub admin: String,
}

/// A struct value type a state may hold (`map[uint256]VestingSchedule`).
/// Its zero value has every field at its type's zero, so a missing key
/// reads as that zero.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StructType {
    pub name: String,
    pub fields: Vec<Field>,
}

/// One field of a [`StructType`]: a scalar type (`uint256`, `address`,
/// `bool`, `bytes32`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub typ: String,
}

/// A deployment parameter: a value the initial marking depends on (the
/// initial owner), named in a state's `initial` as `"$name"`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub typ: String,
}

/// A custom error a backend reverts with (OpenZeppelin's
/// `OwnableUnauthorizedAccount(address)`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ErrorDecl {
    pub id: String,
    pub signature: String,
    #[serde(default)]
    pub parameters: Vec<EventParameter>,
}

/// Discriminates between normal, inhibitor and read arcs, mirroring
/// `pflow_metamodel::ArcType`.
///
/// **Deliberate wire-format extension, not present in go-pflow's
/// `tokenmodel/schema.go`.** go-pflow's `Arc` struct has no weight or type
/// field at all — every token arc is implicitly weight 1, normal-typed, and
/// there is no way to express an inhibitor or read arc in a schema document.
/// That is one half of the four defects ROADMAP.md Phase 5 lists for
/// `tokenmodel::Runtime` ("weights are ignored, inhibitors ignored"): there
/// was nothing in the wire format *to* honour. Since go-pflow's own schema
/// cannot be changed unilaterally from here (ground rule: "do not fix one
/// side alone"), these two fields are added as `#[serde(default)]` additions
/// that a go-pflow-produced document round-trips through unchanged (absent
/// fields default to `Normal`/weight 1, matching prior behaviour exactly)
/// and that a go-pflow reader simply ignores as unknown JSON — the same
/// backward/forward compatible shape `Arc::kinetic` uses in
/// `pflow-metamodel`. See `runtime.rs`'s module doc for the full divergence
/// note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArcType {
    #[default]
    #[serde(rename = "")]
    Normal,
    Inhibitor,
    Read,
}

fn is_normal_arc(t: &ArcType) -> bool {
    matches!(t, ArcType::Normal)
}

fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}

/// An arc connecting states and actions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Arc {
    pub source: String,
    pub target: String,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,

    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,

    /// Token-state arc weight. Zero (absent from JSON) means the effective
    /// weight is 1 — see [`Arc::effective_weight`]. Meaningless for arcs
    /// touching a data state, which use `keys`/`value` instead.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub weight: i64,

    /// Token-state arc kind. See [`ArcType`]'s doc comment: this field does
    /// not exist in go-pflow's schema.
    #[serde(default, skip_serializing_if = "is_normal_arc")]
    #[serde(rename = "type")]
    pub typ: ArcType,

    /// A batch arc: the bindings it names that are arrays (`ids`, and the
    /// value `values`) are zipped, the arc applied once per element in
    /// order, scalar keys repeated. Arrays of different lengths are a
    /// malformed transaction.
    #[serde(default, skip_serializing_if = "is_false")]
    pub batch: bool,
}

impl Arc {
    pub fn is_inhibitor(&self) -> bool {
        self.typ == ArcType::Inhibitor
    }

    pub fn is_read(&self) -> bool {
        self.typ == ArcType::Read
    }

    /// True if this arc only tests the marking and moves no tokens.
    pub fn is_read_only(&self) -> bool {
        self.is_inhibitor() || self.is_read()
    }

    /// An unset (zero) weight defaults to 1, matching the firing rule and
    /// go-pflow's implicit "every token arc moves exactly one token".
    pub fn effective_weight(&self) -> i64 {
        if self.weight == 0 {
            1
        } else {
            self.weight
        }
    }
}

/// A constraint that must hold across all snapshots.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Constraint {
    pub id: String,
    pub expr: String,
}

/// An Ethereum event that can trigger state changes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub signature: String,

    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub topic: String,

    #[serde(default)]
    pub parameters: Vec<EventParameter>,
}

/// A single parameter in an event signature.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EventParameter {
    pub name: String,

    #[serde(rename = "type")]
    pub typ: String,

    #[serde(default, skip_serializing_if = "is_false")]
    pub indexed: bool,
}

/// A complete tokenmodel schema definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Schema {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,

    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,

    pub states: Vec<State>,
    pub actions: Vec<Action>,
    pub arcs: Vec<Arc>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<Constraint>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Event>,

    /// Custom errors (OpenZeppelin's), for backends that revert with them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ErrorDecl>,

    /// Struct value types the states use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<StructType>,

    /// Access-control roles, by name, for `onlyRole` and `hasRole`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<Role>,

    /// Deployment parameters the initial marking names as `"$name"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genesis: Vec<Param>,

    /// Events the deployment emits, after the initial marking is written
    /// (OpenZeppelin's constructor calling `_setRoleAdmin`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genesis_events: Vec<Emit>,

    /// Declared read-only functions (ERC-20 `name`, ERC-721 `tokenURI`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<View>,

    /// ERC-165 interfaces `supportsInterface` reports; IERC165 itself is
    /// listed too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<Interface>,
}

impl Default for Schema {
    fn default() -> Self {
        Self::new("")
    }
}

impl Schema {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: "1.0.0".into(),
            states: Vec::new(),
            actions: Vec::new(),
            arcs: Vec::new(),
            constraints: Vec::new(),
            events: Vec::new(),
            errors: Vec::new(),
            types: Vec::new(),
            roles: Vec::new(),
            genesis: Vec::new(),
            genesis_events: Vec::new(),
            views: Vec::new(),
            interfaces: Vec::new(),
        }
    }

    pub fn struct_type(&self, name: &str) -> Option<&StructType> {
        self.types.iter().find(|t| t.name == name)
    }

    pub fn role_by_name(&self, name: &str) -> Option<&Role> {
        self.roles.iter().find(|r| r.name == name)
    }

    /// The schema with every `"$param"` in a state's `initial` (a value or
    /// an object key, at any depth) replaced by `args[param]`: the initial
    /// marking of one deployment. A missing argument, a `$` name that is
    /// not a declared [`Param`], or a non-string argument used as a key is
    /// an error. The result declares no genesis parameters.
    pub fn instantiate(
        &self,
        args: &std::collections::BTreeMap<String, serde_json::Value>,
    ) -> Result<Schema, String> {
        fn subst(
            v: &serde_json::Value,
            s: &Schema,
            args: &std::collections::BTreeMap<String, serde_json::Value>,
        ) -> Result<serde_json::Value, String> {
            use serde_json::Value;
            let lookup = |name: &str| -> Result<Value, String> {
                if !s.genesis.iter().any(|p| p.name == name) {
                    return Err(format!("${name} is not a genesis parameter"));
                }
                args.get(name)
                    .cloned()
                    .ok_or_else(|| format!("no argument for genesis parameter {name}"))
            };
            Ok(match v {
                Value::String(t) if t.starts_with('$') => lookup(&t[1..])?,
                Value::Object(m) => {
                    let mut out = serde_json::Map::new();
                    for (k, e) in m {
                        let key = match k.strip_prefix('$') {
                            Some(name) => match lookup(name)? {
                                Value::String(s) => s,
                                Value::Number(n) => n.to_string(),
                                other => return Err(format!("${name} = {other} cannot be a key")),
                            },
                            None => k.clone(),
                        };
                        out.insert(key, subst(e, s, args)?);
                    }
                    Value::Object(out)
                }
                Value::Array(a) => Value::Array(
                    a.iter()
                        .map(|e| subst(e, s, args))
                        .collect::<Result<_, _>>()?,
                ),
                other => other.clone(),
            })
        }
        let mut out = self.clone();
        for st in &mut out.states {
            if let Some(v) = &st.initial {
                st.initial = Some(subst(v, self, args)?);
            }
        }
        for v in &mut out.views {
            v.value = self.subst_view(&v.value, args)?;
        }
        out.genesis.clear();
        Ok(out)
    }

    /// A view value: the expression as written, with each `$param` replaced
    /// by its argument as a literal (a string quoted).
    fn subst_view(&self, text: &str, args: &BTreeMap<String, serde_json::Value>) -> Result<String, String> {
        let mut out = String::new();
        let mut rest = text;
        while let Some(i) = rest.find('$') {
            out.push_str(&rest[..i]);
            let tail = &rest[i + 1..];
            let end = tail
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(tail.len());
            let name = &tail[..end];
            if !self.genesis.iter().any(|p| p.name == name) {
                return Err(format!("${name} is not a genesis parameter"));
            }
            let v = args
                .get(name)
                .ok_or_else(|| format!("no argument for genesis parameter {name}"))?;
            match v {
                serde_json::Value::String(s) => out.push_str(&serde_json::to_string(s).unwrap()),
                other => out.push_str(&other.to_string()),
            }
            rest = &tail[end..];
        }
        out.push_str(rest);
        Ok(out)
    }

    pub fn add_state(&mut self, st: State) -> &mut Self {
        self.states.push(st);
        self
    }

    pub fn add_token_state(&mut self, id: impl Into<String>, initial: i64) -> &mut Self {
        self.states.push(State {
            id: id.into(),
            kind: Kind::Token,
            initial: Some(serde_json::Value::Number(initial.into())),
            typ: "int".into(),
            exported: false,
            ..Default::default()
        });
        self
    }

    pub fn add_data_state(
        &mut self,
        id: impl Into<String>,
        typ: impl Into<String>,
        initial: Option<serde_json::Value>,
        exported: bool,
    ) -> &mut Self {
        self.states.push(State {
            id: id.into(),
            kind: Kind::Data,
            typ: typ.into(),
            initial,
            exported,
            ..Default::default()
        });
        self
    }

    pub fn add_action(&mut self, a: Action) -> &mut Self {
        self.actions.push(a);
        self
    }

    pub fn add_arc(&mut self, a: Arc) -> &mut Self {
        self.arcs.push(a);
        self
    }

    pub fn add_constraint(&mut self, c: Constraint) -> &mut Self {
        self.constraints.push(c);
        self
    }

    pub fn add_event(&mut self, e: Event) -> &mut Self {
        self.events.push(e);
        self
    }

    pub fn state_by_id(&self, id: &str) -> Option<&State> {
        self.states.iter().find(|s| s.id == id)
    }

    pub fn action_by_id(&self, id: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.id == id)
    }

    pub fn event_by_id(&self, id: &str) -> Option<&Event> {
        self.events.iter().find(|e| e.id == id)
    }

    pub fn action_for_event(&self, event_id: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.event_id == event_id)
    }

    /// Returns all arcs flowing into an action.
    pub fn input_arcs(&self, action_id: &str) -> Vec<&Arc> {
        self.arcs.iter().filter(|a| a.target == action_id).collect()
    }

    /// Returns all arcs flowing out of an action.
    pub fn output_arcs(&self, action_id: &str) -> Vec<&Arc> {
        self.arcs.iter().filter(|a| a.source == action_id).collect()
    }

    pub fn token_states(&self) -> Vec<&State> {
        self.states.iter().filter(|s| s.is_token()).collect()
    }

    pub fn data_states(&self) -> Vec<&State> {
        self.states.iter().filter(|s| s.is_data()).collect()
    }
}
