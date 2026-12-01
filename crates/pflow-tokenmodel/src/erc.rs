//! ERC token standards as token-model schemas: the example schemas the
//! contract backends compile, ported from the two public Go sources.
//!
//! - [`go_pflow`]: go-pflow's `examples/erc` (ERC-20, ERC-721, ERC-1155),
//!   the prototype the Solidity generator was first written against.
//! - [`bitwrap`]: bitwrap-io's `erc/` templates, the production set
//!   (adds batch ERC-1155, ERC-4626, ERC-5725 vesting, a ZK poll and a
//!   combined schema) with explicit arc values (`1` for an NFT balance,
//!   `to` for an owner) and event declarations.
//!
//! The bodies are generated from each schema's JSON as Go marshals it, and
//! `tests/erc_schemas.rs` holds them to those JSON files
//! (`tests/fixtures/erc/<origin>/<Name>.schema.json`, written by
//! `scripts/erc-goldens.sh` and pinned in `erc-goldens.lock`), so a schema
//! here is the Go schema, not a retyping of it.
//!
//! These are models as their authors wrote them, faults included: go-pflow's
//! ERC-20 `transfer` has no `caller == from` guard (anyone may move anyone's
//! balance), and bitwrap's ERC-1155 `mintBatch` is not owner-only. A model
//! is the place to fix that, not the code generator.

use crate::schema::{Action, Arc, Constraint, Event, EventParameter, Kind, Schema, State};

fn state(id: &str, kind: Kind, typ: &str, exported: bool, initial: Option<i64>) -> State {
    State {
        id: id.into(),
        kind,
        initial: initial.map(serde_json::Value::from),
        typ: typ.into(),
        exported,
        ..Default::default()
    }
}

fn action(id: &str, guard: &str, event_id: &str) -> Action {
    Action {
        id: id.into(),
        guard: guard.into(),
        event_id: event_id.into(),
        event_bindings: None,
        ..Default::default()
    }
}

fn arc(source: &str, target: &str, keys: &[&str], value: &str) -> Arc {
    Arc {
        source: source.into(),
        target: target.into(),
        keys: keys.iter().map(|k| k.to_string()).collect(),
        value: value.into(),
        ..Default::default()
    }
}

fn event(id: &str, signature: &str, topic: &str, params: &[(&str, &str, bool)]) -> Event {
    Event {
        id: id.into(),
        signature: signature.into(),
        topic: topic.into(),
        parameters: params
            .iter()
            .map(|(name, typ, indexed)| EventParameter {
                name: name.to_string(),
                typ: typ.to_string(),
                indexed: *indexed,
            })
            .collect(),
    }
}

/// Every example schema, as `(origin, name, schema)`, in a fixed order:
/// the set the parity tests and `make verify` run over.
pub fn all() -> Vec<(&'static str, &'static str, Schema)> {
    vec![
        ("go-pflow", "ERC20Token", go_pflow::erc020("ERC20Token")),
        ("go-pflow", "ERC721Token", go_pflow::erc721("ERC721Token")),
        (
            "go-pflow",
            "ERC1155Token",
            go_pflow::erc1155("ERC1155Token"),
        ),
        ("bitwrap", "ERC20", bitwrap::erc020("ERC20")),
        ("bitwrap", "ERC721", bitwrap::erc0721("ERC721")),
        ("bitwrap", "ERC1155", bitwrap::erc01155("ERC1155")),
        ("bitwrap", "ERC4626", bitwrap::erc04626("ERC4626")),
        ("bitwrap", "ERC5725", bitwrap::erc05725("ERC5725")),
        ("bitwrap", "ZKPoll", bitwrap::vote("ZKPoll")),
        ("bitwrap", "Combined", bitwrap::combined("Combined")),
    ]
}

pub mod go_pflow {
    //! go-pflow `examples/erc` at commit 2a9a0e5b (MIT, pflow.xyz).
    use super::*;

