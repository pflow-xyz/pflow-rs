//! The token standards: ERC-20, -721, -1155 (as cores other standards
//! reuse) and the extensions ERC-2612, -1363, -4907, -5192.

use super::acl_mixins::{access_control, MINTER_ROLE, MINTER_ROLE_ID};
use super::build::{eip, oz, B, P};
use super::Standard;
use crate::schema::BindingSource;

const MINT: &str = "onlyRole(MINTER_ROLE)";

const GO_PFLOW: &str = "go-pflow examples/erc @2a9a0e5b (MIT)";
const BITWRAP: &str = "bitwrap-io erc/ @eac38b19 (MIT)";

fn erc20r(term: &str) -> String {
    eip(20, term)
}

fn oz20(contract: &str, member: &str) -> String {
    oz("token/ERC20", contract, member)
}

/// Which optional parts an ERC-20 core has.
pub struct Erc20Opts {
    /// `mint(to, amount)` under this access modifier.
    pub mint: Option<&'static str>,
    /// ERC20Burnable's `burn(value)`.
    pub burn: bool,
    /// go-pflow's `conservation` and `non_negative` constraints (a
    /// composite whose supply also counts other places states its own).
    pub constraints: bool,
}

/// The ERC-20 places and actions, names prefixed by `p`. Returns nothing:
/// the names are `p.n("balances")`, `p.n("allowances")`,
/// `p.n("totalSupply")`.
pub fn erc20_core(b: &mut B, p: P, o: Erc20Opts) {
    let (bal, alw, sup) = (p.n("balances"), p.n("allowances"), p.n("totalSupply"));
    let (transfer_ev, approval_ev) = (p.ev("Transfer"), p.ev("Approval"));
    b.place(&sup, "uint256", true, None);
    b.place(&bal, "map[address]uint256", true, None);
    b.place(&alw, "map[address]map[address]uint256", true, None);
    if p.0.is_empty() {
        // IERC20Metadata, as OZ's ERC20 constructor(name_, symbol_).
        b.const_view("name", "string", "name");
        b.const_view("symbol", "string", "symbol");
        b.const_view("decimals", "uint8", "decimals");
    }

    // transfer(to, value): from is the caller.
    erc20_transfer(b, p, &p.n("transfer"), "");
    // approve(spender, value): sets the allowance; current pins its old value.
    erc20_approve(b, p, &p.n("approve"), "");
    // transferFrom(from, to, value): spends the caller's allowance.
    erc20_transfer_from(b, p, &p.n("transferFrom"), "");

    if let Some(access) = o.mint {
        let t = p.n("mint");
        b.action(&t, access, "to != address(0)", &transfer_ev);
        b.eb(
            &t,
            &[("from", "address(0)"), ("to", "to"), ("value", "amount")],
        );
        b.err(&t, 1, "ERC20InvalidReceiver", &["to"]);
        b.arc(&t, &bal, &["to"], "amount");
        b.arc(&t, &sup, &[], "amount");
        b.r("transition", &t, oz20("ERC20", "_mint-address-uint256-"));
    }
    if o.burn {
        let t = p.n("burn");
        b.action(&t, "", &format!("{bal}[caller] >= value"), &transfer_ev);
        b.eb(
            &t,
            &[("from", "caller"), ("to", "address(0)"), ("value", "value")],
        );
        b.err(
            &t,
            1,
            "ERC20InsufficientBalance",
            &["caller", &format!("{bal}[caller]"), "value"],
        );
        b.arc(&bal, &t, &["caller"], "value");
        b.arc(&sup, &t, &[], "value");
        b.r("transition", &t, oz20("ERC20Burnable", "burn-uint256-"));
    }
    b.event(
        &transfer_ev,
        &[
            ("from", "address", true),
            ("to", "address", true),
            ("value", "uint256", false),
        ],
    );
    b.event(
        &approval_ev,
        &[
            ("owner", "address", true),
            ("spender", "address", true),
            ("value", "uint256", false),
        ],
    );
    b.error(
        "ERC20InsufficientBalance",
        &[
            ("sender", "address"),
            ("balance", "uint256"),
            ("needed", "uint256"),
        ],
    );
    b.error("ERC20InvalidReceiver", &[("receiver", "address")]);
    b.error("ERC20InvalidSender", &[("sender", "address")]);
    b.error("ERC20InvalidSpender", &[("spender", "address")]);
    b.error("ERC20InvalidApprover", &[("approver", "address")]);
    b.error(
        "ERC20InsufficientAllowance",
        &[
            ("spender", "address"),
            ("allowance", "uint256"),
            ("needed", "uint256"),
        ],
    );
    if o.constraints {
        b.constraint(&p.n("conservation"), &format!("sum({bal}) == {sup}"));
        b.constraint(&p.n("non_negative"), &format!("forall a: {bal}[a] >= 0"));
    }
    b.r("place", &bal, erc20r("balanceof"))
        .r("place", &bal, oz20("ERC20", "balanceOf-address-"))
        .r("place", &alw, erc20r("allowance"))
        .r("place", &alw, oz20("ERC20", "allowance-address-address-"))
        .r("place", &sup, erc20r("totalsupply"))
        .r("place", &sup, oz20("ERC20", "totalSupply--"))
        .r("event", &transfer_ev, erc20r("transfer-1"))
        .r("event", &approval_ev, erc20r("approval"));
}

