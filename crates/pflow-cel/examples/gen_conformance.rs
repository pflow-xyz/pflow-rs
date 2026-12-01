//! Writes `testdata/conformance.json`, the language-neutral conformance
//! vectors pflow-cel, go-pflow's `cel` package and
//! `pflow_tokenmodel::Runtime` are all held to:
//!
//! ```text
//! cargo run --release -p pflow-cel --example gen_conformance > crates/pflow-cel/testdata/conformance.json
//! ```
//!
//! Version 5 (version 4 plus E7): for every transition with a callback
//! binding, refusals where the receiver's clause and another clause, or
//! the effect, both fail ([`hook_vectors`]); the expected error is the
//! net's, the first failing clause in guard order, the guard before the
//! effect. And a binding turned against a transition (a flipped clock)
//! has its view bindings computed again, as everywhere else since v3: two
//! version 4 vectors move (`ERC5725/revoke/now-1000000000000`,
//! `Combined/vestRevoke/now-1000000000000`, `vestedAmount` at the flipped
//! time); the other 598 are unchanged.
//!
//! Version 4 (version 3, each refusal's `error`, plus standards v2.2):
//! a callback's receiver is never the caller (B7), every clause with a
//! custom error has a refusal that fails there first unless
//! [`UNREACHED_CLAUSES`] says why none can (E6), and each vector some
//! backend cannot send as a contract call carries `not_a_call`, its
//! classes from [`NOT_A_CALL`] (B9). Two kinds of vectors:
//!
//! - the hand-written ones (`firings()`, kept from version 1): every verdict
//!   and every output marking is written by hand, from the arcs and guards
//!   of the net it names, not computed by the implementation under test;
//! - the canonical standards' (`pflow/*`, from `standards::all()`):
//!   generated from seeded walks ([`standards_vectors`]), each with the
//!   expectation the native evaluator computes, and the generator stops if
//!   pflow-cel's CEL disagrees. Per standard: a valid firing of every
//!   transition; for an access-guarded one, the same transaction from a
//!   stranger, the admin and the minter; for one with declared bindings,
//!   each missing and each bool or clock binding turned against it; one
//!   refusal of each kind the walks met; one refusal per clause with a
//!   custom error, failing first there; for a transition with a receiver
//!   hook, the hook refusing together with each other clause and with the
//!   effect; one tampered output. Plus
//!   hand-built int64 boundary vectors.
//!
//! `guards` (the CEL text of every guard and access conjunct, which go-pflow
//! must reproduce byte for byte) and `initial_markings` are produced by
//! this crate and reviewed.
//!
//! After regenerating, copy the file byte for byte to go-pflow's
//! `cel/testdata/conformance.json` and update the pinned sha256 in both
//! repos (`tests/conformance.rs` here, `cel/conformance_test.go` there).

use std::collections::{BTreeMap, BTreeSet};

use pflow_cel::{action_access_cel, action_guard_cel, initial_marking, Bindings, Marking, Net};
use pflow_tokenmodel::firing::{self, value};
use pflow_tokenmodel::invariants;
use pflow_tokenmodel::standards::bounded::{self, Bounds};
use pflow_tokenmodel::standards::enumerate::Domain;
use pflow_tokenmodel::guard::Node;
use pflow_tokenmodel::schema::{Action, BindingSource};
use pflow_tokenmodel::standards::{self, reference, walk, Standard};
use pflow_tokenmodel::{acl, erc, Schema};
use serde_json::{json, Map, Value};

const A: &str = "0x00000000000000000000000000000000000000a1";
const B: &str = "0x00000000000000000000000000000000000000b0";
const C: &str = "0x00000000000000000000000000000000000000c3";
const Z: &str = "0x0000000000000000000000000000000000000000";

/// A small token net: weights, a read arc, an inhibitor and capacities.
fn gate() -> Net {
    let schema: Schema = serde_json::from_value(json!({
        "name": "Gate",
        "states": [
            {"id": "ready", "kind": "token", "initial": 2, "type": "int", "capacity": 3},
            {"id": "done", "kind": "token", "type": "int", "capacity": 3},
            {"id": "lock", "kind": "token", "type": "int"},
            {"id": "permit", "kind": "token", "initial": 2, "type": "int"}
        ],
        "actions": [{"id": "step"}, {"id": "pair"}, {"id": "cycle"}, {"id": "refill"}],
        "arcs": [
            {"source": "ready", "target": "step"},
            {"source": "step", "target": "done"},
            {"source": "lock", "target": "step", "type": "inhibitor"},
            {"source": "permit", "target": "step", "weight": 2, "type": "read"},
            {"source": "ready", "target": "pair", "weight": 2},
            {"source": "pair", "target": "done", "weight": 2},
            {"source": "ready", "target": "cycle"},
            {"source": "cycle", "target": "ready"},
            {"source": "refill", "target": "ready"}
        ]
    }))
    .unwrap();
    Net::new(schema)
}

/// A data net whose guards exercise arithmetic, comparison, strings, bools,
/// `len`, unary operators and the guards CEL cannot express.
fn shop() -> Net {
    let schema: Schema = serde_json::from_value(json!({
        "name": "Shop",
        "states": [
            {"id": "price", "type": "uint256", "initial": 3},
            {"id": "fee", "type": "uint256", "initial": 2},
            {"id": "stock", "type": "uint256", "initial": 10},
            {"id": "budget", "type": "map[address]uint256"},
            {"id": "spent", "type": "map[address]uint256"},
            {"id": "tags", "type": "map[string]bool"},
            {"id": "ledger", "type": "int256"}
        ],
        "actions": [
            {"id": "buy", "guard": "cost == qty * price + fee && cost <= budget[buyer] && qty > 0"},
            {"id": "split", "guard": "parts > 0 && total / parts * parts == total && total % parts == 0"},
            {"id": "ratio", "guard": "total / parts >= 2"},
            {"id": "tag", "guard": "!tags[name] && len(name) > 0 && name != 'admin'"},
            {"id": "adjust", "guard": "-delta <= 100 && ledger + delta >= -100"},
            {"id": "deposit"},
            {"id": "withdraw"},
            {"id": "discount", "guard": "rate > 0.5"},
            {"id": "keyword", "guard": "var > 0"},
            {"id": "quote", "guard": "note == \"say \\\"hi\\\"\\n\""}
        ],
        "arcs": [
            {"source": "budget", "target": "buy", "keys": ["buyer"], "value": "cost"},
            {"source": "buy", "target": "spent", "keys": ["buyer"], "value": "cost"},
            {"source": "stock", "target": "buy", "value": "qty"},
            {"source": "tag", "target": "tags", "keys": ["name"], "value": "flag"},
            {"source": "adjust", "target": "ledger", "value": "delta"},
            {"source": "deposit", "target": "stock"},
            {"source": "stock", "target": "withdraw"}
        ]
    }))
    .unwrap();
    Net::new(schema)
}

fn nets() -> Vec<(String, Net)> {
    let mut out: Vec<(String, Net)> = erc::all()
        .into_iter()
        .map(|(origin, name, s)| (format!("{origin}/{name}"), Net::new(s)))
        .collect();
    out.push(("pflow-cel/Gate".into(), gate()));
    out.push(("pflow-cel/Shop".into(), shop()));
    out
}

struct Firing {
    name: &'static str,
    note: &'static str,
    net: &'static str,
    transition: &'static str,
    bindings: Value,
    marking_in: Value,
    marking_out: Value,
    /// `None` for a valid firing, else `(violation, at)`.
    expect: Option<(&'static str, &'static str)>,
}

#[allow(clippy::too_many_arguments)]
fn f(
    name: &'static str,
    note: &'static str,
    net: &'static str,
    transition: &'static str,
    bindings: Value,
    marking_in: Value,
    marking_out: Value,
    expect: Option<(&'static str, &'static str)>,
) -> Firing {
    Firing {
        name,
        note,
        net,
        transition,
        bindings,
        marking_in,
        marking_out,
        expect,
    }
}

