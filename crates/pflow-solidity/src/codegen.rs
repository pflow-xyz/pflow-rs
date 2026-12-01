//! Schema → Solidity contract, ported from go-pflow's
//! `codegen/solidity/codegen.go` and its newer production copy in
//! bitwrap-io (`solidity/codegen.go`).
//!
//! The template is the Go one, section for section: SPDX and pragma, a
//! title comment, struct definitions, access control (`contractOwner`,
//! `onlyOwner`), state variables, one event per action, the constructor,
//! one external function per action (guard `require`s, then input-arc
//! decrements, then output-arc increments/assignments, then the event),
//! epoch functions for vesting schemas, view helpers, admin functions and
//! (unless production) the testing helpers.
//!
//! Where the two Go sources differ this follows whichever changed the
//! behaviour last. The result is byte-identical to bitwrap-io's output for
//! its ERC templates except for the deliberate differences listed in
//! `docs/solidity.md` and pinned by `tests/parity.rs`:
//!
//! 1. A consumed entry of an address or bool mapping is cleared (`delete`).
//!    Both Go generators emit nothing for an input arc from such a map, so
//!    an ERC-721 `burn` left the owner in place and `transferFrom` kept the
//!    approval the model's arc says it consumes. Found by the harness.
//! 2. `int` token states compile to `uint256` (go-pflow's later fix;
//!    bitwrap emitted Solidity's signed `int`).
//! 3. Guards are printed from the AST with the parentheses precedence
//!    needs, and an untranslatable guard is an error, not a string paste
//!    (see [`crate::guardgen`]).
//! 4. Parameters outside the fixed order lists are emitted sorted by name;
//!    Go emits them in map-iteration order, which changes run to run.

use std::collections::BTreeMap;

use pflow_tokenmodel::{Action, Arc, Schema};

use crate::guardgen::{GuardError, GuardTranslator};

/// Code generation failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodegenError {
    #[error("action {action}: arc {source_id} -> {target}: {message}")]
    Arc {
        action: String,
        source_id: String,
        target: String,
        message: String,
    },
    #[error("action {action}: {source}")]
    Guard {
        action: String,
        #[source]
        source: GuardError,
    },
}

/// Generation options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Emit the testing helpers (`unsafeBecomeOwner` and friends): bitwrap's
    /// `Generate` (true) versus `GenerateProduction` (false).
    pub test_helpers: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { test_helpers: true }
    }
}

/// A Solidity parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub typ: String,
}

/// An event parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventParam {
    pub name: String,
    pub typ: String,
    pub indexed: bool,
}

/// One action's contract surface: what the generated function takes and
/// what it emits. The harness calls functions and checks events through
/// this, so the test generator never re-derives a signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionAbi {
    pub action: String,
    pub name: String,
    pub params: Vec<Param>,
    /// `onlyOwner`.
    pub privileged: bool,
    pub event: String,
    /// The event's parameters after `epoch` and `seq`.
    pub event_params: Vec<EventParam>,
    /// The emitted arguments after `currentEpoch, eventSequence++`, as
    /// parameter names (`caller` for `msg.sender`).
    pub event_args: Vec<String>,
    /// The hand-written ZK-verified `castVote` of a vote schema: not an
    /// arc-driven function.
    pub special: bool,
}

/// The Solidity source for `schema`, with test helpers.
pub fn generate(schema: &Schema) -> Result<String, CodegenError> {
    generate_with(schema, Options::default())
}

/// The Solidity source for `schema`, without test helpers.
pub fn generate_production(schema: &Schema) -> Result<String, CodegenError> {
    generate_with(
        schema,
        Options {
            test_helpers: false,
        },
    )
}

/// The Solidity source for `schema` under `opts`.
pub fn generate_with(schema: &Schema, opts: Options) -> Result<String, CodegenError> {
    Generator { schema, opts }.generate()
}

/// Each action's function and event, in schema order.
pub fn abi(schema: &Schema) -> Result<Vec<FunctionAbi>, CodegenError> {
    let g = Generator {
        schema,
        opts: Options::default(),
    };
    schema.actions.iter().map(|a| g.function_abi(a)).collect()
}

/// The contract name for a schema name (`-`, `_` and spaces removed).
pub fn contract_name(name: &str) -> String {
    name.replace(['-', '_', ' '], "")
}

/// An action's event name: its ID with the first letter upper-cased.
pub fn event_name(action_id: &str) -> String {
    let mut c = action_id.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Whether an action is owner-only (`onlyOwner`).
pub fn is_privileged_action(action_id: &str) -> bool {
    matches!(
        action_id,
        "mint" | "tokenMint" | "vaultHarvest" | "createPoll" | "closePoll"
    )
}

/// Whether the schema is bitwrap's ZK vote template (`Vote:` version).
pub fn is_vote_schema(schema: &Schema) -> bool {
    schema.version.starts_with("Vote:")
}

/// Whether the schema has the vesting/epoch features.
pub fn has_time_based_features(schema: &Schema) -> bool {
    schema
        .states
        .iter()
        .any(|s| s.id.contains("vest") || s.typ.contains("VestingSchedule"))
}

/// The Solidity type for a parameter name.
pub fn infer_param_type(name: &str) -> &'static str {
    match name {
        "from" | "to" | "owner" | "spender" | "operator" | "receiver" | "beneficiary"
        | "caller" => "address",
        "approved" | "isApproved" | "revocable" => "bool",
        _ => "uint256",
    }
}