/// An ERC-20 transfer from the caller, with `extra` conjoined to the guard
/// (ERC-1363's `receiverAccepted`).
fn erc20_transfer(b: &mut B, p: P, t: &str, extra: &str) {
    let bal = p.n("balances");
    let g = format!("to != address(0) && {bal}[caller] >= value{extra}");
    b.action(t, "", &g, &p.ev("Transfer"));
    b.eb(t, &[("from", "caller"), ("to", "to"), ("value", "value")]);
    b.err(t, 1, "ERC20InvalidReceiver", &["to"]);
    b.err(
        t,
        2,
        "ERC20InsufficientBalance",
        &["caller", &format!("{bal}[caller]"), "value"],
    );
    b.arc(&bal, t, &["caller"], "value");
    b.arc(t, &bal, &["to"], "value");
    b.r("transition", t, erc20r("transfer"))
        .r("transition", t, oz20("ERC20", "transfer-address-uint256-"));
}

fn erc20_approve(b: &mut B, p: P, t: &str, extra: &str) {
    let alw = p.n("allowances");
    let g = format!("spender != address(0) && current == {alw}[caller][spender]{extra}");
    b.action(t, "", &g, &p.ev("Approval"));
    b.eb(
        t,
        &[
            ("owner", "caller"),
            ("spender", "spender"),
            ("value", "value"),
        ],
    );
    b.err(t, 1, "ERC20InvalidSpender", &["spender"]);
    b.arc(&alw, t, &["caller", "spender"], "current");
    b.arc(t, &alw, &["caller", "spender"], "value");
    b.r("transition", t, erc20r("approve"))
        .r("transition", t, oz20("ERC20", "approve-address-uint256-"));
}

fn erc20_transfer_from(b: &mut B, p: P, t: &str, extra: &str) {
    let (bal, alw) = (p.n("balances"), p.n("allowances"));
    // OZ order: _spendAllowance (the allowance, then _approve's zero
    // owner) before _transfer (the receiver, then the balance).
    let g = format!(
        "{alw}[from][caller] >= value && from != address(0) && to != address(0) && {bal}[from] >= value{extra}"
    );
    b.action(t, "", &g, &p.ev("Transfer"));
    b.eb(t, &[("from", "from"), ("to", "to"), ("value", "value")]);
    b.err(
        t,
        1,
        "ERC20InsufficientAllowance",
        &["caller", &format!("{alw}[from][caller]"), "value"],
    );
    b.err(t, 2, "ERC20InvalidApprover", &["from"]);
    b.err(t, 3, "ERC20InvalidReceiver", &["to"]);
    b.err(
        t,
        4,
        "ERC20InsufficientBalance",
        &["from", &format!("{bal}[from]"), "value"],
    );
    b.arc(&alw, t, &["from", "caller"], "value");
    b.arc(&bal, t, &["from"], "value");
    b.arc(t, &bal, &["to"], "value");
    b.r("transition", t, erc20r("transferfrom")).r(
        "transition",
        t,
        oz20("ERC20", "transferFrom-address-address-uint256-"),
    );
}

fn minter(b: &mut B) {
    access_control(b, false, &[(MINTER_ROLE, MINTER_ROLE_ID, "minter")]);
}

pub(super) fn erc20() -> Standard {
    let mut b = B::new("ERC20");
    minter(&mut b);
    erc20_core(
        &mut b,
        P(""),
        Erc20Opts {
            mint: Some(MINT),
            burn: true,
            constraints: true,
        },
    );
    b.include("pflow/AccessControl", "roles", "onlyRole");
    b.finish(
        "ERC-20: Token Standard (OpenZeppelin ERC20 + ERC20Burnable, minting by MINTER_ROLE)",
        vec![eip(20, ""), oz20("ERC20", "")],
        &[
            "EIP-20: functions, events",
            "OpenZeppelin Contracts 5.x ERC20, ERC20Burnable, AccessControl wizard preset (MIT): parameter names, errors, minting by MINTER_ROLE",
            BITWRAP,
            GO_PFLOW,
        ],
    )
}

// ---- ERC-721 ----

fn oz721(member: &str) -> String {
    oz("token/ERC721", "ERC721", member)
}

/// Which optional parts an ERC-721 core has.
pub struct Erc721Opts {
    /// `safeMint(to, tokenId)` under this access modifier.
    pub mint: Option<&'static str>,
    /// ERC721Burnable's `burn(tokenId)`.
    pub burn: bool,
}