    /// ERC-20 fungible token (go-pflow `examples/erc/erc020.go`, `NewERC020`).
    pub fn erc020(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-020:1.0.0".into();
        s.add_state(state("totalSupply", Kind::Data, "uint256", false, None));
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "allowances",
            Kind::Data,
            "map[address]map[address]uint256",
            true,
            None,
        ));
        s.add_action(action(
            "transfer",
            "balances[from] >= amount && to != address(0)",
            "",
        ));
        s.add_action(action("approve", "", ""));
        s.add_action(action(
            "transferFrom",
            "balances[from] >= amount && allowances[from][caller] >= amount",
            "",
        ));
        s.add_action(action("mint", "to != address(0)", ""));
        s.add_action(action("burn", "balances[from] >= amount", ""));
        s.add_arc(arc("balances", "transfer", &["from"], ""));
        s.add_arc(arc("transfer", "balances", &["to"], ""));
        s.add_arc(arc("approve", "allowances", &["owner", "spender"], ""));
        s.add_arc(arc("balances", "transferFrom", &["from"], ""));
        s.add_arc(arc("allowances", "transferFrom", &["from", "caller"], ""));
        s.add_arc(arc("transferFrom", "balances", &["to"], ""));
        s.add_arc(arc("mint", "balances", &["to"], ""));
        s.add_arc(arc("mint", "totalSupply", &[], ""));
        s.add_arc(arc("balances", "burn", &["from"], ""));
        s.add_arc(arc("totalSupply", "burn", &[], ""));
        s.add_constraint(Constraint {
            id: "conservation".into(),
            expr: "sum(balances) == totalSupply".into(),
        });
        s.add_constraint(Constraint {
            id: "non_negative".into(),
            expr: "forall a: balances[a] >= 0".into(),
        });
        s
    }

    /// ERC-721 non-fungible token (go-pflow `examples/erc/erc721.go`, `NewERC721`).
    pub fn erc721(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-721:1.0.0".into();
        s.add_state(state(
            "owners",
            Kind::Data,
            "map[uint256]address",
            true,
            None,
        ));
        s.add_state(state(
            "approved",
            Kind::Data,
            "map[uint256]address",
            false,
            None,
        ));
        s.add_state(state(
            "operators",
            Kind::Data,
            "map[address]map[address]bool",
            false,
            None,
        ));
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[address]uint256",
            false,
            None,
        ));
        s.add_action(action("transferFrom", "owners[tokenId] == from && (caller == from || approved[tokenId] == caller || operators[from][caller])", ""));
        s.add_action(action(
            "approve",
            "owners[tokenId] == caller || operators[owners[tokenId]][caller]",
            "",
        ));
        s.add_action(action("setApprovalForAll", "", ""));
        s.add_action(action("mint", "owners[tokenId] == address(0)", ""));
        s.add_action(action("burn", "owners[tokenId] == caller || approved[tokenId] == caller || operators[owners[tokenId]][caller]", ""));
        s.add_arc(arc("owners", "transferFrom", &["tokenId"], ""));
        s.add_arc(arc("transferFrom", "owners", &["tokenId"], ""));
        s.add_arc(arc("approved", "transferFrom", &["tokenId"], ""));
        s.add_arc(arc("balances", "transferFrom", &["from"], ""));
        s.add_arc(arc("transferFrom", "balances", &["to"], ""));
        s.add_arc(arc("approve", "approved", &["tokenId"], ""));
        s.add_arc(arc(
            "setApprovalForAll",
            "operators",
            &["owner", "operator"],
            "",
        ));
        s.add_arc(arc("mint", "owners", &["tokenId"], ""));
        s.add_arc(arc("mint", "balances", &["to"], ""));
        s.add_arc(arc("owners", "burn", &["tokenId"], ""));
        s.add_arc(arc("balances", "burn", &["from"], ""));
        s.add_constraint(Constraint {
            id: "ownership".into(),
            expr: "forall t: owners[t] != address(0) => balances[owners[t]] >= 1".into(),
        });
        s
    }

    /// ERC-1155 multi-token (go-pflow `examples/erc/erc1155.go`, `NewERC1155`).
    pub fn erc1155(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-1155:1.0.0".into();
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[uint256]map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "operators",
            Kind::Data,
            "map[address]map[address]bool",
            true,
            None,
        ));
        s.add_state(state(
            "tokenSupply",
            Kind::Data,
            "map[uint256]uint256",
            false,
            None,
        ));
        s.add_action(action(
            "safeTransferFrom",
            "balances[tokenId][from] >= amount && (caller == from || operators[from][caller])",
            "",
        ));
        s.add_action(action(
            "safeBatchTransferFrom",
            "caller == from || operators[from][caller]",
            "",
        ));
        s.add_action(action("setApprovalForAll", "", ""));
        s.add_action(action("mint", "", ""));
        s.add_action(action(
            "burn",
            "balances[tokenId][from] >= amount && (caller == from || operators[from][caller])",
            "",
        ));
        s.add_arc(arc(
            "balances",
            "safeTransferFrom",
            &["tokenId", "from"],
            "",
        ));
        s.add_arc(arc("safeTransferFrom", "balances", &["tokenId", "to"], ""));
        s.add_arc(arc(
            "balances",
            "safeBatchTransferFrom",
            &["tokenId", "from"],
            "",
        ));
        s.add_arc(arc(
            "safeBatchTransferFrom",
            "balances",
            &["tokenId", "to"],
            "",
        ));
        s.add_arc(arc(
            "setApprovalForAll",
            "operators",
            &["owner", "operator"],
            "",
        ));
        s.add_arc(arc("mint", "balances", &["tokenId", "to"], ""));
        s.add_arc(arc("mint", "tokenSupply", &["tokenId"], ""));
        s.add_arc(arc("balances", "burn", &["tokenId", "from"], ""));
        s.add_arc(arc("tokenSupply", "burn", &["tokenId"], ""));
        s.add_constraint(Constraint {
            id: "conservation".into(),
            expr: "forall t: sum(balances[t]) == tokenSupply[t]".into(),
        });
        s
    }
}