/// The Solidity type for a schema type: `map[k]v` → `mapping(k => v)`,
/// `int` (a token count) → `uint256`, empty → `uint256`.
pub fn to_solidity_type(typ: &str) -> String {
    if typ.is_empty() || typ == "uint256" || typ == "int" {
        return "uint256".into();
    }
    if let Some((k, v)) = split_map(typ) {
        return format!("mapping({k} => {})", to_solidity_type(v));
    }
    typ.into()
}

/// `map[k]v` → `(k, v)`; the key is everything up to the first `]`.
pub fn split_map(typ: &str) -> Option<(&str, &str)> {
    let rest = typ.strip_prefix("map[")?;
    let close = rest.find(']')?;
    let (k, v) = (&rest[..close], &rest[close + 1..]);
    if k.is_empty() || v.is_empty() {
        return None;
    }
    Some((k, v))
}

pub fn is_map_type(typ: &str) -> bool {
    typ.starts_with("map[")
}

/// The innermost value type of a (possibly nested) map type, or "".
pub fn map_value_type(typ: &str) -> &str {
    match split_map(typ) {
        Some((_, v)) if is_map_type(v) => map_value_type(v),
        Some((_, v)) => v,
        None => "",
    }
}

/// The map's key types, outermost first.
pub fn map_key_types(typ: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut t = typ;
    while let Some((k, v)) = split_map(t) {
        out.push(k);
        t = v;
    }
    out
}

/// bitwrap's `isLiteralValue`: `true`, `false` or all digits.
pub fn is_literal_value(v: &str) -> bool {
    v == "true" || v == "false" || (!v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

fn accessor(state: &str, keys: &[String]) -> String {
    let mut s = state.to_string();
    for k in keys {
        if k == "caller" {
            s.push_str("[msg.sender]");
        } else {
            s.push('[');
            s.push_str(k);
            s.push(']');
        }
    }
    s
}

fn translate_value(v: &str) -> &str {
    if v == "caller" {
        "msg.sender"
    } else {
        v
    }
}

const FUNCTION_ORDER: &[&str] = &[
    "from",
    "to",
    "owner",
    "spender",
    "operator",
    "receiver",
    "beneficiary",
    "id",
    "tokenId",
    "nullifier",
    "choice",
    "pollId",
    "commitment",
    "weight",
    "amount",
    "assets",
    "shares",
    "approved",
    "isApproved",
    "nftAmount",
    "claimAmount",
    "unvestedAmount",
    "yieldAmount",
    "total",
    "start",
    "cliff",
    "end",
    "revocable",
];

const EVENT_PARAM_ORDER: &[&str] = &[
    "caller",
    "from",
    "to",
    "owner",
    "spender",
    "operator",
    "receiver",
    "beneficiary",
    "id",
    "tokenId",
    "nullifier",
    "choice",
    "pollId",
    "commitment",
    "weight",
    "amount",
    "assets",
    "shares",
    "isApproved",
];

const EVENT_ARG_ORDER: &[&str] = &[
    "caller",
    "from",
    "to",
    "owner",
    "spender",
    "operator",
    "receiver",
    "beneficiary",
    "id",
    "tokenId",
    "nullifier",
    "choice",
    "pollId",
    "commitment",
    "weight",
    "amount",
    "assets",
    "shares",
    "approved",
    "isApproved",
    "nftAmount",
    "claimAmount",
    "unvestedAmount",
    "yieldAmount",
    "total",
];

/// Names in `order` first, then the rest sorted.
fn ordered<'a, V>(map: &'a BTreeMap<String, V>, order: &[&str]) -> Vec<(&'a str, &'a V)> {
    let mut out: Vec<(&str, &V)> = Vec::new();
    for name in order {
        if let Some((k, v)) = map.get_key_value(*name) {
            out.push((k, v));
        }
    }
    for (k, v) in map {
        if !order.contains(&k.as_str()) {
            out.push((k, v));
        }
    }
    out
}

/// The storage effect of one arc, as the generated function performs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArcOp {
    /// `state[keys] -= value`
    Sub {
        state: String,
        keys: Vec<String>,
        value: String,
    },
    /// `state[keys] += value`
    Add {
        state: String,
        keys: Vec<String>,
        value: String,
    },
    /// `state[keys] = value` (address/bool maps)
    Assign {
        state: String,
        keys: Vec<String>,
        value: String,
    },
    /// `delete state[keys]`
    Delete { state: String, keys: Vec<String> },
    /// `state[keys] = VestingSchedule(start, cliff, end, total, revocable, 0)`
    AssignSchedule { state: String, keys: Vec<String> },
}