/// The ERC-721 places and actions, names prefixed by `p`: `owners`,
/// `balances`, `tokenApprovals`, `operatorApprovals`.
pub fn erc721_core(b: &mut B, p: P, o: Erc721Opts) {
    let (own, bal, tap, opa) = (
        p.n("owners"),
        p.n("balances"),
        p.n("tokenApprovals"),
        p.n("operatorApprovals"),
    );
    let (tr_ev, ap_ev, apa_ev) = (p.ev("Transfer"), p.ev("Approval"), p.ev("ApprovalForAll"));
    b.place(&own, "map[uint256]address", true, None);
    b.place(&bal, "map[address]uint256", true, None);
    b.place(&tap, "map[uint256]address", true, None);
    b.place(&opa, "map[address]map[address]bool", true, None);
    if p.0.is_empty() {
        // IERC721Metadata, as OZ's ERC721: tokenURI is the base URI and
        // the decimal id, or "" when there is no base.
        b.const_view("name", "string", "name");
        b.const_view("symbol", "string", "symbol");
        b.genesis("baseURI", "string");
        b.view(crate::schema::View {
            name: "tokenURI".into(),
            params: vec![crate::schema::Param {
                name: "tokenId".into(),
                typ: "uint256".into(),
            }],
            returns: "string".into(),
            value: "concat($baseURI, tokenId)".into(),
            require: format!("{own}[tokenId] != address(0)"),
            error: Some(crate::schema::ClauseError {
                clause: 1,
                error: "ERC721NonexistentToken".into(),
                args: vec!["tokenId".into()],
            }),
        });
        b.interface("IERC721", "0x80ac58cd");
        b.interface("IERC721Metadata", "0x5b5e139f");
    }

    // OZ order: the receiver; then _update's _checkAuthorized against the
    // token's owner (a nonexistent token, then the approval); then the
    // owner is `from`.
    let auth = format!(
        "(caller == {own}[tokenId] || {tap}[tokenId] == caller || {opa}[{own}[tokenId]][caller])"
    );
    for (t, safe) in [
        (p.n("transferFrom"), false),
        (p.n("safeTransferFrom"), true),
    ] {
        let mut g = format!(
            "to != address(0) && {own}[tokenId] != address(0) && {auth} && {own}[tokenId] == from"
        );
        if safe {
            g.push_str(" && receiverAccepted");
        }
        b.action(&t, "", &g, &tr_ev);
        b.err(&t, 1, "ERC721InvalidReceiver", &["to"]);
        b.err(&t, 2, "ERC721NonexistentToken", &["tokenId"]);
        b.err(&t, 3, "ERC721InsufficientApproval", &["caller", "tokenId"]);
        b.err(
            &t,
            4,
            "ERC721IncorrectOwner",
            &["from", "tokenId", &format!("{own}[tokenId]")],
        );
        if safe {
            b.err(&t, 5, "ERC721InvalidReceiver", &["to"]);
        }
        if safe {
            b.bind(
                &t,
                "receiverAccepted",
                "bool",
                BindingSource::Callback,
                "to.code.length == 0 || IERC721Receiver(to).onERC721Received(caller, from, tokenId, data) == IERC721Receiver.onERC721Received.selector",
            );
        }
        b.eb(
            &t,
            &[("from", "from"), ("to", "to"), ("tokenId", "tokenId")],
        );
        b.arc(&own, &t, &["tokenId"], "");
        b.arc(&t, &own, &["tokenId"], "to");
        b.arc(&tap, &t, &["tokenId"], "");
        b.arc(&bal, &t, &["from"], "1");
        b.arc(&t, &bal, &["to"], "1");
        let (eipt, ozt) = if safe {
            (
                "safetransferfrom",
                "safeTransferFrom-address-address-uint256-bytes-",
            )
        } else {
            ("transferfrom", "transferFrom-address-address-uint256-")
        };
        b.r("transition", &t, eip(721, eipt))
            .r("transition", &t, oz721(ozt));
    }

    let t = p.n("approve");
    b.action(
        &t,
        "",
        &format!("{own}[tokenId] != address(0) && ({own}[tokenId] == caller || {opa}[{own}[tokenId]][caller])"),
        &ap_ev,
    );
    b.eb(
        &t,
        &[
            ("owner", &format!("{own}[tokenId]")),
            ("approved", "to"),
            ("tokenId", "tokenId"),
        ],
    );
    b.err(&t, 1, "ERC721NonexistentToken", &["tokenId"]);
    b.err(&t, 2, "ERC721InvalidApprover", &["caller"]);
    b.arc(&tap, &t, &["tokenId"], "");
    b.arc(&t, &tap, &["tokenId"], "to");
    b.r("transition", &t, eip(721, "approve"))
        .r("transition", &t, oz721("approve-address-uint256-"));

    let t = p.n("setApprovalForAll");
    b.action(&t, "", "operator != address(0)", &apa_ev);
    b.eb(
        &t,
        &[
            ("owner", "caller"),
            ("operator", "operator"),
            ("approved", "approved"),
        ],
    );
    b.err(&t, 1, "ERC721InvalidOperator", &["operator"]);
    b.arc(&opa, &t, &["caller", "operator"], "");
    b.arc(&t, &opa, &["caller", "operator"], "approved");
    b.r("transition", &t, eip(721, "setapprovalforall"))
        .r("transition", &t, oz721("setApprovalForAll-address-bool-"));

    if let Some(access) = o.mint {
        let t = p.n("safeMint");
        b.action(
            &t,
            access,
            &format!("to != address(0) && {own}[tokenId] == address(0) && receiverAccepted"),
            &tr_ev,
        );
        b.bind(
            &t,
            "receiverAccepted",
            "bool",
            BindingSource::Callback,
            "to.code.length == 0 || IERC721Receiver(to).onERC721Received(caller, address(0), tokenId, \"\") == IERC721Receiver.onERC721Received.selector",
        );
        b.eb(
            &t,
            &[("from", "address(0)"), ("to", "to"), ("tokenId", "tokenId")],
        );
        b.err(&t, 1, "ERC721InvalidReceiver", &["to"]);
        b.err(&t, 2, "ERC721InvalidSender", &["address(0)"]);
        b.err(&t, 3, "ERC721InvalidReceiver", &["to"]);
        b.arc(&t, &own, &["tokenId"], "to");
        b.arc(&t, &bal, &["to"], "1");
        b.r("transition", &t, oz721("_safeMint-address-uint256-"));
    }
    if o.burn {
        let t = p.n("burn");
        // ERC721Burnable: _update(address(0), tokenId, caller), whose
        // _checkAuthorized refuses a nonexistent token, then the approval;
        // `from` is the owner the call derives.
        b.action(
            &t,
            "",
            &format!("{own}[tokenId] != address(0) && {auth} && {own}[tokenId] == from"),
            &tr_ev,
        );
        b.err(&t, 1, "ERC721NonexistentToken", &["tokenId"]);
        b.err(&t, 2, "ERC721InsufficientApproval", &["caller", "tokenId"]);
        b.eb(
            &t,
            &[
                ("from", "from"),
                ("to", "address(0)"),
                ("tokenId", "tokenId"),
            ],
        );
        b.arc(&own, &t, &["tokenId"], "");
        b.arc(&tap, &t, &["tokenId"], "");
        b.arc(&bal, &t, &["from"], "1");
        b.r(
            "transition",
            &t,
            oz("token/ERC721", "ERC721Burnable", "burn-uint256-"),
        );
    }
    b.event(
        &tr_ev,
        &[
            ("from", "address", true),
            ("to", "address", true),
            ("tokenId", "uint256", true),
        ],
    );
    b.event(
        &ap_ev,
        &[
            ("owner", "address", true),
            ("approved", "address", true),
            ("tokenId", "uint256", true),
        ],
    );
    b.event(
        &apa_ev,
        &[
            ("owner", "address", true),
            ("operator", "address", true),
            ("approved", "bool", false),
        ],
    );
    for (e, ps) in [
        ("ERC721InvalidOwner", vec![("owner", "address")]),
        ("ERC721NonexistentToken", vec![("tokenId", "uint256")]),
        (
            "ERC721IncorrectOwner",
            vec![
                ("sender", "address"),
                ("tokenId", "uint256"),
                ("owner", "address"),
            ],
        ),
        ("ERC721InvalidSender", vec![("sender", "address")]),
        ("ERC721InvalidReceiver", vec![("receiver", "address")]),
        (
            "ERC721InsufficientApproval",
            vec![("operator", "address"), ("tokenId", "uint256")],
        ),
        ("ERC721InvalidApprover", vec![("approver", "address")]),
        ("ERC721InvalidOperator", vec![("operator", "address")]),
    ] {
        b.error(e, &ps);
    }
    b.constraint(
        &p.n("ownership"),
        &format!("forall t: {own}[t] != address(0) => {bal}[{own}[t]] >= 1"),
    );
    b.constraint(&p.n("supply"), &format!("count({own}) == sum({bal})"));
    b.r("place", &own, eip(721, "ownerof"))
        .r("place", &own, oz721("ownerOf-uint256-"))
        .r("place", &bal, eip(721, "balanceof"))
        .r("place", &bal, oz721("balanceOf-address-"))
        .r("place", &tap, eip(721, "getapproved"))
        .r("place", &tap, oz721("getApproved-uint256-"))
        .r("place", &opa, eip(721, "isapprovedforall"))
        .r("place", &opa, oz721("isApprovedForAll-address-address-"))
        .r("event", &tr_ev, eip(721, "transfer"))
        .r("event", &ap_ev, eip(721, "approval"))
        .r("event", &apa_ev, eip(721, "approvalforall"));
}