fn firings() -> Vec<Firing> {
    const E20: &str = "go-pflow/ERC20Token";
    const E721: &str = "bitwrap/ERC721";
    const G721: &str = "go-pflow/ERC721Token";
    const E1155: &str = "go-pflow/ERC1155Token";
    const POLL: &str = "bitwrap/ZKPoll";
    const VEST: &str = "bitwrap/ERC5725";
    const VAULT: &str = "bitwrap/ERC4626";
    const GATE: &str = "pflow-cel/Gate";
    const SHOP: &str = "pflow-cel/Shop";
    let held = json!({"totalSupply": 100, "balances": {A: 60, B: 40}});
    vec![
        // ---- ERC-20 (go-pflow examples/erc) ----
        f("erc20-transfer", "the worked example: 25 from A to B", E20, "transfer",
          json!({"from": A, "to": B, "amount": 25}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: 35, B: 65}}), None),
        f("erc20-transfer-tampered-recipient", "B is credited one token more than A is debited", E20, "transfer",
          json!({"from": A, "to": B, "amount": 25}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: 35, B: 66}}), Some(("marking_mismatch", "balances"))),
        f("erc20-transfer-tampered-supply", "the right balances, and a token minted from nothing", E20, "transfer",
          json!({"from": A, "to": B, "amount": 25}), held.clone(),
          json!({"totalSupply": 101, "balances": {A: 35, B: 65}}), Some(("marking_mismatch", "totalSupply"))),
        f("erc20-transfer-unchanged", "the proposal claims nothing moved", E20, "transfer",
          json!({"from": A, "to": B, "amount": 25}), held.clone(), held.clone(),
          Some(("marking_mismatch", "balances"))),
        f("erc20-transfer-overdraft", "61 from a balance of 60", E20, "transfer",
          json!({"from": A, "to": B, "amount": 61}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: -1, B: 101}}), Some(("guard_false", "transfer"))),
        f("erc20-transfer-to-zero", "to the zero address", E20, "transfer",
          json!({"from": A, "to": Z, "amount": 5}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: 55, B: 40}}), Some(("guard_false", "transfer"))),
        f("erc20-transfer-whole-balance", "A's entry goes to zero and is omitted", E20, "transfer",
          json!({"from": A, "to": B, "amount": 60}), held.clone(),
          json!({"totalSupply": 100, "balances": {B: 100}}), None),
        f("erc20-transfer-explicit-zero", "the same output, writing A's zero out", E20, "transfer",
          json!({"from": A, "to": B, "amount": 60}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: 0, B: 100}}), None),
        f("erc20-transfer-by-stranger", "the model as written has no caller == from guard: C moves A's tokens", E20, "transfer",
          json!({"from": A, "to": C, "amount": 10, "caller": C}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: 50, B: 40, C: 10}}), None),
        f("erc20-transfer-zero-from-absent", "an address with no entry reads as 0, and 0 >= 0", E20, "transfer",
          json!({"from": C, "to": B, "amount": 0}), held.clone(), held.clone(), None),
        f("erc20-transfer-negative-amount", "the guard holds (60 >= -5); an unsigned amount cannot be negative", E20, "transfer",
          json!({"from": A, "to": B, "amount": -5}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: 65, B: 35}}), Some(("malformed_bindings", "amount"))),
        f("erc20-transfer-fractional-amount", "amounts are integers", E20, "transfer",
          json!({"from": A, "to": B, "amount": 2.5}), held.clone(), held.clone(),
          Some(("malformed_bindings", "amount"))),
        f("erc20-transfer-missing-to", "the guard reads a binding the transaction does not have", E20, "transfer",
          json!({"from": A, "amount": 5}), held.clone(), held.clone(), Some(("guard_error", "transfer"))),
        f("erc20-transfer-shadowing", "a binding named after a place", E20, "transfer",
          json!({"from": A, "to": B, "amount": 5, "balances": {}}), held.clone(), held.clone(),
          Some(("binding_shadows_state", "balances"))),
        f("erc20-unknown-transition", "a typo is not a transition", E20, "transfr",
          json!({"from": A, "to": B, "amount": 5}), held.clone(), held.clone(),
          Some(("unknown_transition", "transfr"))),
        f("erc20-negative-balance-in", "a uint256 balance below zero", E20, "transfer",
          json!({"from": A, "to": B, "amount": 5}), json!({"totalSupply": 100, "balances": {A: -5}}),
          held.clone(), Some(("malformed_marking", "balances"))),
        f("erc20-unknown-place-out", "the output invents a place", E20, "transfer",
          json!({"from": A, "to": B, "amount": 25}), held.clone(),
          json!({"totalSupply": 100, "balances": {A: 35, B: 65}, "fees": 1}), Some(("malformed_marking", "fees"))),
        f("erc20-transferFrom", "C spends 15 of A's 20 allowance", E20, "transferFrom",
          json!({"from": A, "to": B, "caller": C, "amount": 15}),
          json!({"totalSupply": 50, "balances": {A: 50}, "allowances": {A: {C: 20}}}),
          json!({"totalSupply": 50, "balances": {A: 35, B: 15}, "allowances": {A: {C: 5}}}), None),
        f("erc20-transferFrom-over-allowance", "21 against an allowance of 20", E20, "transferFrom",
          json!({"from": A, "to": B, "caller": C, "amount": 21}),
          json!({"totalSupply": 50, "balances": {A: 50}, "allowances": {A: {C: 20}}}),
          json!({"totalSupply": 50, "balances": {A: 29, B: 21}, "allowances": {A: {C: -1}}}),
          Some(("guard_false", "transferFrom"))),
        f("erc20-transferFrom-no-allowances", "an owner with no allowance map reads as {} and then 0", E20, "transferFrom",
          json!({"from": B, "to": A, "caller": C, "amount": 1}),
          json!({"totalSupply": 10, "balances": {B: 10}}),
          json!({"totalSupply": 10, "balances": {A: 1, B: 9}}), Some(("guard_false", "transferFrom"))),
        f("erc20-mint-genesis", "the first transaction, against the initial marking", E20, "mint",
          json!({"to": A, "amount": 1000}), json!({}),
          json!({"totalSupply": 1000, "balances": {A: 1000}}), None),
        f("erc20-burn", "B burns everything", E20, "burn",
          json!({"from": B, "amount": 40}), held.clone(),
          json!({"totalSupply": 60, "balances": {A: 60}}), None),
        f("erc20-burn-supply-underflow", "an inconsistent marking: the balance covers the burn, the supply does not", E20, "burn",
          json!({"from": A, "amount": 20}), json!({"totalSupply": 10, "balances": {A: 60}}),
          json!({"totalSupply": 0, "balances": {A: 40}}), Some(("underflow", "totalSupply"))),
        f("erc20-approve", "no guard; the model adds to an allowance rather than setting it", E20, "approve",
          json!({"owner": A, "spender": C, "amount": 7}), json!({"allowances": {A: {C: 3}}}),
          json!({"allowances": {A: {C: 10}}}), None),
        f("erc20-approve-missing-key", "an arc key with no binding", E20, "approve",
          json!({"owner": A, "amount": 7}), json!({}), json!({"allowances": {A: {C: 7}}}),
          Some(("missing_binding", "spender"))),
        // ---- ERC-721 (bitwrap: explicit arc values) ----
        f("erc721-mint", "token 7 to A", E721, "mint",
          json!({"tokenId": 7, "to": A}), json!({}),
          json!({"owners": {"7": A}, "balances": {A: 1}}), None),
        f("erc721-mint-taken", "token 7 already has an owner", E721, "mint",
          json!({"tokenId": 7, "to": B}), json!({"owners": {"7": A}, "balances": {A: 1}}),
          json!({"owners": {"7": B}, "balances": {A: 1, B: 1}}), Some(("guard_false", "mint"))),
        f("erc721-transfer-by-owner", "A sends token 7 to B", E721, "transferFrom",
          json!({"tokenId": 7, "from": A, "to": B, "caller": A}),
          json!({"owners": {"7": A}, "balances": {A: 1}}),
          json!({"owners": {"7": B}, "balances": {B: 1}}), None),
        f("erc721-transfer-by-approved", "C, approved for token 7, sends it; the approval is cleared", E721, "transferFrom",
          json!({"tokenId": 7, "from": A, "to": B, "caller": C}),
          json!({"owners": {"7": A}, "approved": {"7": C}, "balances": {A: 1}}),
          json!({"owners": {"7": B}, "balances": {B: 1}}), None),
        f("erc721-transfer-keeps-approval", "the output leaves the cleared approval in place", E721, "transferFrom",
          json!({"tokenId": 7, "from": A, "to": B, "caller": C}),
          json!({"owners": {"7": A}, "approved": {"7": C}, "balances": {A: 1}}),
          json!({"owners": {"7": B}, "approved": {"7": C}, "balances": {B: 1}}),
          Some(("marking_mismatch", "approved"))),
        f("erc721-transfer-by-operator", "C is A's operator", E721, "transferFrom",
          json!({"tokenId": 7, "from": A, "to": B, "caller": C}),
          json!({"owners": {"7": A}, "operators": {A: {C: true}}, "balances": {A: 1}}),
          json!({"owners": {"7": B}, "operators": {A: {C: true}}, "balances": {B: 1}}), None),
        f("erc721-transfer-by-stranger", "C has no approval", E721, "transferFrom",
          json!({"tokenId": 7, "from": A, "to": B, "caller": C}),
          json!({"owners": {"7": A}, "balances": {A: 1}}),
          json!({"owners": {"7": B}, "balances": {B: 1}}), Some(("guard_false", "transferFrom"))),
        f("erc721-noncanonical-key", "integer keys are canonical decimal", E721, "mint",
          json!({"tokenId": 8, "to": A}), json!({"owners": {"07": A}}),
          json!({"owners": {"07": A, "8": A}, "balances": {A: 1}}), Some(("malformed_marking", "owners"))),
        f("erc721-go-pflow-mint", "go-pflow's ERC-721 arcs carry no value: into the address map owners the default is `to`, into balances `amount`", G721, "mint",
          json!({"tokenId": 7, "to": A, "amount": 1}), json!({}),
          json!({"owners": {"7": A}, "balances": {A: 1}}), None),
        // ---- ERC-1155 (go-pflow) ----
        f("erc1155-transfer-by-operator", "4 of token 1 from A to B by A's operator C", E1155, "safeTransferFrom",
          json!({"tokenId": 1, "from": A, "to": B, "caller": C, "amount": 4}),
          json!({"balances": {"1": {A: 10}}, "operators": {A: {C: true}}, "tokenSupply": {"1": 10}}),
          json!({"balances": {"1": {A: 6, B: 4}}, "operators": {A: {C: true}}, "tokenSupply": {"1": 10}}), None),
        f("erc1155-transfer-wrong-token", "A holds token 1, not token 2", E1155, "safeTransferFrom",
          json!({"tokenId": 2, "from": A, "to": B, "caller": A, "amount": 1}),
          json!({"balances": {"1": {A: 10}}, "tokenSupply": {"1": 10}}),
          json!({"balances": {"1": {A: 10}, "2": {B: 1}}, "tokenSupply": {"1": 10}}),
          Some(("guard_false", "safeTransferFrom"))),
        // ---- ZKPoll (bitwrap): a token place and a bool map ----
        f("poll-register", "a voter takes a registry slot", POLL, "registerVoter",
          json!({}), json!({"registrySlots": 1}), json!({"registrySlots": 2}), None),
        f("poll-vote-no-slot", "enablement is checked before the guard", POLL, "castVote",
          json!({"nullifier": 9, "choice": 1, "weight": 1}), json!({"pollConfig": 0}),
          json!({"pollConfig": 0}), Some(("insufficient_tokens", "registrySlots"))),
        f("poll-vote-closed", "a slot, but no open poll", POLL, "castVote",
          json!({"nullifier": 9, "choice": 1, "weight": 1}), json!({"pollConfig": 0, "registrySlots": 1}),
          json!({"pollConfig": 0, "tallies": {"1": 1}, "nullifiers": {"9": true}}), Some(("guard_false", "castVote"))),
        f("poll-vote-weight-into-bool", "the model writes the uint `weight` into the bool nullifier map", POLL, "castVote",
          json!({"nullifier": 9, "choice": 1, "weight": 1}), json!({"pollConfig": 1, "registrySlots": 1}),
          json!({"pollConfig": 1, "tallies": {"1": 1}, "nullifiers": {"9": true}}), Some(("malformed_bindings", "weight"))),
        // ---- guards with no CEL form ----
        f("vest-claim-contract-call", "vestedAmount() is contract code; a validator cannot call it", VEST, "claim",
          json!({"tokenId": 1, "amount": 0, "claimAmount": 5}), json!({"nextTokenId": 2}), json!({"nextTokenId": 2}),
          Some(("guard_untranslatable", "claim"))),
        f("vault-redeem-contract-call", "maxRedeem() is contract code", VAULT, "redeem",
          json!({"owner": A, "receiver": B, "shares": 1, "assets": 1, "caller": A}), json!({}), json!({}),
          Some(("guard_untranslatable", "redeem"))),
        f("shop-float-literal", "guards compute in integers", SHOP, "discount",
          json!({"rate": 1}), json!({}), json!({}), Some(("guard_untranslatable", "discount"))),
        f("shop-reserved-identifier", "`var` is a CEL reserved word", SHOP, "keyword",
          json!({"var": 1}), json!({}), json!({}), Some(("guard_untranslatable", "keyword"))),
        // ---- token rules (Gate) ----
        f("gate-step", "consume 1, produce 1, read 2 permits without consuming them", GATE, "step",
          json!({}), json!({"ready": 2, "permit": 2}), json!({"ready": 1, "done": 1, "permit": 2}), None),
        f("gate-step-inhibited", "one token on the inhibitor place blocks", GATE, "step",
          json!({}), json!({"ready": 2, "permit": 2, "lock": 1}),
          json!({"ready": 1, "done": 1, "permit": 2, "lock": 1}), Some(("inhibited", "lock"))),
        f("gate-step-read-short", "the read arc needs 2 permits", GATE, "step",
          json!({}), json!({"ready": 2, "permit": 1}), json!({"ready": 1, "done": 1, "permit": 1}),
          Some(("insufficient_tokens", "permit"))),
        f("gate-step-read-consumed", "the proposal consumes what a read arc only tests", GATE, "step",
          json!({}), json!({"ready": 2, "permit": 2}), json!({"ready": 1, "done": 1}),
          Some(("marking_mismatch", "permit"))),
        f("gate-step-tampered", "two tokens move where the arcs move one", GATE, "step",
          json!({}), json!({"ready": 2, "permit": 2}), json!({"ready": 0, "done": 2, "permit": 2}),
          Some(("marking_mismatch", "ready"))),
        f("gate-pair-short", "weight 2 from a place holding 1", GATE, "pair",
          json!({}), json!({"ready": 1}), json!({"done": 2}), Some(("insufficient_tokens", "ready"))),
        f("gate-pair-over-capacity", "done would hold 4, capacity 3", GATE, "pair",
          json!({}), json!({"ready": 2, "done": 2}), json!({"done": 4}), Some(("capacity_exceeded", "done"))),
        f("gate-cycle-at-capacity", "capacity is post-firing, netting out what the firing consumes", GATE, "cycle",
          json!({}), json!({"ready": 3}), json!({"ready": 3}), None),
        f("gate-refill-at-capacity", "a source transition into a full place", GATE, "refill",
          json!({}), json!({"ready": 3}), json!({"ready": 4}), Some(("capacity_exceeded", "ready"))),
        f("gate-negative-tokens", "a token count below zero", GATE, "refill",
          json!({}), json!({"ready": -1}), json!({"ready": 0}), Some(("malformed_marking", "ready"))),
        // ---- arithmetic and comparison guards (Shop) ----
        f("shop-buy", "the transaction binds cost; the guard asserts cost == qty * price + fee", SHOP, "buy",
          json!({"buyer": A, "qty": 4, "cost": 14}), json!({"price": 3, "fee": 2, "stock": 10, "budget": {A: 20}}),
          json!({"price": 3, "fee": 2, "stock": 6, "budget": {A: 6}, "spent": {A: 14}}), None),
        f("shop-buy-wrong-cost", "13 is not 4 * 3 + 2", SHOP, "buy",
          json!({"buyer": A, "qty": 4, "cost": 13}), json!({"price": 3, "fee": 2, "stock": 10, "budget": {A: 20}}),
          json!({"price": 3, "fee": 2, "stock": 6, "budget": {A: 7}, "spent": {A: 13}}), Some(("guard_false", "buy"))),
        f("shop-buy-over-budget", "17 against a budget of 15", SHOP, "buy",
          json!({"buyer": A, "qty": 5, "cost": 17}), json!({"price": 3, "fee": 2, "stock": 10, "budget": {A: 15}}),
          json!({"price": 3, "fee": 2, "stock": 5, "spent": {A: 17}}), Some(("guard_false", "buy"))),
        f("shop-buy-overflow", "qty * price overflows int64: an error, not false, since the other conjuncts hold", SHOP, "buy",
          json!({"buyer": A, "qty": 9223372036854775807i64, "cost": 1}),
          json!({"price": 3, "fee": 2, "stock": 10, "budget": {A: 20}}), json!({}), Some(("guard_error", "buy"))),
        f("shop-buy-out-of-stock", "the guard holds; stock cannot go below zero", SHOP, "buy",
          json!({"buyer": A, "qty": 11, "cost": 35}), json!({"price": 3, "fee": 2, "stock": 10, "budget": {A: 50}}),
          json!({}), Some(("underflow", "stock"))),
        f("shop-split", "12 into 4 parts", SHOP, "split",
          json!({"total": 12, "parts": 4}), json!({}), json!({}), None),
        f("shop-split-uneven", "10 into 3 parts: integer division", SHOP, "split",
          json!({"total": 10, "parts": 3}), json!({}), json!({}), Some(("guard_false", "split"))),
        f("shop-split-zero-parts", "parts > 0 is false, so && is false without dividing by zero", SHOP, "split",
          json!({"total": 10, "parts": 0}), json!({}), json!({}), Some(("guard_false", "split"))),
        f("shop-ratio-zero", "division by zero is a guard error", SHOP, "ratio",
          json!({"total": 10, "parts": 0}), json!({}), json!({}), Some(("guard_error", "ratio"))),
        f("shop-tag", "a string-keyed bool map, len() as size()", SHOP, "tag",
          json!({"name": "dj", "flag": true}), json!({"tags": {"vip": true}}),
          json!({"tags": {"vip": true, "dj": true}}), None),
        f("shop-tag-admin", "a string literal comparison", SHOP, "tag",
          json!({"name": "admin", "flag": true}), json!({}), json!({}), Some(("guard_false", "tag"))),
        f("shop-tag-taken", "the tag is already set", SHOP, "tag",
          json!({"name": "dj", "flag": true}), json!({"tags": {"dj": true}}), json!({}), Some(("guard_false", "tag"))),
        f("shop-tag-empty", "len(\"\") is 0", SHOP, "tag",
          json!({"name": "", "flag": true}), json!({}), json!({}), Some(("guard_false", "tag"))),
        f("shop-adjust-negative", "a signed place may go below zero", SHOP, "adjust",
          json!({"delta": -30}), json!({"ledger": 10}), json!({"ledger": -20}), None),
        f("shop-adjust-floor", "ledger + delta >= -100 fails", SHOP, "adjust",
          json!({"delta": -60}), json!({"ledger": -50}), json!({"ledger": -110}), Some(("guard_false", "adjust"))),
        f("shop-adjust-unary", "-delta <= 100 fails for delta = -101", SHOP, "adjust",
          json!({"delta": -101}), json!({"ledger": 10}), json!({"ledger": -91}), Some(("guard_false", "adjust"))),
        f("shop-deposit-overflow", "no guard; the effect overflows int64", SHOP, "deposit",
          json!({"amount": 1}), json!({"stock": 9223372036854775807i64}), json!({}), Some(("overflow", "stock"))),
        f("shop-withdraw-underflow", "no guard; 6 from a stock of 5", SHOP, "withdraw",
          json!({"amount": 6}), json!({"stock": 5}), json!({}), Some(("underflow", "stock"))),
        f("shop-withdraw-missing-amount", "the default arc value is the binding `amount`", SHOP, "withdraw",
          json!({}), json!({"stock": 5}), json!({}), Some(("missing_binding", "amount"))),
        f("shop-quote", "a string literal with escapes", SHOP, "quote",
          json!({"note": "say \"hi\"\\n"}), json!({}), json!({}), None),
    ]
}