impl ArcOp {
    fn render(&self) -> String {
        match self {
            ArcOp::Sub { state, keys, value } => format!("{} -= {};", accessor(state, keys), value),
            ArcOp::Add { state, keys, value } => format!("{} += {};", accessor(state, keys), value),
            ArcOp::Assign { state, keys, value } => {
                format!("{} = {};", accessor(state, keys), translate_value(value))
            }
            ArcOp::Delete { state, keys } => format!("delete {};", accessor(state, keys)),
            ArcOp::AssignSchedule { state, keys } => format!(
                "{} = VestingSchedule(start, cliff, end, total, revocable, 0);",
                accessor(state, keys)
            ),
        }
    }
}

/// Every arc effect of `action_id`, inputs first then outputs, in arc
/// order. A map input arc whose state and keys an output arc of the same
/// action writes is a read, and has no effect of its own.
///
/// An output arc with no value into an address mapping stores `to`, into a
/// bool mapping `isApproved` (bitwrap-io's argument names; see
/// [`default_entry_value`]). Both Go generators emit `= amount` for either,
/// which solc rejects.
pub fn arc_ops(schema: &Schema, action_id: &str) -> Result<(Vec<ArcOp>, Vec<ArcOp>), CodegenError> {
    let inputs = schema.input_arcs(action_id);
    let outputs = schema.output_arcs(action_id);
    let written: Vec<(&str, &[String])> = outputs
        .iter()
        .map(|a| (a.target.as_str(), a.keys.as_slice()))
        .collect();

    let default_value = |typ: &str, v: &str| -> String {
        if !v.is_empty() {
            v.to_string()
        } else if is_map_type(typ) {
            "amount".into()
        } else {
            "1".into()
        }
    };

    let mut ins = Vec::new();
    for arc in &inputs {
        let Some(state) = schema.state_by_id(&arc.source) else {
            continue;
        };
        let map = is_map_type(&state.typ);
        if map && written.contains(&(arc.source.as_str(), arc.keys.as_slice())) {
            continue;
        }
        let value = default_value(&state.typ, &arc.value);
        let (s, k) = (arc.source.clone(), arc.keys.clone());
        if map {
            let vt = map_value_type(&state.typ);
            if vt.contains("VestingSchedule") || vt == "address" || vt == "bool" {
                ins.push(ArcOp::Delete { state: s, keys: k });
            } else if vt.contains("uint256") {
                ins.push(ArcOp::Sub {
                    state: s,
                    keys: k,
                    value,
                });
            }
        } else {
            ins.push(ArcOp::Sub {
                state: s,
                keys: k,
                value,
            });
        }
    }

    let mut outs = Vec::new();
    for arc in &outputs {
        let Some(state) = schema.state_by_id(&arc.target) else {
            continue;
        };
        let mut value = default_value(&state.typ, &arc.value);
        let (s, k) = (arc.target.clone(), arc.keys.clone());
        if is_map_type(&state.typ) {
            let vt = map_value_type(&state.typ);
            if arc.value.is_empty() {
                if let Some(d) = default_entry_value(vt) {
                    value = d.into();
                }
            }
            if vt == "bool" || vt == "address" {
                outs.push(ArcOp::Assign {
                    state: s,
                    keys: k,
                    value,
                });
            } else if vt.contains("VestingSchedule") {
                outs.push(ArcOp::AssignSchedule { state: s, keys: k });
            } else if vt.contains("uint256") {
                outs.push(ArcOp::Add {
                    state: s,
                    keys: k,
                    value,
                });
            }
        } else {
            outs.push(ArcOp::Add {
                state: s,
                keys: k,
                value,
            });
        }
    }
    Ok((ins, outs))
}

/// The argument a value-less output arc stores into an address (`to`) or
/// bool (`isApproved`) mapping. Agreed with the sibling backends
/// (pflow-solana, pflow-cosmwasm) so the same schema means the same thing
/// on every chain.
pub fn default_entry_value(value_type: &str) -> Option<&'static str> {
    match value_type {
        "address" => Some("to"),
        "bool" => Some("isApproved"),
        _ => None,
    }
}

/// Whether `word` occurs in `code` delimited by non-identifier bytes.
fn contains_word(code: &str, word: &str) -> bool {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = code.as_bytes();
    let mut from = 0;
    while let Some(off) = code[from..].find(word) {
        let pos = from + off;
        let end = pos + word.len();
        let before_ok = pos == 0 || !is_word(bytes[pos - 1]);
        let after_ok = end >= bytes.len() || !is_word(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        from = pos + 1;
    }
    false
}

struct Generator<'a> {
    schema: &'a Schema,
    opts: Options,
}