fn erc721_base(name: &str) -> B {
    let mut b = B::new(name);
    minter(&mut b);
    erc721_core(
        &mut b,
        P(""),
        Erc721Opts {
            mint: Some(MINT),
            burn: true,
        },
    );
    b
}

const P721: [&str; 4] = [
    "EIP-721: functions, events",
    "OpenZeppelin Contracts 5.x ERC721, ERC721Burnable, AccessControl wizard preset (MIT): parameter names, errors, safeMint by MINTER_ROLE",
    BITWRAP,
    GO_PFLOW,
];

pub(super) fn erc721() -> Standard {
    let mut b = erc721_base("ERC721");
    b.include("pflow/AccessControl", "roles", "onlyRole");
    b.finish(
        "ERC-721: Non-Fungible Token Standard",
        vec![eip(721, ""), oz721("")],
        &P721,
    )
}

// ---- ERC-1155 ----

fn oz1155(contract: &str, member: &str) -> String {
    oz("token/ERC1155", contract, member)
}

/// The ERC-1155 places and actions, names prefixed by `p`: `balances`
/// (`map[uint256]map[address]uint256`), `operatorApprovals`, and the
/// per-id supply (`tokenSupply`, or `p.n("supply")` under a prefix).
pub fn erc1155_core(b: &mut B, p: P, mint: &'static str) {
    let bal = p.n("balances");
    let opa = p.n("operatorApprovals");
    let sup = if p.0.is_empty() {
        "tokenSupply".to_string()
    } else {
        p.n("supply")
    };
    let (ts, tb, apa) = (
        p.ev("TransferSingle"),
        p.ev("TransferBatch"),
        p.ev("ApprovalForAll"),
    );
    b.place(&bal, "map[uint256]map[address]uint256", true, None);
    b.place(&opa, "map[address]map[address]bool", true, None);
    b.place(&sup, "map[uint256]uint256", true, None);
    if p.0.is_empty() {
        // IERC1155MetadataURI, as OZ's ERC1155 constructor(uri_).
        b.genesis("uri", "string");
        b.view(crate::schema::View {
            name: "uri".into(),
            params: vec![crate::schema::Param {
                name: "id".into(),
                typ: "uint256".into(),
            }],
            returns: "string".into(),
            value: "$uri".into(),
            ..Default::default()
        });
        b.interface("IERC1155", "0xd9b67a26");
        b.interface("IERC1155MetadataURI", "0x0e89341c");
    }
    let accept = |b: &mut B, t: &str, batch: bool| {
        let call = if batch {
            "to.code.length == 0 || IERC1155Receiver(to).onERC1155BatchReceived(caller, from, ids, values, data) == IERC1155Receiver.onERC1155BatchReceived.selector"
        } else {
            "to.code.length == 0 || IERC1155Receiver(to).onERC1155Received(caller, from, id, value, data) == IERC1155Receiver.onERC1155Received.selector"
        };
        b.bind(t, "receiverAccepted", "bool", BindingSource::Callback, call);
    };
    let auth = |who: &str| format!("(caller == {who} || {opa}[{who}][caller])");

    let t = p.n("safeTransferFrom");
    b.action(
        &t,
        "",
        &format!("{} && to != address(0) && from != address(0) && {bal}[id][from] >= value && receiverAccepted", auth("from")),
        &ts,
    );
    accept(b, &t, false);
    // OZ order: the operator's approval, then _safeTransferFrom (receiver,
    // sender), _update (balance), the acceptance check.
    b.err(&t, 1, "ERC1155MissingApprovalForAll", &["caller", "from"]);
    b.err(&t, 2, "ERC1155InvalidReceiver", &["to"]);
    b.err(&t, 3, "ERC1155InvalidSender", &["from"]);
    b.err(
        &t,
        4,
        "ERC1155InsufficientBalance",
        &["from", &format!("{bal}[id][from]"), "value", "id"],
    );
    b.err(&t, 5, "ERC1155InvalidReceiver", &["to"]);
    b.eb(
        &t,
        &[
            ("operator", "caller"),
            ("from", "from"),
            ("to", "to"),
            ("id", "id"),
            ("value", "value"),
        ],
    );
    b.arc(&bal, &t, &["id", "from"], "value");
    b.arc(&t, &bal, &["id", "to"], "value");
    b.r("transition", &t, eip(1155, "safetransferfrom"))
        .r(
            "transition",
            &t,
            oz1155(
                "ERC1155",
                "safeTransferFrom-address-address-uint256-uint256-bytes-",
            ),
        );

    let t = p.n("safeBatchTransferFrom");
    b.action(
        &t,
        "",
        &format!("{} && to != address(0) && from != address(0) && len(ids) == len(values) && receiverAccepted", auth("from")),
        &tb,
    );
    accept(b, &t, true);
    b.err(&t, 1, "ERC1155MissingApprovalForAll", &["caller", "from"]);
    b.err(&t, 2, "ERC1155InvalidReceiver", &["to"]);
    b.err(&t, 3, "ERC1155InvalidSender", &["from"]);
    b.err(&t, 4, "ERC1155InvalidArrayLength", &["len(ids)", "len(values)"]);
    b.err(&t, 5, "ERC1155InvalidReceiver", &["to"]);
    b.eb(
        &t,
        &[
            ("operator", "caller"),
            ("from", "from"),
            ("to", "to"),
            ("ids", "ids"),
            ("values", "values"),
        ],
    );
    b.batch_arc(&bal, &t, &["ids", "from"], "values");
    b.batch_arc(&t, &bal, &["ids", "to"], "values");
    b.r("transition", &t, eip(1155, "safebatchtransferfrom"))
        .r(
            "transition",
            &t,
            oz1155(
                "ERC1155",
                "safeBatchTransferFrom-address-address-uint256---uint256---bytes-",
            ),
        );

    let t = p.n("setApprovalForAll");
    b.action(&t, "", "operator != address(0)", &apa);
    b.eb(
        &t,
        &[
            ("account", "caller"),
            ("operator", "operator"),
            ("approved", "approved"),
        ],
    );
    b.err(&t, 1, "ERC1155InvalidOperator", &["operator"]);
    b.arc(&opa, &t, &["caller", "operator"], "");
    b.arc(&t, &opa, &["caller", "operator"], "approved");
    b.r("transition", &t, eip(1155, "setapprovalforall")).r(
        "transition",
        &t,
        oz1155("ERC1155", "setApprovalForAll-address-bool-"),
    );

    let t = p.n("mint");
    b.action(&t, mint, "to != address(0) && receiverAccepted", &ts);
    accept(b, &t, false);
    b.err(&t, 1, "ERC1155InvalidReceiver", &["to"]);
    b.err(&t, 2, "ERC1155InvalidReceiver", &["to"]);
    b.eb(
        &t,
        &[
            ("operator", "caller"),
            ("from", "address(0)"),
            ("to", "to"),
            ("id", "id"),
            ("value", "value"),
        ],
    );
    b.arc(&t, &bal, &["id", "to"], "value");
    b.arc(&t, &sup, &["id"], "value");
    b.r(
        "transition",
        &t,
        oz1155("ERC1155", "_mint-address-uint256-uint256-bytes-"),
    );

    let t = p.n("mintBatch");
    b.action(
        &t,
        mint,
        "to != address(0) && len(ids) == len(values) && receiverAccepted",
        &tb,
    );
    accept(b, &t, true);
    b.err(&t, 1, "ERC1155InvalidReceiver", &["to"]);
    b.err(&t, 2, "ERC1155InvalidArrayLength", &["len(ids)", "len(values)"]);
    b.err(&t, 3, "ERC1155InvalidReceiver", &["to"]);
    b.eb(
        &t,
        &[
            ("operator", "caller"),
            ("from", "address(0)"),
            ("to", "to"),
            ("ids", "ids"),
            ("values", "values"),
        ],
    );
    b.batch_arc(&t, &bal, &["ids", "to"], "values");
    b.batch_arc(&t, &sup, &["ids"], "values");
    b.r(
        "transition",
        &t,
        oz1155("ERC1155", "_mintBatch-address-uint256---uint256---bytes-"),
    );

    let t = p.n("burn");
    b.action(
        &t,
        "",
        &format!(
            "{} && account != address(0) && {bal}[id][account] >= value",
            auth("account")
        ),
        &ts,
    );
    // ERC1155Burnable: the approval, then _burn (sender, balance).
    b.err(&t, 1, "ERC1155MissingApprovalForAll", &["caller", "account"]);
    b.err(&t, 2, "ERC1155InvalidSender", &["account"]);
    b.err(
        &t,
        3,
        "ERC1155InsufficientBalance",
        &["account", &format!("{bal}[id][account]"), "value", "id"],
    );
    b.eb(
        &t,
        &[
            ("operator", "caller"),
            ("from", "account"),
            ("to", "address(0)"),
            ("id", "id"),
            ("value", "value"),
        ],
    );
    b.arc(&bal, &t, &["id", "account"], "value");
    b.arc(&sup, &t, &["id"], "value");
    b.r(
        "transition",
        &t,
        oz1155("ERC1155Burnable", "burn-address-uint256-uint256-"),
    );

    let t = p.n("burnBatch");
    b.action(
        &t,
        "",
        &format!(
            "{} && account != address(0) && len(ids) == len(values)",
            auth("account")
        ),
        &tb,
    );
    b.err(&t, 1, "ERC1155MissingApprovalForAll", &["caller", "account"]);
    b.err(&t, 2, "ERC1155InvalidSender", &["account"]);
    b.err(&t, 3, "ERC1155InvalidArrayLength", &["len(ids)", "len(values)"]);
    b.eb(
        &t,
        &[
            ("operator", "caller"),
            ("from", "account"),
            ("to", "address(0)"),
            ("ids", "ids"),
            ("values", "values"),
        ],
    );
    b.batch_arc(&bal, &t, &["ids", "account"], "values");
    b.batch_arc(&sup, &t, &["ids"], "values");
    b.r(
        "transition",
        &t,
        oz1155("ERC1155Burnable", "burnBatch-address-uint256---uint256---"),
    );

    b.event(
        &ts,
        &[
            ("operator", "address", true),
            ("from", "address", true),
            ("to", "address", true),
            ("id", "uint256", false),
            ("value", "uint256", false),
        ],
    );
    b.event(
        &tb,
        &[
            ("operator", "address", true),
            ("from", "address", true),
            ("to", "address", true),
            ("ids", "uint256[]", false),
            ("values", "uint256[]", false),
        ],
    );
    b.event(
        &apa,
        &[
            ("account", "address", true),
            ("operator", "address", true),
            ("approved", "bool", false),
        ],
    );
    for (e, ps) in [
        (
            "ERC1155InsufficientBalance",
            vec![
                ("sender", "address"),
                ("balance", "uint256"),
                ("needed", "uint256"),
                ("tokenId", "uint256"),
            ],
        ),
        ("ERC1155InvalidSender", vec![("sender", "address")]),
        ("ERC1155InvalidReceiver", vec![("receiver", "address")]),
        (
            "ERC1155MissingApprovalForAll",
            vec![("operator", "address"), ("owner", "address")],
        ),
        ("ERC1155InvalidOperator", vec![("operator", "address")]),
        (
            "ERC1155InvalidArrayLength",
            vec![("idsLength", "uint256"), ("valuesLength", "uint256")],
        ),
    ] {
        b.error(e, &ps);
    }
    b.constraint(
        &p.n("tokenSupply"),
        &format!("forall t: sum({bal}[t]) == {sup}[t]"),
    );
    b.r("place", &bal, eip(1155, "balanceof"))
        .r(
            "place",
            &bal,
            oz1155("ERC1155", "balanceOf-address-uint256-"),
        )
        .r("place", &opa, eip(1155, "isapprovedforall"))
        .r(
            "place",
            &sup,
            oz1155("ERC1155Supply", "totalSupply-uint256-"),
        )
        .r("event", &ts, eip(1155, "transfersingle"))
        .r("event", &tb, eip(1155, "transferbatch"))
        .r("event", &apa, eip(1155, "approvalforall"));
}