/// A vector the standards section generates: its expectation is what
/// `pflow_tokenmodel::firing` (Runtime's native evaluator) answers, and the
/// generator stops if pflow-cel answers differently.
struct Gen {
    name: String,
    note: String,
    net: String,
    transition: String,
    bindings: Bindings,
    marking_in: Marking,
    marking_out: Marking,
    /// `(violation, at, error)`.
    expect: Option<(String, String, String)>,
}

fn expected(net: &Net, m: &Marking, t: &str, b: &Bindings) -> (Marking, Option<(String, String, String)>) {
    let native = firing::propose_firing(net, m, t, b, &firing::Native);
    let cel = pflow_cel::propose_firing(net, m, t, b);
    match (&native, &cel) {
        (Ok(x), Ok(y)) if x == y => {}
        (Err(x), Err(y)) if x.kind == y.kind && x.at == y.at && x.error == y.error => {}
        _ => panic!("{t}: native {native:?} but CEL {cel:?}\nmarking {m:?}\nbindings {b:?}"),
    }
    match native {
        Ok(out) => (out, None),
        Err(v) => (
            firing::canonical(&net.schema, m),
            Some((v.kind.as_str().to_string(), v.at, v.error)),
        ),
    }
}

fn gen(name: String, note: &str, key: &str, net: &Net, t: &str, m: &Marking, b: &Bindings) -> Gen {
    let (out, exp) = expected(net, m, t, b);
    Gen {
        name,
        note: note.to_string(),
        net: key.to_string(),
        transition: t.to_string(),
        bindings: b.clone(),
        marking_in: m.clone(),
        marking_out: out,
        expect: exp,
    }
}