impl Generator<'_> {
    fn vote(&self) -> bool {
        is_vote_schema(self.schema)
    }

    fn time_based(&self) -> bool {
        has_time_based_features(self.schema)
    }

    fn is_state(&self, name: &str) -> bool {
        self.schema.states.iter().any(|s| s.id == name)
    }

    fn generate(&self) -> Result<String, CodegenError> {
        let s = self.schema;
        let mut b = String::new();
        b.push_str("// SPDX-License-Identifier: MIT\n");
        b.push_str("pragma solidity ^0.8.20;\n\n");
        if self.vote() {
            b.push_str(
                "/// @notice Interface for Groth16 proof verification (auto-generated by gnark)\n",
            );
            b.push_str("interface IVerifier {\n");
            b.push_str("    function verifyProof(\n");
            b.push_str("        uint256[2] calldata _pA,\n");
            b.push_str("        uint256[2][2] calldata _pB,\n");
            b.push_str("        uint256[2] calldata _pC,\n");
            b.push_str("        uint256[5] calldata _pubSignals\n");
            b.push_str("    ) external view returns (bool);\n");
            b.push_str("}\n\n");
        }
        b.push_str(&format!("/// @title {}\n", s.name));
        b.push_str(&format!(
            "/// @notice Generated from arcnet schema (version {})\n",
            s.version
        ));
        b.push_str("/// @dev This contract was auto-generated from a Petri net model\n");
        b.push_str("/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.\n\n");
        b.push_str(&format!("contract {} {{\n", contract_name(&s.name)));
        b.push_str(&self.structs());
        b.push_str(&self.access_control());
        b.push_str(&self.state_variables());
        b.push_str(&self.events());
        b.push_str(&self.constructor());
        for action in &s.actions {
            if self.vote() && action.id == "castVote" {
                b.push_str(&self.vote_cast_function());
                continue;
            }
            b.push_str(&self.function(action)?);
        }
        b.push_str(&self.epoch_functions());
        b.push_str(&self.view_functions());
        b.push_str(&self.admin_functions());
        b.push_str("}\n");
        Ok(b)
    }

    fn structs(&self) -> String {
        if self
            .schema
            .states
            .iter()
            .any(|s| s.typ.contains("VestingSchedule"))
        {
            concat!(
                "    struct VestingSchedule {\n",
                "        uint256 start;\n",
                "        uint256 cliff;\n",
                "        uint256 end;\n",
                "        uint256 total;\n",
                "        bool revocable;\n",
                "        uint256 revokedAt;\n",
                "    }\n\n",
            )
            .into()
        } else {
            String::new()
        }
    }

    fn access_control(&self) -> String {
        concat!(
            "    // ============ Access Control ============\n",
            "    // Basic ownership model. For production, consider OpenZeppelin's Ownable or AccessControl.\n\n",
            "    address public contractOwner;\n\n",
            "    error Unauthorized();\n",
            "    error ZeroAddress();\n\n",
            "    modifier onlyOwner() {\n",
            "        if (msg.sender != contractOwner) revert Unauthorized();\n",
            "        _;\n",
            "    }\n\n",
            "    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);\n\n",
        )
        .into()
    }

    fn state_variables(&self) -> String {
        let mut b = String::from("    // ============ State Variables ============\n\n");
        b.push_str("    uint256 public currentEpoch;\n");
        b.push_str("    uint256 internal eventSequence;\n");
        if self.vote() {
            b.push_str("\n    // ZK Voter Registry and Verifier\n");
            b.push_str("    uint256 public voterRegistryRoot;\n");
            b.push_str("    uint256 public maxChoices;\n");
            b.push_str("    IVerifier public verifier;\n");
            b.push_str("    mapping(uint256 => uint256) public voteCommitments; // nullifier => blinded vote commitment\n");
        }
        for st in &self.schema.states {
            let vis = if st.exported { "public" } else { "internal" };
            let init = match &st.initial {
                Some(v) if !is_map_type(&st.typ) => initializer(v),
                _ => String::new(),
            };
            b.push_str(&format!(
                "    {} {} {}{};\n",
                to_solidity_type(&st.typ),
                vis,
                st.id,
                init
            ));
        }
        b.push('\n');
        b
    }

    fn events(&self) -> String {
        let mut b = String::from("    // ============ Events ============\n\n");
        for action in &self.schema.actions {
            if self.vote() && action.id == "castVote" {
                b.push_str("    event CastVote(uint256 epoch, uint256 seq, uint256 indexed nullifier, uint256 voteCommitment);\n");
                continue;
            }
            let mut params = String::from("uint256 epoch, uint256 seq");
            for p in self.event_params(action) {
                params.push_str(", ");
                params.push_str(&p.typ);
                if p.indexed {
                    params.push_str(" indexed");
                }
                params.push(' ');
                params.push_str(&p.name);
            }
            b.push_str(&format!(
                "    event {}({});\n",
                event_name(&action.id),
                params
            ));
        }
        b.push('\n');
        b
    }

    fn constructor(&self) -> String {
        let mut b = String::from("    // ============ Constructor ============\n\n");
        if self.vote() {
            b.push_str("    constructor(uint256 _voterRegistryRoot, uint256 _maxChoices, address _verifier) {\n");
            b.push_str("        contractOwner = msg.sender;\n");
            b.push_str("        voterRegistryRoot = _voterRegistryRoot;\n");
            b.push_str("        maxChoices = _maxChoices;\n");
            b.push_str("        verifier = IVerifier(_verifier);\n");
        } else {
            b.push_str("    constructor() {\n");
            b.push_str("        contractOwner = msg.sender;\n");
        }
        b.push_str("        emit OwnershipTransferred(address(0), msg.sender);\n");
        b.push_str("    }\n\n");
        b
    }

    fn vote_cast_function(&self) -> String {
        concat!(
            "    // ============ castVote (ZK-verified, secret ballot) ============\n\n",
            "    /// @notice Cast a vote with a Groth16 ZK proof of eligibility\n",
            "    /// @dev The vote choice is hidden inside _voteCommitment = mimcHash(voterSecret, choice)\n",
            "    /// @dev Tallying requires voters to reveal their choice after the poll closes\n",
            "    /// @param _pA Proof point A\n",
            "    /// @param _pB Proof point B\n",
            "    /// @param _pC Proof point C\n",
            "    /// @param _nullifier The voter's unique nullifier (prevents double voting)\n",
            "    /// @param _voteCommitment Blinded vote commitment (hides the actual choice)\n",
            "    /// @param _pollId The poll identifier (must match this contract's poll)\n",
            "    function castVote(\n",
            "        uint256[2] calldata _pA,\n",
            "        uint256[2][2] calldata _pB,\n",
            "        uint256[2] calldata _pC,\n",
            "        uint256 _nullifier,\n",
            "        uint256 _voteCommitment,\n",
            "        uint256 _pollId\n",
            "    ) external {\n",
            "        require(pollConfig == 1, \"poll not active\");\n",
            "        require(!nullifiers[_nullifier], \"already voted\");\n",
            "\n",
            "        // Verify ZK proof: public inputs are [pollId, voterRegistryRoot, nullifier, voteCommitment, maxChoices]\n",
            "        uint256[5] memory pubSignals;\n",
            "        pubSignals[0] = _pollId;\n",
            "        pubSignals[1] = voterRegistryRoot;\n",
            "        pubSignals[2] = _nullifier;\n",
            "        pubSignals[3] = _voteCommitment;\n",
            "        pubSignals[4] = maxChoices;\n",
            "        require(\n",
            "            verifier.verifyProof(_pA, _pB, _pC, pubSignals),\n",
            "            \"invalid ZK proof\"\n",
            "        );\n",
            "\n",
            "        // Record vote — choice is hidden in commitment, revealed later\n",
            "        nullifiers[_nullifier] = true;\n",
            "        voteCommitments[_nullifier] = _voteCommitment;\n",
            "\n",
            "        emit CastVote(currentEpoch, eventSequence++, _nullifier, _voteCommitment);\n",
            "    }\n\n",
        )
        .into()
    }

    fn function(&self, action: &Action) -> Result<String, CodegenError> {
        let (ins, outs) = arc_ops(self.schema, &action.id)?;
        let params = self.function_params(action, &ins, &outs);
        let modifier = if is_privileged_action(&action.id) {
            " onlyOwner"
        } else {
            ""
        };
        let mut b = format!("    // ============ {} ============\n\n", action.id);
        let plist: Vec<String> = params
            .iter()
            .map(|p| format!("{} {}", p.typ, p.name))
            .collect();
        b.push_str(&format!(
            "    function {}({}) external{} {{\n",
            action.id,
            plist.join(", "),
            modifier
        ));
        let requires = GuardTranslator::new()
            .translate_guard(&action.guard)
            .map_err(|source| CodegenError::Guard {
                action: action.id.clone(),
                source,
            })?;
        for r in &requires {
            b.push_str(&format!("        {r}\n"));
        }
        if !requires.is_empty() {
            b.push('\n');
        }
        b.push_str(&self.epoch_guards(&action.id));
        for op in ins.iter().chain(outs.iter()) {
            b.push_str(&format!("        {}\n", op.render()));
        }
        if self.vote() {
            match action.id.as_str() {
                "createPoll" => b.push_str("        pollConfig = 1;\n"),
                "closePoll" => b.push_str("        pollConfig = 2;\n"),
                _ => {}
            }
        }
        let mut args = String::from("currentEpoch, eventSequence++");
        for a in self.event_args(action) {
            args.push_str(", ");
            args.push_str(if a == "caller" { "msg.sender" } else { &a });
        }
        b.push_str(&format!(
            "\n        emit {}({});\n",
            event_name(&action.id),
            args
        ));
        b.push_str("    }\n\n");
        Ok(b)
    }

    fn epoch_guards(&self, action_id: &str) -> String {
        if !self.time_based() {
            return String::new();
        }
        match action_id {
            "vestClaim" => "        require(claimAmount <= claimableAmount(tokenId), \"exceeds claimable\");\n\n".into(),
            "vestRevoke" => "        require(vestSchedules[tokenId].revocable, \"not revocable\");\n\n".into(),
            _ => String::new(),
        }
    }

    /// go-pflow's `collectFunctionParams` + `extractBodyParams`.
    fn function_params(&self, action: &Action, ins: &[ArcOp], outs: &[ArcOp]) -> Vec<Param> {
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        let arcs: Vec<&Arc> = self
            .schema
            .input_arcs(&action.id)
            .into_iter()
            .chain(self.schema.output_arcs(&action.id))
            .collect();
        for arc in arcs {
            for k in &arc.keys {
                params.insert(k.clone(), infer_param_type(k).into());
            }
            if !arc.value.is_empty() && !is_literal_value(&arc.value) {
                params.insert(arc.value.clone(), infer_param_type(&arc.value).into());
            }
        }
        // A guard that does not parse contributes no parameters here; the
        // function body reports it as an error.
        if let Ok(gp) = GuardTranslator::new().extract_parameters(&action.guard) {
            for (k, v) in gp {
                params.entry(k).or_insert(v);
            }
        }
        for arc in self.schema.output_arcs(&action.id) {
            if !arc.value.is_empty() {
                continue;
            }
            let Some(st) = self.schema.state_by_id(&arc.target) else {
                continue;
            };
            if let Some(d) =
                default_entry_value(map_value_type(&st.typ)).filter(|_| is_map_type(&st.typ))
            {
                params
                    .entry(d.to_string())
                    .or_insert_with(|| infer_param_type(d).into());
            }
        }
        params.remove("caller");
        for st in &self.schema.states {
            params.remove(&st.id);
        }
        let code: Vec<String> = ins.iter().chain(outs).map(ArcOp::render).collect();
        let code = code.join(" ");
        for (name, typ) in BODY_PARAMS {
            if contains_word(&code, name) {
                params
                    .entry(name.to_string())
                    .or_insert_with(|| typ.to_string());
            }
        }
        ordered(&params, FUNCTION_ORDER)
            .into_iter()
            .map(|(n, t)| Param {
                name: n.into(),
                typ: t.clone(),
            })
            .collect()
    }

    /// bitwrap's `inferValueType`: the arc value's type from the state it
    /// *targets* (an input arc's target is the action, so it falls back to
    /// the name, as in Go).
    fn value_type(&self, arc: &Arc) -> String {
        let id = if arc.target.is_empty() {
            &arc.source
        } else {
            &arc.target
        };
        let Some(st) = self.schema.state_by_id(id) else {
            return infer_param_type(&arc.value).into();
        };
        if is_map_type(&st.typ) {
            let vt = map_value_type(&st.typ);
            return match vt {
                "address" | "bool" | "uint256" => vt.into(),
                v if v.contains("VestingSchedule") => "VestingSchedule memory".into(),
                _ => "uint256".into(),
            };
        }
        infer_param_type(&arc.value).into()
    }

    fn event_params(&self, action: &Action) -> Vec<EventParam> {
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        for arc in self
            .schema
            .input_arcs(&action.id)
            .into_iter()
            .chain(self.schema.output_arcs(&action.id))
        {
            for k in &arc.keys {
                params.insert(k.clone(), infer_param_type(k).into());
            }
            if !arc.value.is_empty() && !is_literal_value(&arc.value) {
                params.insert(arc.value.clone(), self.value_type(arc));
            }
        }
        params.retain(|name, typ| {
            !self.is_state(name) && !typ.contains("VestingSchedule") && !typ.contains("memory")
        });
        ordered(&params, EVENT_PARAM_ORDER)
            .into_iter()
            .map(|(n, t)| EventParam {
                name: n.into(),
                typ: t.clone(),
                indexed: matches!(n, "from" | "to" | "owner" | "caller" | "nullifier"),
            })
            .collect()
    }

    fn event_args(&self, action: &Action) -> Vec<String> {
        let mut params: BTreeMap<String, ()> = BTreeMap::new();
        for arc in self
            .schema
            .input_arcs(&action.id)
            .into_iter()
            .chain(self.schema.output_arcs(&action.id))
        {
            for k in &arc.keys {
                params.insert(k.clone(), ());
            }
            if !arc.value.is_empty()
                && !is_literal_value(&arc.value)
                && self.value_type(arc) != "VestingSchedule memory"
            {
                params.insert(arc.value.clone(), ());
            }
        }
        params.retain(|n, _| !self.is_state(n));
        ordered(&params, EVENT_ARG_ORDER)
            .into_iter()
            .map(|(n, _)| n.to_string())
            .collect()
    }

    fn function_abi(&self, action: &Action) -> Result<FunctionAbi, CodegenError> {
        if self.vote() && action.id == "castVote" {
            return Ok(FunctionAbi {
                action: action.id.clone(),
                name: "castVote".into(),
                params: Vec::new(),
                privileged: false,
                event: "CastVote".into(),
                event_params: Vec::new(),
                event_args: Vec::new(),
                special: true,
            });
        }
        let (ins, outs) = arc_ops(self.schema, &action.id)?;
        Ok(FunctionAbi {
            action: action.id.clone(),
            name: action.id.clone(),
            params: self.function_params(action, &ins, &outs),
            privileged: is_privileged_action(&action.id),
            event: event_name(&action.id),
            event_params: self.event_params(action),
            event_args: self.event_args(action),
            special: false,
        })
    }

    fn epoch_functions(&self) -> String {
        if !self.time_based() {
            return String::new();
        }
        let mut schedules = "vestSchedules";
        let mut claimed = "vestClaimed";
        for st in &self.schema.states {
            if st.typ.contains("VestingSchedule") {
                schedules = &st.id;
            }
            if st.id == "claimed" || st.id == "vestClaimed" {
                claimed = &st.id;
            }
        }
        let mut b = String::from("    // ============ Epoch Functions ============\n\n");
        b.push_str("    /// @notice Advance the epoch counter (admin only)\n");
        b.push_str("    function advanceEpoch(uint256 epochs) external onlyOwner {\n");
        b.push_str("        currentEpoch += epochs;\n");
        b.push_str("        eventSequence = 0;\n");
        b.push_str("    }\n\n");
        b.push_str("    function vestedAmount(uint256 tokenId) public view returns (uint256) {\n");
        b.push_str(&format!(
            "        VestingSchedule storage s = {schedules}[tokenId];\n"
        ));
        b.push_str("        if (currentEpoch < s.cliff) {\n");
        b.push_str("            return 0;\n");
        b.push_str("        }\n");
        b.push_str("        if (currentEpoch >= s.end) {\n");
        b.push_str("            return s.total;\n");
        b.push_str("        }\n");
        b.push_str("        // Linear vesting between cliff and end\n");
        b.push_str("        uint256 elapsed = currentEpoch - s.start;\n");
        b.push_str("        uint256 duration = s.end - s.start;\n");
        b.push_str("        return (s.total * elapsed) / duration;\n");
        b.push_str("    }\n\n");
        b.push_str(
            "    function claimableAmount(uint256 tokenId) public view returns (uint256) {\n",
        );
        b.push_str("        uint256 vested = vestedAmount(tokenId);\n");
        b.push_str(&format!(
            "        uint256 alreadyClaimed = {claimed}[tokenId];\n"
        ));
        b.push_str("        if (vested <= alreadyClaimed) {\n");
        b.push_str("            return 0;\n");
        b.push_str("        }\n");
        b.push_str("        return vested - alreadyClaimed;\n");
        b.push_str("    }\n\n");
        b
    }

    fn view_functions(&self) -> String {
        let mut b = String::from("    // ============ View Functions ============\n\n");
        let getter = |b: &mut String, f: &str, v: &str| {
            b.push_str(&format!(
                "    function {f}() external view returns (uint256) {{\n"
            ));
            b.push_str(&format!("        return {v};\n"));
            b.push_str("    }\n\n");
        };
        for st in &self.schema.states {
            if !st.exported {
                match st.id.as_str() {
                    "totalSupply" => getter(&mut b, "getTotalSupply", "totalSupply"),
                    "vaultTotalAssets" => getter(&mut b, "getVaultTotalAssets", "vaultTotalAssets"),
                    "vaultTotalShares" => getter(&mut b, "getVaultTotalShares", "vaultTotalShares"),
                    "vestTotalLocked" => getter(&mut b, "getVestTotalLocked", "vestTotalLocked"),
                    _ => {}
                }
                continue;
            }
            match st.id.as_str() {
                "balances" if st.typ.starts_with("map[uint256]map[address]") => {
                    b.push_str("    function balanceOf(address account, uint256 id) external view returns (uint256) {\n");
                    b.push_str("        return balances[id][account];\n");
                    b.push_str("    }\n\n");
                }
                "balances" => {
                    b.push_str("    function balanceOf(address account) external view returns (uint256) {\n");
                    b.push_str("        return balances[account];\n");
                    b.push_str("    }\n\n");
                }
                "allowances" => {
                    b.push_str("    function allowance(address owner, address spender) external view returns (uint256) {\n");
                    b.push_str("        return allowances[owner][spender];\n");
                    b.push_str("    }\n\n");
                }
                "tokenBalances" => {
                    b.push_str("    function balanceOf(address account, uint256 id) external view returns (uint256) {\n");
                    b.push_str("        return tokenBalances[id][account];\n");
                    b.push_str("    }\n\n");
                }
                "operators" => {
                    b.push_str("    function isApprovedForAll(address owner, address operator) external view returns (bool) {\n");
                    b.push_str("        return operators[owner][operator];\n");
                    b.push_str("    }\n\n");
                }
                _ => {}
            }
        }
        if self.schema.version.starts_with("ERC-04626:") {
            b.push_str(
                "    /// @notice Maximum amount of assets that can be withdrawn by the owner\n",
            );
            b.push_str("    function maxWithdraw(address owner) public view returns (uint256) {\n");
            b.push_str("        if (totalShares == 0) return 0;\n");
            b.push_str("        return (balances[owner] * totalAssets) / totalShares;\n");
            b.push_str("    }\n\n");
            b.push_str(
                "    /// @notice Maximum amount of shares that can be redeemed by the owner\n",
            );
            b.push_str("    function maxRedeem(address owner) public view returns (uint256) {\n");
            b.push_str("        return balances[owner];\n");
            b.push_str("    }\n\n");
        }
        if self.vote() {
            b.push_str(
                "    function isNullifierUsed(uint256 nullifier) external view returns (bool) {\n",
            );
            b.push_str("        return nullifiers[nullifier];\n");
            b.push_str("    }\n\n");
            b.push_str("    function getTally(uint256 choice) external view returns (uint256) {\n");
            b.push_str("        return tallies[choice];\n");
            b.push_str("    }\n\n");
            b.push_str("    function getPollStatus() external view returns (uint256) {\n");
            b.push_str("        return pollConfig;\n");
            b.push_str("    }\n\n");
        }
        b
    }

    fn admin_functions(&self) -> String {
        let mut b = String::from(concat!(
            "    // ============ Admin Functions ============\n\n",
            "    /// @notice Transfer ownership to a new address\n",
            "    /// @param newOwner The address to transfer ownership to\n",
            "    function transferOwnership(address newOwner) external onlyOwner {\n",
            "        if (newOwner == address(0)) revert ZeroAddress();\n",
            "        emit OwnershipTransferred(contractOwner, newOwner);\n",
            "        contractOwner = newOwner;\n",
            "    }\n\n",
            "    /// @notice Renounce ownership (BE CAREFUL - this is irreversible)\n",
            "    function renounceOwnership() external onlyOwner {\n",
            "        emit OwnershipTransferred(contractOwner, address(0));\n",
            "        contractOwner = address(0);\n",
            "    }\n\n",
        ));
        if self.opts.test_helpers {
            b.push_str(concat!(
                "    // ============ Testing Helpers ============\n",
                "    // WARNING: Remove these before deploying to mainnet.\n\n",
                "    address internal originalOwner;\n",
                "    address internal previousOwner;\n\n",
                "    /// @notice Allows any caller to become the contract owner (TESTING ONLY)\n",
                "    function unsafeBecomeOwner() external {\n",
                "        if (originalOwner == address(0)) {\n",
                "            originalOwner = contractOwner;\n",
                "        }\n",
                "        previousOwner = contractOwner;\n",
                "        emit OwnershipTransferred(contractOwner, msg.sender);\n",
                "        contractOwner = msg.sender;\n",
                "    }\n\n",
                "    function unsafeRestoreOwner() external {\n",
                "        emit OwnershipTransferred(contractOwner, previousOwner);\n",
                "        contractOwner = previousOwner;\n",
                "    }\n\n",
                "    function unsafeRestoreOriginalOwner() external {\n",
                "        emit OwnershipTransferred(contractOwner, originalOwner);\n",
                "        contractOwner = originalOwner;\n",
                "    }\n\n",
            ));
        }
        b
    }
}