pub(super) fn erc1155() -> Standard {
    let mut b = B::new("ERC1155");
    minter(&mut b);
    erc1155_core(&mut b, P(""), MINT);
    b.include("pflow/AccessControl", "roles", "onlyRole");
    b.finish(
        "ERC-1155: Multi Token Standard",
        vec![eip(1155, ""), oz1155("ERC1155", "")],
        &[
            "EIP-1155: functions, events, receiver acceptance",
            "OpenZeppelin Contracts 5.x ERC1155, ERC1155Burnable, ERC1155Supply, AccessControl wizard preset (MIT): parameter names, errors, minting by MINTER_ROLE",
            BITWRAP,
            GO_PFLOW,
        ],
    )
}

// ---- ERC-20 extensions ----

fn erc20_base(name: &str) -> B {
    let mut b = B::new(name);
    minter(&mut b);
    erc20_core(
        &mut b,
        P(""),
        Erc20Opts {
            mint: Some(MINT),
            burn: true,
            constraints: true,
        },
    );
    b
}

pub(super) fn erc2612() -> Standard {
    let mut b = erc20_base("ERC2612");
    b.place("nonces", "map[address]uint256", true, None);
    b.action(
        "permit",
        "",
        "now <= deadline && signer == owner && owner != address(0) && spender != address(0) && current == allowances[owner][spender]",
        "Approval",
    );
    b.bind(
        "permit",
        "now",
        "uint256",
        BindingSource::Clock,
        "block.timestamp",
    );
    b.bind(
        "permit",
        "signer",
        "address",
        BindingSource::Signature,
        "ecrecover(EIP-712 digest of Permit(owner, spender, value, nonces[owner], deadline), v, r, s), address(0) for a malformed signature or an s in the upper half",
    );
    b.eb(
        "permit",
        &[
            ("owner", "owner"),
            ("spender", "spender"),
            ("value", "value"),
        ],
    );
    b.arc("permit", "nonces", &["owner"], "1");
    b.arc("allowances", "permit", &["owner", "spender"], "current");
    b.arc("permit", "allowances", &["owner", "spender"], "value");
    b.error("ERC2612ExpiredSignature", &[("deadline", "uint256")]);
    b.error(
        "ERC2612InvalidSigner",
        &[("signer", "address"), ("owner", "address")],
    );
    // ERC20Permit: the deadline, the signer, then _approve.
    b.err("permit", 1, "ERC2612ExpiredSignature", &["deadline"]);
    b.err("permit", 2, "ERC2612InvalidSigner", &["signer", "owner"]);
    b.err("permit", 3, "ERC20InvalidApprover", &["owner"]);
    b.err("permit", 4, "ERC20InvalidSpender", &["spender"]);
    b.r("transition", "permit", eip(2612, "specification"))
        .r(
            "transition",
            "permit",
            oz20(
                "ERC20Permit",
                "permit-address-address-uint256-uint256-uint8-bytes32-bytes32-",
            ),
        )
        .r("place", "nonces", eip(2612, "specification"))
        .r("place", "nonces", oz20("ERC20Permit", "nonces-address-"));
    b.part("pflow/ERC20");
    b.include("pflow/AccessControl", "roles", "onlyRole");
    b.finish(
        "ERC-2612: Permit Extension for EIP-20 Signed Approvals",
        vec![eip(2612, ""), oz20("ERC20Permit", "")],
        &[
            "EIP-2612: permit, nonces",
            "OpenZeppelin Contracts 5.x ERC20Permit (MIT): errors",
            "the ERC-20 here (pflow/ERC20)",
        ],
    )
}