pub mod bitwrap {
    //! bitwrap-io `erc/` at commit eac38b19 (MIT, Stackdump.com LLC). Fields the
    //! Rust schema has no place for are left out: `merkle_depth` (states),
    //! `roles` and `zk_ops` (actions). None of them changes generated Solidity.
    use super::*;

    /// ERC-20 (bitwrap-io `erc/erc020.go`, `NewERC020`).
    pub fn erc020(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-020:1.0.0".into();
        s.add_state(state("totalSupply", Kind::Data, "uint256", false, None));
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "allowances",
            Kind::Data,
            "map[address]map[address]uint256",
            true,
            None,
        ));
        s.add_action(action(
            "transfer",
            "balances[from] >= amount && to != address(0)",
            "Transfer",
        ));
        s.add_action(action("approve", "", "Approve"));
        s.add_action(action(
            "transferFrom",
            "balances[from] >= amount && allowances[from][caller] >= amount",
            "",
        ));
        s.add_action(action("mint", "to != address(0)", "Mint"));
        s.add_action(action("burn", "balances[from] >= amount", "Burn"));
        s.add_arc(arc("balances", "transfer", &["from"], ""));
        s.add_arc(arc("transfer", "balances", &["to"], ""));
        s.add_arc(arc("approve", "allowances", &["owner", "spender"], ""));
        s.add_arc(arc("balances", "transferFrom", &["from"], ""));
        s.add_arc(arc("allowances", "transferFrom", &["from", "caller"], ""));
        s.add_arc(arc("transferFrom", "balances", &["to"], ""));
        s.add_arc(arc("mint", "balances", &["to"], ""));
        s.add_arc(arc("mint", "totalSupply", &[], ""));
        s.add_arc(arc("balances", "burn", &["from"], ""));
        s.add_arc(arc("totalSupply", "burn", &[], ""));
        s.add_event(event(
            "Transfer",
            "Transfer(uint256,uint256,address,address,uint256)",
            "0x2241a25efee990cbf41182c5b8b2a9e8ff1fcf955ae348d3978a44e371396c36",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("from", "address", true),
                ("to", "address", true),
                ("amount", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Mint",
            "Mint(uint256,uint256,address,uint256)",
            "0xd9ebada3362b7013882590dab065144bb426bd677acedeff7bfe565c01d104f8",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("to", "address", true),
                ("amount", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Burn",
            "Burn(uint256,uint256,address,uint256)",
            "0xf425743f03337ed26b75c5a7d67af831219519d5494ba86024fd56f8270a197f",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("from", "address", true),
                ("amount", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Approve",
            "Approve(uint256,uint256,address,address,uint256)",
            "0x8564182643cdabb02bdf8c75c713ba3ebc123121157e7998f0681b5d20de89aa",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("owner", "address", true),
                ("spender", "address", false),
                ("amount", "uint256", false),
            ],
        ));
        s
    }

    /// ERC-721 (bitwrap-io `erc/erc0721.go`, `NewERC0721`).
    pub fn erc0721(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-0721:1.0.0".into();
        s.add_state(state(
            "owners",
            Kind::Data,
            "map[uint256]address",
            true,
            None,
        ));
        s.add_state(state(
            "approved",
            Kind::Data,
            "map[uint256]address",
            false,
            None,
        ));
        s.add_state(state(
            "operators",
            Kind::Data,
            "map[address]map[address]bool",
            false,
            None,
        ));
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[address]uint256",
            false,
            None,
        ));
        s.add_action(action("transferFrom", "owners[tokenId] == from && (caller == from || approved[tokenId] == caller || operators[from][caller])", "Transfer"));
        s.add_action(action(
            "approve",
            "owners[tokenId] == caller || operators[owners[tokenId]][caller]",
            "Approval",
        ));
        s.add_action(action("setApprovalForAll", "", "ApprovalForAll"));
        s.add_action(action("mint", "owners[tokenId] == address(0)", "Mint"));
        s.add_action(action("burn", "owners[tokenId] == caller || approved[tokenId] == caller || operators[owners[tokenId]][caller]", "Burn"));
        s.add_arc(arc("owners", "transferFrom", &["tokenId"], ""));
        s.add_arc(arc("transferFrom", "owners", &["tokenId"], "to"));
        s.add_arc(arc("approved", "transferFrom", &["tokenId"], ""));
        s.add_arc(arc("balances", "transferFrom", &["from"], "1"));
        s.add_arc(arc("transferFrom", "balances", &["to"], "1"));
        s.add_arc(arc("approve", "approved", &["tokenId"], "to"));
        s.add_arc(arc(
            "setApprovalForAll",
            "operators",
            &["owner", "operator"],
            "isApproved",
        ));
        s.add_arc(arc("mint", "owners", &["tokenId"], "to"));
        s.add_arc(arc("mint", "balances", &["to"], "1"));
        s.add_arc(arc("owners", "burn", &["tokenId"], ""));
        s.add_arc(arc("balances", "burn", &["from"], "1"));
        s.add_event(event(
            "Transfer",
            "Transfer(uint256,uint256,address,address,uint256)",
            "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("from", "address", true),
                ("to", "address", true),
                ("tokenId", "uint256", true),
            ],
        ));
        s.add_event(event(
            "Approval",
            "Approval(uint256,uint256,address,address,uint256)",
            "0x8c5be1e5ebec7d5bd14f71427d1e84f3dd0314c0f7b2291e5b200ac8c7c3b925",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("owner", "address", true),
                ("approved", "address", true),
                ("tokenId", "uint256", true),
            ],
        ));
        s.add_event(event(
            "ApprovalForAll",
            "ApprovalForAll(uint256,uint256,address,address,bool)",
            "0x17307eab39ab6107e8899845ad3d59bd9653f200f220920489ca2b5937696c31",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("owner", "address", true),
                ("operator", "address", true),
                ("approved", "bool", false),
            ],
        ));
        s.add_event(event(
            "Mint",
            "Mint(uint256,uint256,address,uint256)",
            "0x4c209b5fc8ad50758f13e2e1088ba56a560dff690a1c6fef26394f4c03821c4f",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("to", "address", true),
                ("tokenId", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Burn",
            "Burn(uint256,uint256,address,uint256)",
            "0xcc16f5dbb4873280815c1ee09dbd06736cffcc184412cf7a71a0fdb75d397ca5",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("from", "address", true),
                ("tokenId", "uint256", false),
            ],
        ));
        s
    }

    /// ERC-1155 with batch actions (bitwrap-io `erc/erc01155.go`, `NewERC01155`).
    pub fn erc01155(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-01155:1.0.0".into();
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[uint256]map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "operators",
            Kind::Data,
            "map[address]map[address]bool",
            false,
            None,
        ));
        s.add_action(action(
            "safeTransferFrom",
            "balances[id][from] >= amount && (caller == from || operators[from][caller])",
            "TransferSingle",
        ));
        s.add_action(action(
            "safeBatchTransferFrom",
            "caller == from || operators[from][caller]",
            "TransferBatch",
        ));
        s.add_action(action("setApprovalForAll", "", "ApprovalForAll"));
        s.add_action(action("mint", "", "Mint"));
        s.add_action(action("mintBatch", "", "MintBatch"));
        s.add_action(action(
            "burn",
            "balances[id][from] >= amount && (caller == from || operators[from][caller])",
            "Burn",
        ));
        s.add_action(action(
            "burnBatch",
            "caller == from || operators[from][caller]",
            "BurnBatch",
        ));
        s.add_arc(arc("balances", "safeTransferFrom", &["id", "from"], ""));
        s.add_arc(arc("safeTransferFrom", "balances", &["id", "to"], ""));
        s.add_arc(arc(
            "balances",
            "safeBatchTransferFrom",
            &["id", "from"],
            "",
        ));
        s.add_arc(arc("safeBatchTransferFrom", "balances", &["id", "to"], ""));
        s.add_arc(arc(
            "setApprovalForAll",
            "operators",
            &["owner", "operator"],
            "isApproved",
        ));
        s.add_arc(arc("mint", "balances", &["id", "to"], ""));
        s.add_arc(arc("mintBatch", "balances", &["id", "to"], ""));
        s.add_arc(arc("balances", "burn", &["id", "from"], ""));
        s.add_arc(arc("balances", "burnBatch", &["id", "from"], ""));
        s.add_event(event(
            "TransferSingle",
            "TransferSingle(uint256,uint256,address,address,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("operator", "address", true),
                ("from", "address", true),
                ("to", "address", true),
                ("id", "uint256", false),
                ("value", "uint256", false),
            ],
        ));
        s.add_event(event(
            "TransferBatch",
            "TransferBatch(uint256,uint256,address,address,address,uint256[],uint256[])",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("operator", "address", true),
                ("from", "address", true),
                ("to", "address", true),
                ("ids", "uint256[]", false),
                ("values", "uint256[]", false),
            ],
        ));
        s.add_event(event(
            "ApprovalForAll",
            "ApprovalForAll(uint256,uint256,address,address,bool)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("account", "address", true),
                ("operator", "address", true),
                ("approved", "bool", false),
            ],
        ));
        s.add_event(event(
            "Mint",
            "Mint(uint256,uint256,address,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("operator", "address", true),
                ("to", "address", true),
                ("id", "uint256", false),
                ("value", "uint256", false),
            ],
        ));
        s.add_event(event(
            "MintBatch",
            "MintBatch(uint256,uint256,address,address,uint256[],uint256[])",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("operator", "address", true),
                ("to", "address", true),
                ("ids", "uint256[]", false),
                ("values", "uint256[]", false),
            ],
        ));
        s.add_event(event(
            "Burn",
            "Burn(uint256,uint256,address,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("operator", "address", true),
                ("from", "address", true),
                ("id", "uint256", false),
                ("value", "uint256", false),
            ],
        ));
        s.add_event(event(
            "BurnBatch",
            "BurnBatch(uint256,uint256,address,address,uint256[],uint256[])",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("operator", "address", true),
                ("from", "address", true),
                ("ids", "uint256[]", false),
                ("values", "uint256[]", false),
            ],
        ));
        s
    }

    /// ERC-4626 tokenized vault (bitwrap-io `erc/erc04626.go`, `NewERC04626`).
    pub fn erc04626(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-04626:1.0.0".into();
        s.add_state(state("asset", Kind::Data, "address", false, None));
        s.add_state(state("totalAssets", Kind::Data, "uint256", false, None));
        s.add_state(state("totalShares", Kind::Data, "uint256", false, None));
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[address]uint256",
            false,
            None,
        ));
        s.add_state(state(
            "assetBalances",
            Kind::Data,
            "map[address]uint256",
            false,
            None,
        ));
        s.add_action(action(
            "deposit",
            "assets > 0 && receiver != address(0)",
            "Deposit",
        ));
        s.add_action(action(
            "mint",
            "shares > 0 && receiver != address(0)",
            "Mint",
        ));
        s.add_action(action(
            "withdraw",
            "assets > 0 && assets <= maxWithdraw(owner) && receiver != address(0)",
            "Withdraw",
        ));
        s.add_action(action(
            "redeem",
            "shares > 0 && shares <= maxRedeem(owner) && receiver != address(0)",
            "Redeem",
        ));
        s.add_action(action("harvest", "yieldAmount > 0", "Harvest"));
        s.add_arc(arc("assetBalances", "deposit", &["caller"], "assets"));
        s.add_arc(arc("deposit", "totalAssets", &[], "assets"));
        s.add_arc(arc("deposit", "balances", &["receiver"], "shares"));
        s.add_arc(arc("deposit", "totalShares", &[], "shares"));
        s.add_arc(arc("assetBalances", "mint", &["caller"], "assets"));
        s.add_arc(arc("mint", "totalAssets", &[], "assets"));
        s.add_arc(arc("mint", "balances", &["receiver"], "shares"));
        s.add_arc(arc("mint", "totalShares", &[], "shares"));
        s.add_arc(arc("balances", "withdraw", &["owner"], "shares"));
        s.add_arc(arc("totalShares", "withdraw", &[], "shares"));
        s.add_arc(arc("totalAssets", "withdraw", &[], "assets"));
        s.add_arc(arc("withdraw", "assetBalances", &["receiver"], "assets"));
        s.add_arc(arc("balances", "redeem", &["owner"], "shares"));
        s.add_arc(arc("totalShares", "redeem", &[], "shares"));
        s.add_arc(arc("totalAssets", "redeem", &[], "assets"));
        s.add_arc(arc("redeem", "assetBalances", &["receiver"], "assets"));
        s.add_arc(arc("harvest", "totalAssets", &[], "yieldAmount"));
        s.add_event(event(
            "Deposit",
            "Deposit(uint256,uint256,address,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("sender", "address", true),
                ("owner", "address", true),
                ("assets", "uint256", false),
                ("shares", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Mint",
            "Mint(uint256,uint256,address,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("sender", "address", true),
                ("owner", "address", true),
                ("assets", "uint256", false),
                ("shares", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Withdraw",
            "Withdraw(uint256,uint256,address,address,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("sender", "address", true),
                ("receiver", "address", true),
                ("owner", "address", true),
                ("assets", "uint256", false),
                ("shares", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Redeem",
            "Redeem(uint256,uint256,address,address,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("sender", "address", true),
                ("receiver", "address", true),
                ("owner", "address", true),
                ("assets", "uint256", false),
                ("shares", "uint256", false),
            ],
        ));
        s.add_event(event(
            "Harvest",
            "Harvest(uint256,uint256,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("yieldAmount", "uint256", false),
                ("totalAssets", "uint256", false),
            ],
        ));
        s
    }

    /// ERC-5725 transferable vesting NFT (bitwrap-io `erc/erc05725.go`, `NewERC05725`).
    pub fn erc05725(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "ERC-05725:1.0.0".into();
        s.add_state(state("payoutToken", Kind::Data, "address", false, None));
        s.add_state(state(
            "schedules",
            Kind::Data,
            "map[uint256]VestingSchedule",
            false,
            None,
        ));
        s.add_state(state(
            "owners",
            Kind::Data,
            "map[uint256]address",
            false,
            None,
        ));
        s.add_state(state(
            "claimed",
            Kind::Data,
            "map[uint256]uint256",
            false,
            None,
        ));
        s.add_state(state(
            "creators",
            Kind::Data,
            "map[uint256]address",
            false,
            None,
        ));
        s.add_state(state("totalLocked", Kind::Data, "uint256", false, None));
        s.add_state(state("nextTokenId", Kind::Data, "uint256", false, Some(1)));
        s.add_action(action(
            "create",
            "total > 0 && end > start && beneficiary != address(0)",
            "VestCreate",
        ));
        s.add_action(action(
            "claim",
            "vestedAmount(tokenId) > claimed[tokenId]",
            "VestClaim",
        ));
        s.add_action(action(
            "transfer",
            "owners[tokenId] == from && to != address(0)",
            "VestTransfer",
        ));
        s.add_action(action("revoke", "creators[tokenId] == caller && schedules[tokenId].revocable && schedules[tokenId].revokedAt == 0", "VestRevoke"));
        s.add_action(action(
            "burn",
            "owners[tokenId] == caller && claimed[tokenId] >= schedules[tokenId].total",
            "VestBurn",
        ));
        s.add_arc(arc("create", "schedules", &["tokenId"], "schedule"));
        s.add_arc(arc("create", "owners", &["tokenId"], "beneficiary"));
        s.add_arc(arc("create", "creators", &["tokenId"], "caller"));
        s.add_arc(arc("create", "totalLocked", &[], "total"));
        s.add_arc(arc("nextTokenId", "create", &[], ""));
        s.add_arc(arc("create", "nextTokenId", &[], ""));
        s.add_arc(arc("schedules", "claim", &["tokenId"], ""));
        s.add_arc(arc("claimed", "claim", &["tokenId"], ""));
        s.add_arc(arc("claim", "claimed", &["tokenId"], "claimAmount"));
        s.add_arc(arc("totalLocked", "claim", &[], "claimAmount"));
        s.add_arc(arc("owners", "transfer", &["tokenId"], ""));
        s.add_arc(arc("transfer", "owners", &["tokenId"], "to"));
        s.add_arc(arc("schedules", "revoke", &["tokenId"], ""));
        s.add_arc(arc("revoke", "schedules", &["tokenId"], "schedule"));
        s.add_arc(arc("totalLocked", "revoke", &[], "unvestedAmount"));
        s.add_arc(arc("owners", "burn", &["tokenId"], ""));
        s.add_arc(arc("schedules", "burn", &["tokenId"], ""));
        s.add_arc(arc("claimed", "burn", &["tokenId"], ""));
        s.add_arc(arc("creators", "burn", &["tokenId"], ""));
        s.add_event(event(
            "VestCreate",
            "VestCreate(uint256,uint256,address,address,uint256,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("caller", "address", true),
                ("beneficiary", "address", false),
                ("tokenId", "uint256", false),
                ("nftAmount", "uint256", false),
                ("total", "uint256", false),
            ],
        ));
        s.add_event(event(
            "VestClaim",
            "VestClaim(uint256,uint256,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("caller", "address", true),
                ("tokenId", "uint256", false),
                ("claimAmount", "uint256", false),
            ],
        ));
        s.add_event(event(
            "VestTransfer",
            "VestTransfer(uint256,uint256,uint256,address,address)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("tokenId", "uint256", true),
                ("from", "address", true),
                ("to", "address", true),
            ],
        ));
        s.add_event(event(
            "VestRevoke",
            "VestRevoke(uint256,uint256,uint256,address,uint256,uint256)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("tokenId", "uint256", true),
                ("revoker", "address", true),
                ("revokedAmount", "uint256", false),
                ("revokedAt", "uint256", false),
            ],
        ));
        s.add_event(event(
            "VestBurn",
            "VestBurn(uint256,uint256,uint256,address)",
            "",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("tokenId", "uint256", true),
                ("owner", "address", true),
            ],
        ));
        s
    }

    /// ZK poll with Groth16-verified secret ballots (bitwrap-io `erc/vote.go`, `NewVote`).
    pub fn vote(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "Vote:1.0.0".into();
        s.add_state(state(
            "voterRegistry",
            Kind::Data,
            "map[uint256]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "nullifiers",
            Kind::Data,
            "map[uint256]bool",
            true,
            None,
        ));
        s.add_state(state(
            "tallies",
            Kind::Data,
            "map[uint256]uint256",
            true,
            None,
        ));
        s.add_state(state("pollConfig", Kind::Data, "uint256", false, None));
        s.add_state(state("registrySlots", Kind::Token, "int", false, None));
        s.add_action(action("createPoll", "pollConfig == 0", "PollCreated"));
        s.add_action(action("registerVoter", "", ""));
        s.add_action(action(
            "castVote",
            "pollConfig == 1 && nullifiers[nullifier] == false",
            "VoteCast",
        ));
        s.add_action(action("closePoll", "pollConfig == 1", "PollClosed"));
        s.add_arc(arc("castVote", "tallies", &["choice"], "weight"));
        s.add_arc(arc("castVote", "nullifiers", &["nullifier"], "weight"));
        s.add_arc(arc("registerVoter", "registrySlots", &[], ""));
        s.add_arc(arc("registrySlots", "castVote", &[], ""));
        s.add_event(event(
            "PollCreated",
            "PollCreated(uint256,uint256,uint256)",
            "0x1c9c94bf784c3abe5ad5e8f368e489aad039ae0b4efcf53f28d01c8e1f8e0e4a",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("pollId", "uint256", true),
            ],
        ));
        s.add_event(event(
            "VoteCast",
            "VoteCast(uint256,uint256,uint256,uint256)",
            "0x3a4d2e8dd6e4076b2f2e9e3b6dbde64e1df44c23e6f5c4e8b19a76c38d4f1b2d",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("nullifier", "uint256", true),
                ("choice", "uint256", false),
            ],
        ));
        s.add_event(event(
            "PollClosed",
            "PollClosed(uint256,uint256,uint256)",
            "0x5e2f8a95e5b3c6d7e8f9a0b1c2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b9c0d1",
            &[
                ("epoch", "uint256", false),
                ("seq", "uint256", false),
                ("pollId", "uint256", true),
            ],
        ));
        s
    }

    /// ERC-20 + ERC-1155 + ERC-4626 + ERC-5725 in one schema (bitwrap-io `erc/combined.go`, `NewCombinedERC`).
    pub fn combined(name: &str) -> Schema {
        let mut s = Schema::new(name);
        s.version = "Combined:1.0.0".into();
        s.add_state(state("totalSupply", Kind::Data, "uint256", false, None));
        s.add_state(state(
            "balances",
            Kind::Data,
            "map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "allowances",
            Kind::Data,
            "map[address]map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "operators",
            Kind::Data,
            "map[address]map[address]bool",
            true,
            None,
        ));
        s.add_state(state(
            "tokenBalances",
            Kind::Data,
            "map[uint256]map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "tokenSupply",
            Kind::Data,
            "map[uint256]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "tokenApproved",
            Kind::Data,
            "map[uint256]address",
            true,
            None,
        ));
        s.add_state(state(
            "vaultTotalAssets",
            Kind::Data,
            "uint256",
            false,
            None,
        ));
        s.add_state(state(
            "vaultTotalShares",
            Kind::Data,
            "uint256",
            false,
            None,
        ));
        s.add_state(state(
            "vaultShares",
            Kind::Data,
            "map[address]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "vestSchedules",
            Kind::Data,
            "map[uint256]VestingSchedule",
            true,
            None,
        ));
        s.add_state(state(
            "vestClaimed",
            Kind::Data,
            "map[uint256]uint256",
            true,
            None,
        ));
        s.add_state(state(
            "vestCreators",
            Kind::Data,
            "map[uint256]address",
            true,
            None,
        ));
        s.add_state(state("vestTotalLocked", Kind::Data, "uint256", false, None));
        s.add_action(action(
            "transfer",
            "balances[from] >= amount && to != address(0)",
            "",
        ));
        s.add_action(action("approve", "amount <= totalSupply", ""));
        s.add_action(action(
            "transferFrom",
            "balances[from] >= amount && allowances[from][caller] >= amount",
            "",
        ));
        s.add_action(action("mint", "to != address(0)", ""));
        s.add_action(action("burn", "balances[from] >= amount", ""));
        s.add_action(action("tokenMint", "to != address(0)", ""));
        s.add_action(action(
            "tokenBurn",
            "caller == from || operators[from][caller] || tokenApproved[id] == caller",
            "",
        ));
        s.add_action(action(
            "tokenTransfer",
            "caller == from || operators[from][caller] || tokenApproved[id] == caller",
            "",
        ));
        s.add_action(action("tokenApprove", "", ""));
        s.add_action(action("setApprovalForAll", "", ""));
        s.add_action(action("tokenMintBatch", "to != address(0)", ""));
        s.add_action(action(
            "tokenBurnBatch",
            "caller == from || operators[from][caller]",
            "",
        ));
        s.add_action(action(
            "tokenTransferBatch",
            "caller == from || operators[from][caller]",
            "",
        ));
        s.add_action(action("vaultDeposit", "", ""));
        s.add_action(action("vaultMint", "", ""));
        s.add_action(action("vaultWithdraw", "", ""));
        s.add_action(action("vaultRedeem", "", ""));
        s.add_action(action("vaultHarvest", "", ""));
        s.add_action(action("vestCreate", "", ""));
        s.add_action(action("vestClaim", "", ""));
        s.add_action(action("vestRevoke", "", ""));
        s.add_action(action("vestBurn", "", ""));
        s.add_arc(arc("balances", "transfer", &["from"], ""));
        s.add_arc(arc("transfer", "balances", &["to"], ""));
        s.add_arc(arc("approve", "allowances", &["owner", "spender"], ""));
        s.add_arc(arc("balances", "transferFrom", &["from"], ""));
        s.add_arc(arc("allowances", "transferFrom", &["from", "caller"], ""));
        s.add_arc(arc("transferFrom", "balances", &["to"], ""));
        s.add_arc(arc("mint", "balances", &["to"], ""));
        s.add_arc(arc("mint", "totalSupply", &[], ""));
        s.add_arc(arc("balances", "burn", &["from"], ""));
        s.add_arc(arc("totalSupply", "burn", &[], ""));
        s.add_arc(arc("tokenMint", "tokenBalances", &["id", "to"], "amount"));
        s.add_arc(arc("tokenMint", "tokenSupply", &["id"], "amount"));
        s.add_arc(arc("tokenBalances", "tokenBurn", &["id", "from"], "amount"));
        s.add_arc(arc("tokenSupply", "tokenBurn", &["id"], "amount"));
        s.add_arc(arc(
            "tokenBalances",
            "tokenTransfer",
            &["id", "from"],
            "amount",
        ));
        s.add_arc(arc(
            "tokenTransfer",
            "tokenBalances",
            &["id", "to"],
            "amount",
        ));
        s.add_arc(arc("tokenApprove", "tokenApproved", &["id"], "to"));
        s.add_arc(arc(
            "setApprovalForAll",
            "operators",
            &["owner", "operator"],
            "approved",
        ));
        s.add_arc(arc("balances", "vaultDeposit", &["caller"], "assets"));
        s.add_arc(arc("vaultDeposit", "vaultTotalAssets", &[], "assets"));
        s.add_arc(arc("vaultDeposit", "vaultTotalShares", &[], "shares"));
        s.add_arc(arc("vaultDeposit", "vaultShares", &["receiver"], "shares"));
        s.add_arc(arc("vaultTotalAssets", "vaultWithdraw", &[], "assets"));
        s.add_arc(arc("vaultTotalShares", "vaultWithdraw", &[], "shares"));
        s.add_arc(arc("vaultShares", "vaultWithdraw", &["owner"], "shares"));
        s.add_arc(arc("vaultWithdraw", "balances", &["receiver"], "assets"));
        s.add_arc(arc("vaultTotalAssets", "vaultRedeem", &[], "assets"));
        s.add_arc(arc("vaultTotalShares", "vaultRedeem", &[], "shares"));
        s.add_arc(arc("vaultShares", "vaultRedeem", &["owner"], "shares"));
        s.add_arc(arc("vaultRedeem", "balances", &["receiver"], "assets"));
        s.add_arc(arc("vaultHarvest", "vaultTotalAssets", &[], "yieldAmount"));
        s.add_arc(arc("balances", "vestCreate", &["caller"], "total"));
        s.add_arc(arc("vestCreate", "vestSchedules", &["tokenId"], ""));
        s.add_arc(arc(
            "vestCreate",
            "tokenBalances",
            &["tokenId", "beneficiary"],
            "nftAmount",
        ));
        s.add_arc(arc("vestCreate", "tokenSupply", &["tokenId"], "nftAmount"));
        s.add_arc(arc("vestCreate", "vestCreators", &["tokenId"], "caller"));
        s.add_arc(arc("vestCreate", "vestTotalLocked", &[], "total"));
        s.add_arc(arc("vestClaim", "vestClaimed", &["tokenId"], "claimAmount"));
        s.add_arc(arc("vestTotalLocked", "vestClaim", &[], "claimAmount"));
        s.add_arc(arc("vestClaim", "balances", &["caller"], "claimAmount"));
        s.add_arc(arc("vestSchedules", "vestRevoke", &["tokenId"], ""));
        s.add_arc(arc("vestTotalLocked", "vestRevoke", &[], "unvestedAmount"));
        s.add_arc(arc("vestRevoke", "balances", &["caller"], "unvestedAmount"));
        s.add_arc(arc(
            "tokenBalances",
            "vestRevoke",
            &["tokenId", "owner"],
            "nftAmount",
        ));
        s.add_arc(arc("tokenSupply", "vestRevoke", &["tokenId"], "nftAmount"));
        s.add_arc(arc(
            "tokenBalances",
            "vestBurn",
            &["tokenId", "owner"],
            "nftAmount",
        ));
        s.add_arc(arc("tokenSupply", "vestBurn", &["tokenId"], "nftAmount"));
        s.add_arc(arc("vestSchedules", "vestBurn", &["tokenId"], ""));
        s.add_constraint(Constraint {
            id: "fungibleConservation".into(),
            expr: "sum(\"balances\") + vaultTotalAssets + vestTotalLocked == totalSupply".into(),
        });
        s.add_constraint(Constraint {
            id: "vaultSharesConservation".into(),
            expr: "sum(\"vaultShares\") == vaultTotalShares".into(),
        });
        s.add_constraint(Constraint {
            id: "tokenSupplyConservation".into(),
            expr: "forall id: sum(\"tokenBalances\") == tokenSupply[id]".into(),
        });
        s
    }
}