fn size(v: &impl serde::Serialize) -> usize {
    serde_json::to_string(v).unwrap().len()
}

/// The first leaf of a value, changed: a number + 1, a string to another
/// address, a bool flipped.
fn tamper(v: &mut Value) -> bool {
    match v {
        Value::Number(n) => {
            *v = json!(n.as_i64().unwrap() + 1);
            true
        }
        Value::String(_) => {
            *v = json!(walk::STRANGER);
            true
        }
        Value::Bool(b) => {
            *b = !*b;
            true
        }
        Value::Object(m) => m.values_mut().any(tamper),
        _ => false,
    }
}

/// How badly a transaction's callback receivers sit with its caller
/// (standards v2.2, B7): 2 when a hook's receiver (`to`, `spender`) is the
/// caller, 1 when it is an account the access variants turn into the
/// caller (the admin, the minter, the stranger), else 0. A receiver that is
/// the caller must sign the transaction and answer the hook at once, which
/// a backend whose receiver is a program (Solana) cannot run.
fn receiver_clash(net: &Net, t: &str, b: &Bindings) -> u8 {
    let Some(a) = net.schema.action_by_id(t) else { return 0 };
    let mut worst = 0;
    for d in a.bindings.iter().filter(|d| d.source == BindingSource::Callback) {
        let r = b.get(&d.receiver);
        if r.is_some() && r == b.get("caller") {
            worst = 2;
        } else if !a.access.is_empty()
            && [walk::ADMIN, walk::MINTER, walk::STRANGER].iter().any(|x| r == Some(&json!(x)))
        {
            worst = worst.max(1);
        }
    }
    worst
}

/// Whether a candidate transaction is one a signer can send: its caller is
/// not the zero address.
fn signable(b: &Bindings) -> bool {
    b.get("caller") != Some(&json!(walk::ZERO))
}

/// The clause (1-based top-level `&&` conjunct of the desugared guard) a
/// `guard_false` refusal fails at first, with its custom error.
fn first_clause(net: &Net, m: &Marking, t: &str, b: &Bindings) -> Option<(usize, String)> {
    let v = firing::propose_firing(net, m, t, b, &firing::Native).err()?;
    if v.kind != firing::Kind::GuardFalse {
        return None;
    }
    let a = net.schema.action_by_id(t)?;
    let g = acl::action_guard(&net.schema, a).ok()??;
    let n = firing::failing_clause(&net.schema, &g, m, b, &firing::Native)?;
    Some((n, v.error))
}

/// The view bindings of `t`, computed again from the marking and the other
/// bindings, as the contract computes them (`standards::reference`).
fn recompute_views(net: &Net, t: &str, m: &Marking, b: &mut Bindings) {
    let a = net.schema.action_by_id(t).unwrap();
    for d in a.bindings.iter().filter(|d| d.source == BindingSource::View) {
        if let Some(v) = reference::view_binding(&net.schema, t, &d.name, m, b, 0) {
            b.insert(d.name.clone(), json!(v));
        }
    }
}