pub(super) fn erc1363() -> Standard {
    let mut b = erc20_base("ERC1363");
    let accept = " && receiverAccepted";
    erc20_transfer(&mut b, P(""), "transferAndCall", accept);
    erc20_transfer_from(&mut b, P(""), "transferFromAndCall", accept);
    erc20_approve(&mut b, P(""), "approveAndCall", " && spenderAccepted");
    for (t, from) in [
        ("transferAndCall", "caller"),
        ("transferFromAndCall", "from"),
    ] {
        b.bind(
            t,
            "receiverAccepted",
            "bool",
            BindingSource::Callback,
            &format!("to.code.length > 0 && IERC1363Receiver(to).onTransferReceived(caller, {from}, value, data) == IERC1363Receiver.onTransferReceived.selector"),
        );
    }
    b.bind(
        "approveAndCall",
        "spenderAccepted",
        "bool",
        BindingSource::Callback,
        "spender.code.length > 0 && IERC1363Spender(spender).onApprovalReceived(caller, value, data) == IERC1363Spender.onApprovalReceived.selector",
    );
    b.error(
        "ERC1363TransferFailed",
        &[("receiver", "address"), ("value", "uint256")],
    );
    b.error(
        "ERC1363ApproveFailed",
        &[("spender", "address"), ("value", "uint256")],
    );
    // ERC1363Utils: the receiver or spender hook, after the ERC-20 call.
    b.error("ERC1363InvalidReceiver", &[("receiver", "address")]);
    b.error("ERC1363InvalidSpender", &[("spender", "address")]);
    for t in ["transferAndCall", "transferFromAndCall"] {
        let n = b.clause_count(t);
        b.err(t, n, "ERC1363InvalidReceiver", &["to"]);
    }
    let n = b.clause_count("approveAndCall");
    b.err("approveAndCall", n, "ERC1363InvalidSpender", &["spender"]);
    b.interface("IERC1363", "0xb0202a11");
    // The three call variants cite ERC-1363, not ERC-20's transfer/approve.
    for (t, term) in [
        ("transferAndCall", "transferandcall"),
        ("transferFromAndCall", "transferfromandcall"),
        ("approveAndCall", "approveandcall"),
    ] {
        b.refs.remove(&format!("{}#transition:{t}", b.id));
        b.r("transition", t, eip(1363, term));
    }
    b.part("pflow/ERC20");
    b.include("pflow/AccessControl", "roles", "onlyRole");
    b.finish(
        "ERC-1363: Payable Token",
        vec![eip(1363, "")],
        &[
            "EIP-1363: transferAndCall, transferFromAndCall, approveAndCall and the receiver/spender callbacks",
            "the ERC-20 here (pflow/ERC20)",
        ],
    )
}