/// Parameters the body may use without an arc or guard declaring them
/// (go-pflow's `extractBodyParams` table).
const BODY_PARAMS: &[(&str, &str)] = &[
    ("amount", "uint256"),
    ("start", "uint256"),
    ("cliff", "uint256"),
    ("end", "uint256"),
    ("total", "uint256"),
    ("revocable", "bool"),
    ("assets", "uint256"),
    ("shares", "uint256"),
    ("nftAmount", "uint256"),
    ("claimAmount", "uint256"),
    ("unvestedAmount", "uint256"),
    ("yieldAmount", "uint256"),
];

/// bitwrap's state initializer: a non-zero number, as an integer.
fn initializer(v: &serde_json::Value) -> String {
    if let Some(i) = v.as_i64() {
        if i != 0 {
            return format!(" = {i}");
        }
    } else if let Some(f) = v.as_f64() {
        if f != 0.0 {
            return format!(" = {}", f as i64);
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    // go-pflow codegen_test.go TestTypeConversion.
    #[test]
    fn go_pflow_test_type_conversion() {
        for (from, to) in [
            ("uint256", "uint256"),
            ("map[address]uint256", "mapping(address => uint256)"),
            (
                "map[address]map[address]uint256",
                "mapping(address => mapping(address => uint256))",
            ),
            ("map[uint256]address", "mapping(uint256 => address)"),
            (
                "map[address]map[address]bool",
                "mapping(address => mapping(address => bool))",
            ),
            (
                "map[uint256]map[address]uint256",
                "mapping(uint256 => mapping(address => uint256))",
            ),
        ] {
            assert_eq!(to_solidity_type(from), to, "{from}");
        }
        assert_eq!(to_solidity_type("int"), "uint256");
        assert_eq!(map_value_type("map[uint256]map[address]bool"), "bool");
        assert_eq!(
            map_key_types("map[uint256]map[address]bool"),
            ["uint256", "address"]
        );
    }

    #[test]
    fn whole_words_only() {
        assert!(contains_word("balances[to] += amount;", "amount"));
        assert!(!contains_word("x += amounts;", "amount"));
        assert!(!contains_word("sender", "end"));
        assert!(contains_word("a end", "end"));
    }

    #[test]
    fn names() {
        assert_eq!(contract_name("my-token_v 2"), "mytokenv2");
        assert_eq!(event_name("transferFrom"), "TransferFrom");
        assert!(is_literal_value("1") && is_literal_value("true") && !is_literal_value("amount"));
    }
}