/// The values a one-binding mutation tries in place of `v`.
fn mutations(v: &Value, roles: &[String], ints: &[i64]) -> Vec<Value> {
    let addrs = [walk::ADMIN, walk::MINTER, walk::B, walk::C, walk::ZERO, walk::STRANGER];
    match v {
        Value::Bool(x) => vec![json!(!x)],
        Value::String(x) if x.len() == 42 => addrs.iter().filter(|a| *a != x).map(|a| json!(a)).collect(),
        Value::String(x) if x.len() == 66 => {
            let mut ids: Vec<Value> = roles.iter().filter(|r| *r != x).map(|r| json!(r)).collect();
            ids.push(json!(format!("0x{}", "11".repeat(32))));
            ids
        }
        Value::Number(n) => {
            let n = n.as_i64().unwrap_or(0);
            let mut xs: BTreeSet<i64> = ints.iter().copied().collect();
            xs.extend([n.saturating_sub(1), n.saturating_add(1)]);
            xs.into_iter().filter(|x| *x >= 0 && *x != n).map(|x| json!(x)).collect()
        }
        Value::Array(xs) => {
            let mut out = vec![json!([]), json!([1]), json!([1, 2])];
            let mut more = xs.clone();
            more.push(json!(1));
            out.push(Value::Array(more));
            out.retain(|x| x != v);
            out
        }
        Value::Object(o) => {
            let mut out = Vec::new();
            for (k, f) in o {
                for x in mutations(f, roles, ints) {
                    let mut o2 = o.clone();
                    o2.insert(k.clone(), x);
                    out.push(Value::Object(o2));
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Clauses with a custom error that no transaction from a reachable marking
/// and a signable caller makes fail first, with the reason. The generator
/// stops if one of these is reached, or another is not (docs/standards.md,
/// "Clauses no vector fails first").
const UNREACHED_CLAUSES: &[(&str, &str, usize, &str)] = &[
    ("pflow/ERC1155", "safeTransferFrom", 3, SENDER_AFTER_APPROVAL),
    ("pflow/ERC1155", "safeBatchTransferFrom", 3, SENDER_AFTER_APPROVAL),
    ("pflow/ERC1155", "burn", 2, SENDER_AFTER_APPROVAL),
    ("pflow/ERC1155", "burnBatch", 2, SENDER_AFTER_APPROVAL),
    ("pflow/Combined", "tokenSafeTransferFrom", 3, SENDER_AFTER_APPROVAL),
    ("pflow/Combined", "tokenSafeBatchTransferFrom", 3, SENDER_AFTER_APPROVAL),
    ("pflow/Combined", "tokenBurn", 2, SENDER_AFTER_APPROVAL),
    ("pflow/Combined", "tokenBurnBatch", 2, SENDER_AFTER_APPROVAL),
];

/// Why ERC-1155's `ERC1155InvalidSender` clause never fails first.
const SENDER_AFTER_APPROVAL: &str = "ERC1155InvalidSender (from != address(0)) comes after the approval clause (caller == from || operators[from][caller]): with from the zero address that clause holds only for the zero address as caller, or an operator the zero address approved, and the zero address never signs setApprovalForAll";

/// The "not a call" classes (B9): why some backend cannot express a vector
/// as a contract call. Each vector carries every class that applies, and a
/// backend skips it for the classes it cannot express.
const NOT_A_CALL: &[(&str, &str)] = &[
    ("missing_binding", "a binding the transition reads (an argument, a declared binding or the caller) is absent; a call carries every argument"),
    ("zero_caller", "the caller is the zero address, which no key signs for"),
    ("malformed_marking", "marking_in is not a marking any storage holds (an unknown place, a negative count, a non-canonical key, a value of the wrong type), or the vector is refused as malformed_marking"),
    ("timestamp_range", "a clock binding outside [0, 18446744073] seconds, what a u64 nanosecond timestamp (CosmWasm's Timestamp) holds"),
    ("field_omitted", "a struct-typed binding omits a field; a typed argument (an ABI tuple, a Borsh struct) carries every field"),
    ("negative_uint", "a binding of unsigned type (a uint argument, a uint map key) is negative"),
];

/// The value type each binding of `a` has, from its declaration or the arc
/// keys and values that use it.
fn binding_types(s: &Schema, a: &Action) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = a.bindings.iter().map(|d| (d.name.clone(), d.typ.clone())).collect();
    for arc in s.arcs.iter().filter(|x| x.source == a.id || x.target == a.id) {
        let Some(place) = s.state_by_id(&arc.source).or_else(|| s.state_by_id(&arc.target)) else { continue };
        if place.is_token() {
            continue;
        }
        let mut t = value::state_type(place);
        for k in &arc.keys {
            let value::ValueType::Map { key, elem } = t.clone() else { break };
            out.entry(k.clone()).or_insert(key);
            t = *elem;
        }
        // An input arc on a non-numeric place clears it: no value is read.
        let clears = arc.target == a.id && !value::class_of(s, t.leaf()).is_numeric();
        let v = firing::arc_value_name(s, arc, &Bindings::new());
        if firing::arc_literal(v).is_none() && !clears {
            out.entry(v.to_string()).or_insert_with(|| t.leaf().to_string());
        }
    }
    out
}

/// The names a call of `a` must carry: the guard's (access conjunct
/// included) free identifiers, arc keys and values, declared bindings.
fn needed(s: &Schema, a: &Action) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = binding_types(s, a).into_keys().collect();
    if let Ok(Some(g)) = acl::effective_guard(s, a) {
        g.walk(&mut |n| {
            if let Node::Identifier(i) = n {
                if s.state_by_id(i).is_none() {
                    out.insert(i.clone());
                }
            }
        });
    }
    out
}

/// The "not a call" classes of one vector ([`NOT_A_CALL`]).
fn not_a_call(net: &Net, x: &Value) -> Vec<&'static str> {
    let s = &net.schema;
    let Some(a) = s.action_by_id(x["transition"].as_str().unwrap()) else { return Vec::new() };
    let b: Bindings = serde_json::from_value(x["bindings"].clone()).unwrap_or_default();
    let m: Marking = serde_json::from_value(x["marking_in"].clone()).unwrap_or_default();
    let violation = x["expect"]["violation"].as_str().unwrap_or("");
    let mut out = Vec::new();
    if needed(s, a).iter().any(|n| !b.contains_key(n)) {
        out.push("missing_binding");
    }
    if b.get("caller") == Some(&json!(walk::ZERO)) {
        out.push("zero_caller");
    }
    if violation == "malformed_marking" || firing::check_marking(s, &m, "marking_in").is_err() {
        out.push("malformed_marking");
    }
    let clock_out = a.bindings.iter().filter(|d| d.source == BindingSource::Clock).any(|d| {
        b.get(&d.name).and_then(Value::as_i64).is_some_and(|t| !(0..=18_446_744_073).contains(&t))
    });
    if clock_out {
        out.push("timestamp_range");
    }
    let types = binding_types(s, a);
    let omitted = types.iter().any(|(n, t)| match (s.struct_type(t), b.get(n)) {
        (Some(st), Some(Value::Object(o))) => st.fields.iter().any(|f| !o.contains_key(&f.name)),
        _ => false,
    });
    if omitted {
        out.push("field_omitted");
    }
    let negative = |v: &Value| v.as_i64().is_some_and(|i| i < 0) || v.as_f64().is_some_and(|f| f < 0.0);
    let neg = types.iter().filter(|(_, t)| t.starts_with("uint")).any(|(n, _)| match b.get(n) {
        Some(Value::Array(xs)) => xs.iter().any(negative),
        Some(v) => negative(v),
        None => false,
    });
    if neg {
        out.push("negative_uint");
    }
    out
}

/// The vectors for one standard: from seeded walks, for every transition
/// the smallest valid firing found; for an access-guarded one, the same
/// transaction from other callers (a stranger, the admin, the minter); for
/// one with declared bindings, each missing and each bool or clock binding
/// against it; one refused firing of each violation kind the walks met;
/// one tampered output.
fn standards_vectors(s: &Standard, key: &str, net: &Net) -> Vec<Gen> {
    // Candidates rank by how their callback receivers sit with the caller
    // (B7), then a signable caller first, then by size.
    let rank = |t: &str, c: &(Marking, Bindings)| (receiver_clash(net, t, &c.1), !signable(&c.1), size(c));
    let mut valid: BTreeMap<String, (Marking, Bindings)> = BTreeMap::new();
    let mut refused: BTreeMap<String, (String, Marking, Bindings)> = BTreeMap::new();
    // Per (transition, clause with a custom error), the smallest refusal
    // that fails there first, from a signable caller (E6).
    let mut clauses: BTreeMap<(String, usize), (Marking, Bindings)> = BTreeMap::new();
    // Up to 100 states per transition, for the clauses the walks miss.
    let mut states: BTreeMap<String, Vec<(Marking, Bindings)>> = BTreeMap::new();
    for seed in 1..=80u64 {
        walk::walk(s, seed, walk::steps_for(s), &mut |_, st| {
            let cand = (st.before.clone(), st.bindings.clone());
            let seen = states.entry(st.action.to_string()).or_default();
            if seen.len() < 100 {
                seen.push(cand.clone());
            }
            match st.result {
                Ok(()) => {
                    let e = valid.entry(st.action.to_string()).or_insert_with(|| cand.clone());
                    if rank(st.action, &cand) < rank(st.action, e) {
                        *e = cand;
                    }
                }
                Err(v) => {
                    if v.kind == firing::Kind::GuardFalse && !v.error.is_empty() && signable(&cand.1)
                        && receiver_clash(net, st.action, &cand.1) < 2
                    {
                        if let Some((k, _)) = first_clause(net, &cand.0, st.action, &cand.1) {
                            let e = clauses.entry((st.action.to_string(), k)).or_insert_with(|| cand.clone());
                            if rank(st.action, &cand) < rank(st.action, e) {
                                *e = cand.clone();
                            }
                        }
                    }
                    // One per kind, and one per custom error a kind names.
                    let k = if v.error.is_empty() {
                        v.kind.as_str().to_string()
                    } else {
                        format!("{}-{}", v.kind.as_str(), v.error)
                    };
                    let c = (st.action.to_string(), cand.0, cand.1);
                    let e = refused.entry(k).or_insert_with(|| c.clone());
                    let r = |c: &(String, Marking, Bindings)| {
                        (receiver_clash(net, &c.0, &c.2), !signable(&c.2), size(&(&c.1, &c.2)))
                    };
                    if r(&c) < r(e) {
                        *e = c;
                    }
                }
            }
        });
    }
    let n = s.name();
    let mut out = Vec::new();
    let mut tampered = false;
    for a in &net.schema.actions {
        let t = a.id.as_str();
        let (m, b) = valid
            .get(t)
            .unwrap_or_else(|| panic!("{key}: no valid firing of {t} found"))
            .clone();
        let v = gen(format!("{n}/{t}/valid"), "a firing a seeded walk made", key, net, t, &m, &b);
        assert!(v.expect.is_none(), "{key} {t}: {:?}", v.expect);
        if !tampered {
            if let Some(st) = net.schema.states.iter().find(|st| v.marking_in.get(&st.id) != v.marking_out.get(&st.id)) {
                let mut bad = v.marking_out.clone();
                let place = bad.get_mut(&st.id).unwrap();
                if tamper(place) {
                    tampered = true;
                    let exp = firing::validate_firing(net, &m, t, &b, &bad, &firing::Native).unwrap_err();
                    assert_eq!(exp.kind, firing::Kind::MarkingMismatch);
                    out.push(Gen {
                        name: format!("{n}/{t}/tampered-output"),
                        note: format!("the valid firing's output with {} changed", st.id),
                        net: key.into(),
                        transition: t.into(),
                        bindings: b.clone(),
                        marking_in: m.clone(),
                        marking_out: bad,
                        expect: Some((exp.kind.as_str().into(), exp.at, exp.error)),
                    });
                }
            }
        }
        out.push(v);
        if !a.access.is_empty() {
            let who = b.get("caller").cloned().unwrap_or(Value::Null);
            for (label, addr) in [("stranger", walk::STRANGER), ("admin", walk::ADMIN), ("minter", walk::MINTER)] {
                if who == json!(addr) {
                    continue;
                }
                let mut b2 = b.clone();
                b2.insert("caller".into(), json!(addr));
                let g = gen(format!("{n}/{t}/caller-{label}"), &format!("{} from the {label}", a.access), key, net, t, &m, &b2);
                if label == "stranger" {
                    assert_eq!(g.expect.as_ref().map(|e| e.0.as_str()), Some("unauthorized"), "{key} {t}");
                }
                out.push(g);
            }
        }
        for d in &a.bindings {
            let mut b2 = b.clone();
            b2.remove(&d.name);
            out.push(gen(format!("{n}/{t}/without-{}", d.name), &format!("the declared {:?} binding {} missing", d.source, d.name), key, net, t, &m, &b2));
            let flipped = match (d.typ.as_str(), d.source) {
                ("bool", _) => Some(json!(false)),
                ("address", _) => Some(json!(walk::STRANGER)),
                (_, pflow_tokenmodel::schema::BindingSource::Clock) => Some(json!(1_000_000_000_000i64)),
                _ => None,
            };
            if let Some(x) = flipped {
                let mut b2 = b.clone();
                b2.insert(d.name.clone(), x.clone());
                // v5: the view bindings follow, as the contract computes
                // them (a flipped clock moves vestedPayout).
                recompute_views(net, t, &m, &mut b2);
                out.push(gen(format!("{n}/{t}/{}-{x}", d.name), &format!("{} = {x}", d.name), key, net, t, &m, &b2));
            }
        }
    }
    for (kind, (t, m, b)) in &refused {
        let g = gen(format!("{n}/{t}/{kind}"), "a refusal a seeded walk met", key, net, t, m, b);
        let got = g.expect.as_ref().map(|e| {
            if e.2.is_empty() {
                e.0.clone()
            } else {
                format!("{}-{}", e.0, e.2)
            }
        });
        assert_eq!(got.as_ref(), Some(kind), "{key} {t}");
        out.push(g);
    }
    clause_vectors(s, key, net, &mut out, clauses, &states);
    let missed = hook_vectors(s, key, net, &mut out, &states);
    for (t, k) in &missed {
        if !UNREACHED_HOOK_PAIRS.iter().any(|u| u.0 == key && u.1 == t && u.2 == *k) {
            panic!("{key} {t}: no refusal fails first at clause {k} with the receiver refusing; list it in UNREACHED_HOOK_PAIRS with why");
        }
    }
    for u in UNREACHED_HOOK_PAIRS.iter().filter(|u| u.0 == key) {
        if !missed.iter().any(|(t, k)| t == u.1 && *k == u.2) {
            panic!("{key} {} clause {} is listed in UNREACHED_HOOK_PAIRS, yet a refusal reaches it", u.1, u.2);
        }
    }
    out
}

/// E6: one refusal per clause with a custom error, failing first at that
/// clause, unless a vector already does. A clause the walks never failed
/// first is searched for by changing one binding of a transaction the
/// walks sent (the view bindings computed again); one still not found must
/// be listed in [`UNREACHED_CLAUSES`].
fn clause_vectors(
    s: &Standard,
    key: &str,
    net: &Net,
    out: &mut Vec<Gen>,
    mut found: BTreeMap<(String, usize), (Marking, Bindings)>,
    states: &BTreeMap<String, Vec<(Marking, Bindings)>>,
) {
    let n = s.name();
    let roles: Vec<String> = net.schema.roles.iter().map(|r| r.id.clone()).collect();
    let covered: BTreeSet<(String, usize)> = out
        .iter()
        .filter_map(|g| {
            let (k, _) = first_clause(net, &g.marking_in, &g.transition, &g.bindings)?;
            (signable(&g.bindings) && receiver_clash(net, &g.transition, &g.bindings) < 2)
                .then(|| (g.transition.clone(), k))
        })
        .collect();
    for a in &net.schema.actions {
        let t = a.id.as_str();
        for e in &a.errors {
            let target = (t.to_string(), e.clause);
            if covered.contains(&target) {
                continue;
            }
            if !found.contains_key(&target) {
                let mut best: Option<(Marking, Bindings)> = None;
                for (m, b) in states.get(t).map(Vec::as_slice).unwrap_or(&[]) {
                    let mut ints: BTreeSet<i64> = [0, 1, 2, 3, 5, 10, 100].into_iter().collect();
                    for v in m.values() {
                        if let Some(i) = v.as_i64() {
                            ints.insert(i);
                        }
                    }
                    let ints: Vec<i64> = ints.into_iter().collect();
                    for (name, v) in b {
                        let is_view = a.bindings.iter().any(|d| &d.name == name && d.source == BindingSource::View);
                        if is_view {
                            continue;
                        }
                        for x in mutations(v, &roles, &ints) {
                            let mut b2 = b.clone();
                            b2.insert(name.clone(), x);
                            recompute_views(net, t, m, &mut b2);
                            if !signable(&b2) || receiver_clash(net, t, &b2) >= 2 {
                                continue;
                            }
                            if first_clause(net, m, t, &b2).map(|c| c.0) != Some(e.clause) {
                                continue;
                            }
                            let c = (m.clone(), b2);
                            let better = match &best {
                                None => true,
                                Some(bc) => (receiver_clash(net, t, &c.1), size(&c)) < (receiver_clash(net, t, &bc.1), size(bc)),
                            };
                            if better {
                                best = Some(c);
                            }
                        }
                    }
                }
                if let Some(c) = best {
                    found.insert(target.clone(), c);
                }
            }
            let listed = UNREACHED_CLAUSES.iter().find(|u| u.0 == key && u.1 == t && u.2 == e.clause);
            match (found.get(&target), listed) {
                (Some(_), Some(_)) => panic!("{key} {t} clause {} ({}) is listed unreached, yet a refusal fails there first", e.clause, e.error),
                (None, None) => panic!(
                    "{key} {t} clause {} ({}): no refusal fails there first; list it in UNREACHED_CLAUSES with why",
                    e.clause, e.error
                ),
                (None, Some(_)) => continue,
                (Some((m, b)), None) => {
                    let g = gen(
                        format!("{n}/{t}/clause-{}-{}", e.clause, e.error),
                        &format!("clause {} ({}) is the first that does not hold", e.clause, e.error),
                        key,
                        net,
                        t,
                        m,
                        b,
                    );
                    assert_eq!(g.expect.as_ref().map(|x| x.2.as_str()), Some(e.error.as_str()), "{key} {t}");
                    out.push(g);
                }
            }
        }
    }
}

/// The values an effect search tries in place of `v`: [`mutations`], plus
/// for a number 2^63-1 (an output past int64), and for an array of
/// numbers each element in turn replaced (a short batch).
fn effect_mutations(v: &Value, roles: &[String], ints: &[i64]) -> Vec<Value> {
    let mut out = mutations(v, roles, ints);
    match v {
        Value::Number(_) => out.push(json!(i64::MAX)),
        Value::Array(xs) => {
            for i in 0..xs.len() {
                if !xs[i].is_number() {
                    continue;
                }
                for x in ints.iter().copied().chain([i64::MAX]) {
                    let mut ys = xs.clone();
                    ys[i] = json!(x);
                    if &ys != xs {
                        out.push(Value::Array(ys));
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// v5 (E7): the receiver's clause and another failure at once. For every
/// transition with a callback binding (a receiver hook's answer), and for
/// every other clause `k` of its guard: one refusal from a reachable
/// marking and a signable caller where, with the hook accepting, clause
/// `k` is the first that fails and, with it refusing, the hook's clause
/// fails too; and, where the effect can fail with every clause holding
/// (a short batch, an output past int64), that refusal with the hook
/// refusing and with it accepting. The expected error is the net's: the
/// first failing clause in guard order, and the guard before the effect.
/// So a clause before the hook's is named over it, the hook's clause over
/// any after it (ERC-4907/5192 `safeTransferFrom`) and over the effect's
/// failure (a short ERC-1155 batch). Combinations no such transaction
/// reaches are returned, with the clause, for the caller to check against
/// [`UNREACHED_HOOK_PAIRS`].
fn hook_vectors(
    s: &Standard,
    key: &str,
    net: &Net,
    out: &mut Vec<Gen>,
    states: &BTreeMap<String, Vec<(Marking, Bindings)>>,
) -> Vec<(String, usize)> {
    let n = s.name();
    let sc = &net.schema;
    let roles: Vec<String> = sc.roles.iter().map(|r| r.id.clone()).collect();
    let mut missed = Vec::new();
    for a in &sc.actions {
        let t = a.id.as_str();
        let cbs: Vec<&str> = a
            .bindings
            .iter()
            .filter(|d| d.source == BindingSource::Callback)
            .map(|d| d.name.as_str())
            .collect();
        if cbs.is_empty() {
            continue;
        }
        let Some(g) = acl::action_guard(sc, a).ok().flatten() else { continue };
        let conj = g.conjuncts();
        let reads_hook = |c: &Node| {
            let mut r = false;
            c.walk(&mut |x| {
                if let Node::Identifier(i) = x {
                    r |= cbs.contains(&i.as_str());
                }
            });
            r
        };
        let hooks: Vec<usize> = (1..=conj.len()).filter(|i| reads_hook(conj[i - 1])).collect();
        let answer = |b: &Bindings, yes: bool| -> Bindings {
            let mut b2 = b.clone();
            for c in &cbs {
                b2.insert(c.to_string(), json!(yes));
            }
            b2
        };
        let holds = |m: &Marking, b: &Bindings, i: usize| {
            let mk = firing::canonical(sc, m);
            firing::GuardEvaluator::evaluate(&firing::Native, sc, conj[i - 1], &mk, b) == firing::GuardOutcome::True
        };
        // What a candidate is, with the hook accepting: Some(k) when clause
        // k fails first, Some(0) when the guard holds and the effect fails.
        let target_of = |m: &Marking, b: &Bindings| -> Option<usize> {
            let yes = answer(b, true);
            let no = answer(b, false);
            if hooks.iter().any(|h| holds(m, &no, *h)) {
                return None;
            }
            match firing::propose_firing(net, m, t, &yes, &firing::Native) {
                Err(v) if v.kind == firing::Kind::GuardFalse => {
                    let k = firing::failing_clause(sc, &g, &firing::canonical(sc, m), &yes, &firing::Native)?;
                    (!hooks.contains(&k)).then_some(k)
                }
                Err(v) if matches!(v.kind, firing::Kind::Underflow | firing::Kind::Overflow) => Some(0),
                _ => None,
            }
        };
        let mut best: BTreeMap<usize, (Marking, Bindings)> = BTreeMap::new();
        let mut consider = |m: &Marking, b: Bindings| {
            if !signable(&b) || receiver_clash(net, t, &b) >= 2 {
                return;
            }
            let Some(k) = target_of(m, &b) else { return };
            let c = (m.clone(), answer(&b, false));
            let better = match best.get(&k) {
                None => true,
                Some(bc) => (receiver_clash(net, t, &c.1), size(&c)) < (receiver_clash(net, t, &bc.1), size(bc)),
            };
            if better {
                best.insert(k, c);
            }
        };
        for (m, b) in states.get(t).map(Vec::as_slice).unwrap_or(&[]) {
            consider(m, b.clone());
            let mut ints: BTreeSet<i64> = [0, 1, 2, 3, 5, 10, 100].into_iter().collect();
            for v in m.values() {
                if let Some(i) = v.as_i64() {
                    ints.insert(i);
                }
            }
            let ints: Vec<i64> = ints.into_iter().collect();
            for (name, v) in b {
                let fixed = a.bindings.iter().any(|d| {
                    &d.name == name && matches!(d.source, BindingSource::View | BindingSource::Callback)
                });
                if fixed {
                    continue;
                }
                for x in effect_mutations(v, &roles, &ints) {
                    let mut b2 = b.clone();
                    b2.insert(name.clone(), x);
                    recompute_views(net, t, m, &mut b2);
                    consider(m, b2);
                }
            }
        }
        let h = hooks[0];
        for k in (1..=conj.len()).filter(|k| !hooks.contains(k)) {
            let Some((m, b)) = best.get(&k) else {
                missed.push((t.to_string(), k));
                continue;
            };
            let named = k.min(h);
            let g = gen(
                format!("{n}/{t}/receiver-refuses-clause-{k}"),
                &format!(
                    "clause {k} and the receiver's clause {h} both fail: the net names clause {named}, the first in guard order"
                ),
                key,
                net,
                t,
                m,
                b,
            );
            assert_eq!(first_clause(net, m, t, b).map(|c| c.0), Some(named), "{key} {t} clause {k}");
            out.push(g);
        }
        if let Some((m, b)) = best.get(&0) {
            let g = gen(
                format!("{n}/{t}/receiver-refuses-effect"),
                &format!(
                    "every clause but the receiver's ({h}) holds and the effect fails: the net names clause {h}, the guard before the effect"
                ),
                key,
                net,
                t,
                m,
                b,
            );
            assert_eq!(first_clause(net, m, t, b).map(|c| c.0), Some(h), "{key} {t} effect");
            out.push(g);
            let yes = answer(b, true);
            let g = gen(
                format!("{n}/{t}/receiver-accepts-effect"),
                "the same with the receiver accepting: every clause holds and the effect's failure is the refusal",
                key,
                net,
                t,
                m,
                &yes,
            );
            assert!(
                matches!(g.expect.as_ref().map(|e| e.0.as_str()), Some("underflow" | "overflow")),
                "{key} {t}: {:?}",
                g.expect
            );
            out.push(g);
        }
    }
    missed
}

/// (net, transition, clause) pairs [`hook_vectors`] finds no refusal for,
/// with why: the clause never fails first from a reachable marking and a
/// signable caller ([`UNREACHED_CLAUSES`]). The generator stops if a pair
/// is missed that is not listed, or a listed one is reached.
const UNREACHED_HOOK_PAIRS: &[(&str, &str, usize, &str)] = &[
    ("pflow/ERC1155", "safeTransferFrom", 3, SENDER_AFTER_APPROVAL),
    ("pflow/ERC1155", "safeBatchTransferFrom", 3, SENDER_AFTER_APPROVAL),
    ("pflow/Combined", "tokenSafeTransferFrom", 3, SENDER_AFTER_APPROVAL),
    ("pflow/Combined", "tokenSafeBatchTransferFrom", 3, SENDER_AFTER_APPROVAL),
];

/// Hand-built vectors at the int64 boundary.
fn boundary_vectors(nets: &BTreeMap<String, Net>) -> Vec<Gen> {
    let mut out = Vec::new();
    let e20 = &nets["pflow/ERC20"];
    let k = "pflow/ERC20";
    let mut m = initial_marking(e20).unwrap();
    let mint = |amount: i64| -> Bindings {
        serde_json::from_value(json!({"caller": walk::MINTER, "to": walk::B, "amount": amount})).unwrap()
    };
    let g = gen("ERC20/mint/int64-max".into(), "mint 2^63-1: the largest value", k, e20, "mint", &m, &mint(i64::MAX));
    assert!(g.expect.is_none());
    m = g.marking_out.clone();
    out.push(g);
    let g = gen("ERC20/mint/int64-overflow".into(), "one more past 2^63-1 is refused, not wrapped", k, e20, "mint", &m, &mint(1));
    assert_eq!(g.expect.as_ref().unwrap().0, "overflow");
    out.push(g);
    let tr: Bindings = serde_json::from_value(json!({"caller": walk::B, "to": walk::C, "value": i64::MAX})).unwrap();
    let g = gen("ERC20/transfer/int64-max".into(), "move the whole 2^63-1 balance", k, e20, "transfer", &m, &tr);
    assert!(g.expect.is_none());
    out.push(g);

    let v = &nets["pflow/ERC4626"];
    let k = "pflow/ERC4626";
    let big = 1i64 << 62;
    let m: Marking = serde_json::from_value(json!({
        "assetBalances": {walk::B: big}, "assetSupply": big + 3,
        "totalAssets": 3, "totalSupply": 3, "balances": {walk::C: 3},
        "owner": walk::ADMIN
    })).unwrap();
    let b: Bindings = serde_json::from_value(json!({"caller": walk::B, "assets": big, "receiver": walk::B, "shares": 0})).unwrap();
    let g = gen("ERC4626/deposit/guard-overflow".into(), "assets * (totalSupply + 1) leaves int64: the guard errs", k, v, "deposit", &m, &b);
    assert_eq!(g.expect.as_ref().unwrap().0, "guard_error");
    out.push(g);
    let b: Bindings = serde_json::from_value(json!({"caller": walk::B, "assets": 2, "receiver": walk::B, "shares": 2})).unwrap();
    let g = gen("ERC4626/deposit/rounding".into(), "2 * (3 + 1) / (3 + 1) = 2 shares", k, v, "deposit", &m, &b);
    assert!(g.expect.is_none());
    out.push(g);
    out
}


// ---------------------------------------------------------------- v6: traces

/// A tier of the trace exploration: the domain and the bounds.
struct Tier {
    dom: Domain,
    bounds: Bounds,
    /// Steps the traces of one net may spend in this tier.
    budget: usize,
    /// Steps in one trace, at most.
    maxlen: usize,
}

fn tiers() -> Vec<Tier> {
    vec![
        Tier { dom: Domain::small(), bounds: Bounds { depth: 4, beam: 24, cap: 60 }, budget: 60, maxlen: 40 },
        Tier { dom: Domain::edge(), bounds: Bounds { depth: 3, beam: 16, cap: 60 }, budget: 60, maxlen: 40 },
    ]
}

fn genesis_of(net: &Net) -> Marking {
    let m: Marking = net
        .schema
        .states
        .iter()
        .filter_map(|st| st.initial.clone().map(|v| (st.id.clone(), v)))
        .collect();
    firing::canonical(&net.schema, &m)
}

fn num(x: i128) -> Value {
    i64::try_from(x).map(Value::from).unwrap_or_else(|_| json!(x.to_string()))
}

/// The v6 sections: `traces` (paths from genesis, each step what the net
/// says it does), `invariants` (the net's P-invariants, derived), and
/// `trace_bounds` (the bounds, the domains and what each exploration found).
fn trace_sections(by_key: &BTreeMap<String, Net>, keys: &[String]) -> (Vec<Value>, Vec<Value>, Value) {
    let mut traces = Vec::new();
    let mut invariants = Vec::new();
    let mut graphs = Vec::new();
    let mut rejected: Vec<Value> = Vec::new();
    let mut checked_states = 0usize;
    for key in keys {
        let net = &by_key[key];
        let gen = genesis_of(net);
        let invs = invariants::derive(&net.schema, &gen);
        // A derived invariant some reachable state breaks is not shipped. A
        // sum over numeric places is derived exactly, so one that fails is a
        // bug in the derivation and stops the generator; a count of entries
        // assumes the guards make each set and clear change presence, and
        // one that fails is recorded as refuted.
        let mut refuted: BTreeMap<String, Value> = BTreeMap::new();
        for (ti, tier) in tiers().into_iter().enumerate() {
            let classify = |t: &str, b: &Bindings, m: &Marking, o: &bounded::Outcome| -> Vec<String> {
                let violation = match o {
                    bounded::Outcome::Valid(_) => String::new(),
                    bounded::Outcome::Refused { kind, .. } => kind.clone(),
                };
                let x = json!({"transition": t, "bindings": b, "marking_in": m, "expect": {"violation": violation}});
                not_a_call(net, &x).into_iter().map(String::from).collect()
            };
            let started = std::time::Instant::now();
            let g = bounded::explore(net, &gen, &tier.dom, tier.bounds, &classify);
            // Every invariant holds in every state the net reaches.
            for n in &g.nodes {
                for inv in &invs {
                    checked_states += 1;
                    if invariants::holds(inv, &n.marking) {
                        continue;
                    }
                    assert!(inv.terms.iter().any(|t| t.count), "{key}: invariant {} fails in {:?}", inv.display(), n.marking);
                    refuted.entry(inv.id.clone()).or_insert_with(|| {
                        json!({"net": key, "id": inv.id, "text": inv.display(), "tier": tier.dom.name,
                               "value_in_counterexample": num(invariants::eval(inv, &n.marking))})
                    });
                }
            }
            let sel = bounded::select(&g, tier.budget.max(4 * net.schema.actions.len()), tier.maxlen);
            let (picked, offered, covered) = (sel.traces.clone(), sel.keys_offered, sel.keys_covered);
            let mut steps_total = 0;
            for (n, trace) in picked.iter().enumerate() {
                let mut before = gen.clone();
                let mut steps = Vec::new();
                for &(ni, ei) in trace {
                    let e = &g.nodes[ni].edges[ei];
                    // The generator holds the graph to the native evaluator and CEL again.
                    let (out, exp) = expected(net, &before, &e.action, &e.bindings);
                    let mut step = json!({"transition": e.action, "bindings": e.bindings});
                    match (&e.outcome, exp) {
                        (bounded::Outcome::Valid(m), None) => {
                            assert_eq!(&out, m, "{key} {}", e.action);
                            step["expect"] = json!({"valid": true});
                            step["marking"] = json!(m);
                            before = m.clone();
                        }
                        (bounded::Outcome::Refused { kind, at, error }, Some((k, a, er))) => {
                            assert_eq!((kind, at, error), (&k, &a, &er), "{key} {}", e.action);
                            step["expect"] = if er.is_empty() {
                                json!({"valid": false, "violation": k, "at": a})
                            } else {
                                json!({"valid": false, "violation": k, "at": a, "error": er})
                            };
                            if !e.classes.is_empty() {
                                step["not_a_call"] = json!(e.classes);
                            }
                        }
                        (o, exp) => panic!("{key} {}: graph says {o:?}, native and CEL say {exp:?}", e.action),
                    }
                    steps.push(step);
                }
                steps_total += steps.len();
                traces.push(json!({
                    "name": format!("{}/{}/{n:02}", key.trim_start_matches("pflow/"), tier.dom.name),
                    "net": key, "tier": tier.dom.name, "initial": gen, "steps": steps,
                }));
            }
            graphs.push(json!({
                "net": key, "tier": tier.dom.name, "states": g.nodes.len(), "edges": g.edge_count(),
                "valid_edges": g.valid_count(), "complete": g.complete,
                "invariants_checked": g.nodes.len() * invs.len(),
                "valid_edges_not_a_call": g.excluded,
                "outcomes": sel.outcomes_offered, "outcomes_missing": sel.outcomes_missing,
                "outcomes": sel.outcomes_offered, "outcomes_missing": sel.outcomes_missing,
                "coverage_keys": offered, "coverage_keys_hit": covered,
                "traces": picked.len(), "steps": steps_total,
            }));
            eprintln!(
                "{key} [{}] {} states, {} edges ({} valid), complete={}, outcomes {}/{}, keys {covered}/{offered}, {} traces, {steps_total} steps, {:.1}s",
                tier.dom.name, g.nodes.len(), g.edge_count(), g.valid_count(), g.complete, sel.outcomes_offered - sel.outcomes_missing.len(), sel.outcomes_offered, picked.len(), started.elapsed().as_secs_f64()
            );
            let _ = ti;
        }
        for inv in &invs {
            if let Some(r) = refuted.get(&inv.id) {
                eprintln!("{key}: refuted by an explored state: {}", inv.display());
                rejected.push(r.clone());
                continue;
            }
            invariants.push(json!({
                "net": key, "id": inv.id, "text": inv.display(),
                "terms": inv.terms.iter().map(|t| json!({"place": t.place, "weight": t.weight, "agg": if t.count { "count" } else { "sum" }})).collect::<Vec<_>>(),
                "total": num(inv.total),
                "basis": if inv.terms.iter().any(|t| t.count) { "incidence, counting entries: assumes the guards make each set and clear change presence; held by every explored state" } else { "incidence: the integer null space of the transitions' effects on the places' sums" },
            }));
        }
    }
    eprintln!("invariants checked in {checked_states} (state, invariant) pairs");
    let mut tier_json = Map::new();
    for t in tiers() {
        tier_json.insert(
            t.dom.name.to_string(),
            json!({
                "callers": t.dom.callers, "accounts": t.dom.accounts, "ints": t.dom.ints,
                "clocks": t.dom.clocks,
                "marking_ints_kept": format!("a number the marking holds, one more or one less, when at most {} or at least {}", t.dom.small_limit, i64::MAX - 3),
                "depth": t.bounds.depth, "beam": t.bounds.beam, "combinations_per_action": t.bounds.cap,
                "step_budget_per_net": format!("{}, or four per transition if that is more", t.budget), "max_trace_len": t.maxlen,
            }),
        );
    }
    let bounds = json!({
        "integer": {"type": "int64", "max": i64::MAX, "edge_values": [0, 1, 2, i64::MAX - 1, i64::MAX]},
        "tiers": tier_json,
        "graphs": graphs,
        "invariants_refuted": rejected,
    });
    (traces, invariants, bounds)
}

fn main() {
    let mut nets: Vec<(String, Net)> = nets();
    let standards = standards::all();
    for s in &standards {
        let schema = s.schema.instantiate(&walk::genesis_args()).unwrap();
        nets.push((s.id.clone(), Net::new(schema)));
    }
    let by_key: BTreeMap<String, Net> = nets.iter().cloned().collect();
    let mut net_map = Map::new();
    for (name, net) in &nets {
        net_map.insert(name.clone(), serde_json::to_value(net).unwrap());
    }

    let mut guards = Vec::new();
    for (name, net) in &nets {
        for a in &net.schema.actions {
            if a.guard.trim().is_empty() && a.access.is_empty() {
                continue;
            }
            let mut g = json!({
                "net": name, "transition": a.id,
                "transition_id": format!("{name}#transition:{}", a.id),
            });
            if !a.guard.trim().is_empty() {
                g["guard"] = json!(a.guard);
                match action_guard_cel(&net.schema, &a.id) {
                    Ok(Some(cel)) => g["cel"] = json!(cel),
                    Ok(None) => unreachable!(),
                    Err(_) => g["error"] = json!("guard_untranslatable"),
                }
            }
            if !a.access.is_empty() {
                g["access"] = json!(a.access);
                g["access_cel"] = json!(action_access_cel(&net.schema, &a.id).unwrap().unwrap());
            }
            guards.push(g);
        }
    }

    let initial: Vec<Value> = nets
        .iter()
        .map(|(name, net)| json!({"net": name, "marking": initial_marking(net).unwrap()}))
        .collect();

    let mut firings: Vec<Value> = firings()
        .into_iter()
        .map(|x| {
            let expect = match x.expect {
                None => json!({"valid": true}),
                Some((kind, at)) => json!({"valid": false, "violation": kind, "at": at}),
            };
            json!({
                "name": x.name, "note": x.note, "net": x.net, "transition": x.transition,
                "transition_id": format!("{}#transition:{}", x.net, x.transition),
                "bindings": x.bindings, "marking_in": x.marking_in, "marking_out": x.marking_out,
                "expect": expect,
            })
        })
        .collect();
    let mut generated = Vec::new();
    for s in &standards {
        generated.extend(standards_vectors(s, &s.id, &by_key[&s.id]));
    }
    generated.extend(boundary_vectors(&by_key));
    for x in generated {
        let expect = match x.expect {
            None => json!({"valid": true}),
            Some((kind, at, error)) if error.is_empty() => {
                json!({"valid": false, "violation": kind, "at": at})
            }
            Some((kind, at, error)) => {
                json!({"valid": false, "violation": kind, "at": at, "error": error})
            }
        };
        firings.push(json!({
            "name": x.name, "note": x.note, "net": x.net, "transition": x.transition,
            "transition_id": format!("{}#transition:{}", x.net, x.transition),
            "bindings": x.bindings, "marking_in": x.marking_in, "marking_out": x.marking_out,
            "expect": expect,
        }));
    }

    for x in firings.iter_mut() {
        let classes = not_a_call(&by_key[x["net"].as_str().unwrap()], x);
        if !classes.is_empty() {
            x["not_a_call"] = json!(classes);
        }
    }
    let mut trace_keys: Vec<String> = standards.iter().map(|s| s.id.clone()).collect();
    trace_keys.push("pflow-cel/Gate".into());
    let (traces, invariant_rows, trace_bounds) = trace_sections(&by_key, &trace_keys);
    let classes: Map<String, Value> = NOT_A_CALL.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();

    let doc = json!({
        "about": "pflow CEL validation conformance vectors, version 5. Committed byte for byte in pflow-rs \
                  (crates/pflow-cel/testdata) and go-pflow (cel/testdata); both test suites pin its \
                  sha256. Generated by pflow-rs: cargo run -p pflow-cel --example gen_conformance. \
                  A firing is valid iff (a) marking_in enables the transition, the caller passes its \
                  access modifier (else `unauthorized`), (b) its guard, in CEL, holds over marking_in and \
                  the bindings, and (c) marking_out is marking_in plus the transition's effect. Absent \
                  places and map entries hold their type's zero value. `guards` is the CEL text each \
                  implementation must write, byte for byte (`access_cel` for the access conjunct). The \
                  pflow/* nets are pflow_tokenmodel::standards::all(), instantiated with the genesis \
                  arguments of standards::walk; their vectors come from seeded walks and are checked \
                  against both the native evaluator and CEL when generated. A refusal's `error`, when \
                  present, is the custom error the standard mandates for it (OpenZeppelin's): for \
                  `unauthorized` the access modifier's, for `guard_false` the `errors` entry of the \
                  first guard clause (top-level `&&` conjunct, in order) that does not hold. A view \
                  binding (`maxWithdraw`, `vestedAmount`) is the value \
                  pflow_tokenmodel::standards::reference computes from marking_in. Version 3 adds \
                  `error` and the v2.1 standards. Version 4 (standards v2.2): a callback's receiver \
                  (the declared binding's `receiver`) is never the caller; every clause with a custom \
                  error has a refusal that fails there first, unless docs/standards.md lists it as \
                  unreachable; and a vector some backend cannot send as a contract call carries \
                  `not_a_call`, the classes of `not_a_call_classes` that apply (each backend skips the \
                  ones it cannot express). Version 5 adds, for every transition with a callback binding, \
                  refusals where the receiver's clause and another clause (or the effect) both fail: \
                  the error is still the first failing clause in guard order, and the guard comes \
                  before the effect; a binding turned against a transition has its view bindings \
                  computed again. Version 6 makes the net the oracle (docs/conformance-v6.md): \
                  `traces` are paths from genesis through the net's bounded reachability graph, \
                  each step the net's verdict on one transaction (a valid step carries the marking \
                  after it; a refused step leaves the marking as it was), replayed on one \
                  deployment with the state carried from step to step: after every step the \
                  backend's own state must equal the marking, and each of `invariants` (the net's \
                  P-invariants, derived from its arcs: sum(place) over numeric places, count(place) \
                  over an address register) must hold over the backend's own storage; `trace_bounds` \
                  states the domains (accounts, integers up to the int64 edges, the zero address), \
                  the depth and beam, and what each exploration found. A refused step may carry \
                  `not_a_call`; a valid step never does. See docs/standards.md.",
        "version": 6,
        "not_a_call_classes": classes,
        "invariants": invariant_rows,
        "trace_bounds": trace_bounds,
        "traces": traces,
        "nets": net_map,
        "guards": guards,
        "initial_markings": initial,
        "firings": firings,
    });
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}