// ---- ERC-721 extensions ----

pub(super) fn erc4907() -> Standard {
    let mut b = erc721_base("ERC4907");
    b.place("users", "map[uint256]address", true, None);
    b.place("userExpires", "map[uint256]uint256", true, None);
    b.action(
        "setUser",
        "",
        "owners[tokenId] != address(0) && (owners[tokenId] == caller || tokenApprovals[tokenId] == caller || operatorApprovals[owners[tokenId]][caller]) && currentExpires == userExpires[tokenId]",
        "UpdateUser",
    );
    b.eb(
        "setUser",
        &[
            ("tokenId", "tokenId"),
            ("user", "user"),
            ("expires", "expires"),
        ],
    );
    b.arc("users", "setUser", &["tokenId"], "");
    b.arc("setUser", "users", &["tokenId"], "user");
    b.arc("userExpires", "setUser", &["tokenId"], "currentExpires");
    b.arc("setUser", "userExpires", &["tokenId"], "expires");
    // A transfer or burn clears the user (EIP-4907's reference
    // implementation, _beforeTokenTransfer).
    for t in ["transferFrom", "safeTransferFrom", "burn"] {
        b.and_guard(t, "currentExpires == userExpires[tokenId]");
        b.arc("users", t, &["tokenId"], "");
        b.arc("userExpires", t, &["tokenId"], "currentExpires");
    }
    b.event(
        "UpdateUser",
        &[
            ("tokenId", "uint256", true),
            ("user", "address", true),
            ("expires", "uint64", false),
        ],
    );
    b.constraint(
        "usersOwned",
        "forall t: users[t] != address(0) => owners[t] != address(0)",
    );
    b.interface("IERC4907", "0xad092b5c");
    b.r("transition", "setUser", eip(4907, "interface"))
        .r("place", "users", eip(4907, "interface"))
        .r("place", "userExpires", eip(4907, "interface"))
        .r("event", "UpdateUser", eip(4907, "interface"));
    b.part("pflow/ERC721");
    b.include("pflow/AccessControl", "roles", "onlyRole");
    b.finish(
        "ERC-4907: Rental NFT, an Extension of EIP-721",
        vec![eip(4907, "")],
        &[
            "EIP-4907: setUser, userOf, userExpires, UpdateUser; the reference implementation clears the user on transfer",
            "the ERC-721 here (pflow/ERC721)",
        ],
    )
}

