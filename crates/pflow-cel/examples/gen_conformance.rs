//! Writes `testdata/conformance.json`, the language-neutral conformance
//! vectors pflow-cel, go-pflow's `cel` package and
//! `pflow_tokenmodel::Runtime` are all held to:
//!
//! ```text
//! cargo run --release -p pflow-cel --example gen_conformance > crates/pflow-cel/testdata/conformance.json
//! ```
//!
//! Version 3 (version 2 plus each refusal's `error`, the custom error the
//! standard mandates for it, and the v2.1 standards). Two kinds of vectors:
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
//!   refusal of each kind the walks met; one tampered output. Plus
//!   hand-built int64 boundary vectors.
//!
//! `guards` (the CEL text of every guard and access conjunct, which go-pflow
//! must reproduce byte for byte) and `initial_markings` are produced by
//! this crate and reviewed.
//!
//! After regenerating, copy the file byte for byte to go-pflow's
//! `cel/testdata/conformance.json` and update the pinned sha256 in both
//! repos (`tests/conformance.rs` here, `cel/conformance_test.go` there).

use std::collections::BTreeMap;

use pflow_cel::{action_access_cel, action_guard_cel, initial_marking, Bindings, Marking, Net};
use pflow_tokenmodel::firing;
use pflow_tokenmodel::standards::{self, walk, Standard};
use pflow_tokenmodel::{erc, Schema};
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

/// The vectors for one standard: from seeded walks, for every transition
/// the smallest valid firing found; for an access-guarded one, the same
/// transaction from other callers (a stranger, the admin, the minter); for
/// one with declared bindings, each missing and each bool or clock binding
/// against it; one refused firing of each violation kind the walks met;
/// one tampered output.
fn standards_vectors(s: &Standard, key: &str, net: &Net) -> Vec<Gen> {
    let mut valid: BTreeMap<String, (Marking, Bindings)> = BTreeMap::new();
    let mut refused: BTreeMap<String, (String, Marking, Bindings)> = BTreeMap::new();
    for seed in 1..=80u64 {
        walk::walk(s, seed, walk::steps_for(s), &mut |_, st| {
            let cand = (st.before.clone(), st.bindings.clone());
            match st.result {
                Ok(()) => {
                    let e = valid.entry(st.action.to_string()).or_insert_with(|| cand.clone());
                    if size(&cand) < size(e) {
                        *e = cand;
                    }
                }
                Err(v) => {
                    // One per kind, and one per custom error a kind names.
                    let k = if v.error.is_empty() {
                        v.kind.as_str().to_string()
                    } else {
                        format!("{}-{}", v.kind.as_str(), v.error)
                    };
                    let c = (st.action.to_string(), cand.0, cand.1);
                    let e = refused.entry(k).or_insert_with(|| c.clone());
                    if size(&(&c.1, &c.2)) < size(&(&e.1, &e.2)) {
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
    out
}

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

    let doc = json!({
        "about": "pflow CEL validation conformance vectors, version 3. Committed byte for byte in pflow-rs \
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
                  `error` and the v2.1 standards. See docs/standards.md.",
        "version": 3,
        "nets": net_map,
        "guards": guards,
        "initial_markings": initial,
        "firings": firings,
    });
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}
