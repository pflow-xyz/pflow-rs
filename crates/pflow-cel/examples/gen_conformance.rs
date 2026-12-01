//! Writes `testdata/conformance.json`, the language-neutral conformance
//! vectors pflow-cel and go-pflow's `cel` package are both held to:
//!
//! ```text
//! cargo run -p pflow-cel --example gen_conformance > crates/pflow-cel/testdata/conformance.json
//! ```
//!
//! Every verdict and every output marking below is written by hand, from
//! the arcs and guards of the net it names, not computed by the
//! implementation under test. Two sections are produced by this crate and
//! then reviewed: `guards` (the CEL text of every guard in every net, which
//! go-pflow must reproduce byte for byte) and `initial_markings`.
//!
//! After regenerating, copy the file byte for byte to go-pflow's
//! `cel/testdata/conformance.json` and update the pinned sha256 in both
//! repos (`tests/conformance.rs` here, `cel/conformance_test.go` there).

use pflow_cel::{action_guard_cel, initial_marking, Net};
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
            {"id": "ready", "kind": "token", "initial": 2, "type": "int"},
            {"id": "done", "kind": "token", "type": "int"},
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
    let mut net = Net::new(schema);
    net.capacity.insert("ready".into(), 3);
    net.capacity.insert("done".into(), 3);
    net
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
        f("erc721-go-pflow-mint", "go-pflow's ERC-721 arcs carry no value, so mint assigns the default `amount` to an address map", G721, "mint",
          json!({"tokenId": 7, "to": A, "amount": 1}), json!({}),
          json!({"owners": {"7": A}, "balances": {A: 1}}), Some(("malformed_bindings", "amount"))),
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

fn main() {
    let nets = nets();
    let mut net_map = Map::new();
    for (name, net) in &nets {
        net_map.insert(name.clone(), serde_json::to_value(net).unwrap());
    }

    let mut guards = Vec::new();
    for (name, net) in &nets {
        for a in &net.schema.actions {
            if a.guard.trim().is_empty() {
                continue;
            }
            let mut g = json!({"net": name, "transition": a.id, "guard": a.guard});
            match action_guard_cel(&net.schema, &a.id) {
                Ok(Some(cel)) => g["cel"] = json!(cel),
                Ok(None) => unreachable!(),
                Err(_) => g["error"] = json!("guard_untranslatable"),
            }
            guards.push(g);
        }
    }

    let initial: Vec<Value> = nets
        .iter()
        .map(|(name, net)| json!({"net": name, "marking": initial_marking(net).unwrap()}))
        .collect();

    let firings: Vec<Value> = firings()
        .into_iter()
        .map(|x| {
            let expect = match x.expect {
                None => json!({"valid": true}),
                Some((kind, at)) => json!({"valid": false, "violation": kind, "at": at}),
            };
            json!({
                "name": x.name, "note": x.note, "net": x.net, "transition": x.transition,
                "bindings": x.bindings, "marking_in": x.marking_in, "marking_out": x.marking_out,
                "expect": expect,
            })
        })
        .collect();

    let doc = json!({
        "about": "pflow CEL validation conformance vectors. Committed byte for byte in pflow-rs \
                  (crates/pflow-cel/testdata) and go-pflow (cel/testdata); both test suites pin its \
                  sha256. Generated by pflow-rs: cargo run -p pflow-cel --example gen_conformance. \
                  A firing is valid iff (a) marking_in enables the transition, (b) its guard, in CEL, \
                  holds over marking_in and the bindings, and (c) marking_out is marking_in plus the \
                  transition's effect. Absent places and map entries hold their type's zero value. \
                  `guards` is the CEL text each implementation must write, byte for byte.",
        "version": 1,
        "nets": net_map,
        "guards": guards,
        "initial_markings": initial,
        "firings": firings,
    });
    println!("{}", serde_json::to_string_pretty(&doc).unwrap());
}