pub(super) fn erc5192() -> Standard {
    let mut b = erc721_base("ERC5192");
    b.place("locked", "map[uint256]bool", true, None);
    b.arc("safeMint", "locked", &["tokenId"], "lock");
    // EIP-5192: "If a token is minted and the status is locked, this event
    // SHOULD be emitted." Nothing unlocks, so Unlocked is not declared.
    b.emit("safeMint", "Locked", "lock", &[("tokenId", "tokenId")]);
    b.interface("IERC5192", "0xb45a3c0e");
    for t in ["transferFrom", "safeTransferFrom"] {
        b.and_guard(t, "!locked[tokenId]");
        let n = b.clause_count(t);
        b.r("clause", &format!("{t}/{n}"), eip(5192, "specification"));
    }
    b.arc("locked", "burn", &["tokenId"], "");
    b.event("Locked", &[("tokenId", "uint256", false)]);
    b.constraint(
        "lockedOwned",
        "forall t: locked[t] => owners[t] != address(0)",
    );
    b.r("place", "locked", eip(5192, "specification"))
        .r("event", "Locked", eip(5192, "specification"));
    b.part("pflow/ERC721");
    b.include("pflow/AccessControl", "roles", "onlyRole");
    b.finish(
        "ERC-5192: Minimal Soulbound NFTs",
        vec![eip(5192, "")],
        &[
            "EIP-5192: locked(tokenId), Locked; transfers of a locked token revert. safeMint(to, tokenId, lock) sets the lock once and for good and emits Locked when it locks; there is no unlock action, so Unlocked is not declared and a locked token is soulbound",
            "the ERC-721 here (pflow/ERC721)",
        ],
    )
}
