//! ERC-4626 (tokenized vault) and ERC-5725 (transferable vesting NFT), as
//! cores the Combined schema reuses.

use serde_json::json;

use super::acl_mixins::ownable;
use super::build::{eip, oz, B, P};
use super::tokens::{erc20_core, erc721_core, Erc20Opts, Erc721Opts};
use super::Standard;
use crate::schema::BindingSource;

const BITWRAP: &str = "bitwrap-io erc/ @eac38b19 (MIT)";

fn oz4626(member: &str) -> String {
    oz("token/ERC20", "ERC4626", member)
}

/// Where a vault's underlying asset lives and who may add yield.
pub struct VaultOpts {
    /// The asset balances of accounts outside the vault.
    pub asset_balances: String,
    /// The asset's total supply, which yield increases.
    pub asset_supply: String,
    /// Access modifier of `harvest` (yield accrual).
    pub harvest: &'static str,
    /// `fundAssets(to, assets)` under this modifier: the asset's source in a
    /// standalone vault, whose asset token is outside the net.
    pub faucet: Option<&'static str>,
}

/// An ERC-4626 vault whose shares are the ERC-20 core under prefix `p`
/// (`balances`, `allowances`, `totalSupply` there) and whose assets are
/// held in `p.n("totalAssets")`.
///
/// Conversions follow OpenZeppelin's ERC4626 with a zero decimals offset:
/// `shares = assets * (totalSupply + 1) / (totalAssets + 1)`, rounded down
/// for deposit and redeem and up for mint and withdraw, so the empty vault
/// has no division by zero. `maxWithdraw` and `maxRedeem` are bindings.
///
/// EIP-4626's `owner` parameter of `withdraw`/`redeem` is `shareOwner`
/// here: `owner` is the Ownable place, and a binding may not shadow a
/// place. A parameter's name is not part of the ABI.
pub fn vault_core(b: &mut B, p: P, o: &VaultOpts) {
    let (bal, alw, sup) = (p.n("balances"), p.n("allowances"), p.n("totalSupply"));
    let ta = p.n("totalAssets");
    let (ab, asup) = (o.asset_balances.as_str(), o.asset_supply.as_str());
    let (dep_ev, wd_ev) = (p.ev("Deposit"), p.ev("Withdraw"));
    b.place(&ta, "uint256", true, None);

    let floor_shares = format!("assets * ({sup} + 1) / ({ta} + 1)");
    let ceil_shares = format!("(assets * ({sup} + 1) + {ta}) / ({ta} + 1)");
    let floor_assets = format!("shares * ({ta} + 1) / ({sup} + 1)");
    let ceil_assets = format!("(shares * ({ta} + 1) + {sup}) / ({sup} + 1)");
    let spend = "((caller == shareOwner && allowanceSpent == 0) || (caller != shareOwner && allowanceSpent == shares))";

    for (t, g, ozt) in [
        (
            p.n("deposit"),
            format!("receiver != address(0) && shares == {floor_shares}"),
            "deposit-uint256-address-",
        ),
        (
            p.n("mint"),
            format!("receiver != address(0) && assets == {ceil_assets}"),
            "mint-uint256-address-",
        ),
    ] {
        b.action(&t, "", &g, &dep_ev);
        b.err(&t, 1, "ERC20InvalidReceiver", &["receiver"]);
        b.eb(
            &t,
            &[
                ("sender", "caller"),
                ("owner", "receiver"),
                ("assets", "assets"),
                ("shares", "shares"),
            ],
        );
        b.arc(ab, &t, &["caller"], "assets");
        b.arc(&t, &ta, &[], "assets");
        b.arc(&t, &bal, &["receiver"], "shares");
        b.arc(&t, &sup, &[], "shares");
        b.r("transition", &t, eip(4626, ozt.split('-').next().unwrap()))
            .r("transition", &t, oz4626(ozt));
    }
    for (t, g, bind, call, ozt) in [
        (
            p.n("withdraw"),
            format!("assets <= maxWithdraw && shares == {ceil_shares} && (caller == shareOwner || {alw}[shareOwner][caller] >= shares) && {spend} && receiver != address(0)"),
            "maxWithdraw",
            "maxWithdraw(shareOwner)",
            "withdraw-uint256-address-address-",
        ),
        (
            p.n("redeem"),
            format!("shares <= maxRedeem && assets == {floor_assets} && (caller == shareOwner || {alw}[shareOwner][caller] >= shares) && {spend} && receiver != address(0)"),
            "maxRedeem",
            "maxRedeem(shareOwner)",
            "redeem-uint256-address-address-",
        ),
    ] {
        // OZ order: the max check, the preview, _withdraw's allowance spend
        // (when the caller is not the owner), the burn, and last the asset
        // transfer to the receiver.
        b.action(&t, "", &g, &wd_ev);
        b.bind(&t, bind, "uint256", BindingSource::View, call);
        if bind == "maxWithdraw" {
            b.err(&t, 1, "ERC4626ExceededMaxWithdraw", &["shareOwner", "assets", "maxWithdraw"]);
        } else {
            b.err(&t, 1, "ERC4626ExceededMaxRedeem", &["shareOwner", "shares", "maxRedeem"]);
        }
        b.err(
            &t,
            3,
            "ERC20InsufficientAllowance",
            &["caller", &format!("{alw}[shareOwner][caller]"), "shares"],
        );
        b.err(&t, 5, "ERC20InvalidReceiver", &["receiver"]);
        b.eb(&t, &[("sender", "caller"), ("receiver", "receiver"), ("owner", "shareOwner"), ("assets", "assets"), ("shares", "shares")]);
        b.arc(&alw, &t, &["shareOwner", "caller"], "allowanceSpent");
        b.arc(&bal, &t, &["shareOwner"], "shares");
        b.arc(&sup, &t, &[], "shares");
        b.arc(&ta, &t, &[], "assets");
        b.arc(&t, ab, &["receiver"], "assets");
        b.r("transition", &t, eip(4626, ozt.split('-').next().unwrap()))
            .r("transition", &t, oz4626(ozt));
    }

    let t = p.n("harvest");
    b.action(&t, o.harvest, "", "");
    b.arc(&t, &ta, &[], "assets");
    b.arc(&t, asup, &[], "assets");
    if let Some(access) = o.faucet {
        let t = p.n("fundAssets");
        b.action(&t, access, "to != address(0)", "");
        b.arc(&t, ab, &["to"], "assets");
        b.arc(&t, asup, &[], "assets");
    }
    b.event(
        &dep_ev,
        &[
            ("sender", "address", true),
            ("owner", "address", true),
            ("assets", "uint256", false),
            ("shares", "uint256", false),
        ],
    );
    b.event(
        &wd_ev,
        &[
            ("sender", "address", true),
            ("receiver", "address", true),
            ("owner", "address", true),
            ("assets", "uint256", false),
            ("shares", "uint256", false),
        ],
    );
    b.error(
        "ERC4626ExceededMaxWithdraw",
        &[
            ("owner", "address"),
            ("assets", "uint256"),
            ("max", "uint256"),
        ],
    );
    b.error(
        "ERC4626ExceededMaxRedeem",
        &[
            ("owner", "address"),
            ("shares", "uint256"),
            ("max", "uint256"),
        ],
    );
    b.r("place", &ta, eip(4626, "totalassets"))
        .r("place", &ta, oz4626("totalAssets--"))
        .r("event", &dep_ev, eip(4626, "deposit-1"))
        .r("event", &wd_ev, eip(4626, "withdraw-1"));
}

pub(super) fn erc4626() -> Standard {
    let mut b = B::new("ERC4626");
    ownable(&mut b);
    b.place("assetBalances", "map[address]uint256", true, None);
    b.place("assetSupply", "uint256", true, None);
    erc20_core(
        &mut b,
        P(""),
        Erc20Opts {
            mint: None,
            burn: false,
            constraints: false,
        },
    );
    vault_core(
        &mut b,
        P(""),
        &VaultOpts {
            asset_balances: "assetBalances".into(),
            asset_supply: "assetSupply".into(),
            harvest: "onlyOwner",
            faucet: Some("onlyOwner"),
        },
    );
    b.constraint("shares", "sum(balances) == totalSupply");
    b.constraint("assets", "sum(assetBalances) + totalAssets == assetSupply");
    b.r("place", "assetBalances", eip(4626, "asset"));
    b.include("pflow/Ownable", "owner", "onlyOwner");
    b.part("pflow/ERC20");
    b.finish(
        "ERC-4626: Tokenized Vaults",
        vec![eip(4626, ""), oz4626("")],
        &[
            "EIP-4626: deposit, mint, withdraw, redeem, events; the vault's shares are an ERC-20 (pflow/ERC20's core, without mint and burn)",
            "OpenZeppelin Contracts 5.x ERC4626 (MIT): conversions with virtual shares and assets (decimals offset 0), rounding, errors",
            BITWRAP,
            "the asset source fundAssets and the yield action harvest (onlyOwner) are this model's: the underlying asset token is outside the net",
        ],
    )
}

// ---- ERC-5725 ----

/// Where vesting pays out and how it is funded.
pub struct VestOpts {
    pub payout_balances: String,
    pub payout_supply: String,
    /// `fundPayout(to, amount)` under this modifier, for a standalone
    /// vesting contract whose payout token is outside the net.
    pub faucet: Option<&'static str>,
}

/// ERC-5725 vesting over the ERC-721 core under prefix `p` (the vesting
/// NFT): schedules, claims, revocation and burn.
pub fn vesting_core(b: &mut B, p: P, o: &VestOpts) {
    let (own, bal, tap) = (p.n("owners"), p.n("balances"), p.n("tokenApprovals"));
    let (sch, clm, cre, tl, next) = (
        p.n("schedules"),
        p.n("claimed"),
        p.n("creators"),
        p.n("totalLocked"),
        p.n("nextTokenId"),
    );
    let (pb, ps) = (o.payout_balances.as_str(), o.payout_supply.as_str());
    let tr_ev = p.ev("Transfer");
    let pc_ev = p.ev("PayoutClaimed");
    b.struct_type(
        "VestingSchedule",
        &[
            ("total", "uint256"),
            ("start", "uint256"),
            ("end", "uint256"),
            ("revocable", "bool"),
            ("revokedAt", "uint256"),
        ],
    );
    b.place(&sch, "map[uint256]VestingSchedule", true, None);
    b.place(&clm, "map[uint256]uint256", true, None);
    b.place(&cre, "map[uint256]address", true, None);
    b.place(&tl, "uint256", true, None);
    b.place(&next, "uint256", true, Some(json!(1)));
    let vested = "vestedPayout(tokenId) = revokedAt != 0 ? total : now < start ? 0 : now >= end ? total : total * (now - start) / (end - start), over schedules[tokenId] at block time now";

    let t = p.n("create");
    b.action(
        &t,
        "",
        &format!("tokenId == {next} && beneficiary != address(0) && total > 0 && schedule.total == total && schedule.end > schedule.start && schedule.revokedAt == 0"),
        &tr_ev,
    );
    b.eb(
        &t,
        &[
            ("from", "address(0)"),
            ("to", "beneficiary"),
            ("tokenId", "tokenId"),
        ],
    );
    b.arc(pb, &t, &["caller"], "total");
    b.arc(&t, &tl, &[], "total");
    b.arc(&t, &sch, &["tokenId"], "schedule");
    b.arc(&t, &own, &["tokenId"], "beneficiary");
    b.arc(&t, &bal, &["beneficiary"], "1");
    b.arc(&t, &cre, &["tokenId"], "caller");
    b.arc(&t, &next, &[], "1");

    let t = p.n("claim");
    b.action(
        &t,
        "",
        &format!("{own}[tokenId] == caller && vestedAmount <= {sch}[tokenId].total && vestedAmount > {clm}[tokenId] && claimAmount == vestedAmount - {clm}[tokenId]"),
        &pc_ev,
    );
    b.bind(&t, "vestedAmount", "uint256", BindingSource::View, vested);
    b.eb(
        &t,
        &[
            ("tokenId", "tokenId"),
            ("recipient", "caller"),
            ("claimAmount", "claimAmount"),
        ],
    );
    b.arc(&t, &clm, &["tokenId"], "claimAmount");
    b.arc(&tl, &t, &[], "claimAmount");
    b.arc(&t, pb, &["caller"], "claimAmount");
    b.r("transition", &t, eip(5725, "specification")).r(
        "clause",
        &format!("{t}/1"),
        eip(5725, "specification"),
    );

    let t = p.n("revoke");
    b.action(
        &t,
        "",
        &format!("{cre}[tokenId] == caller && {sch}[tokenId].revocable && {sch}[tokenId].revokedAt == 0 && now > 0 && vestedAmount <= {sch}[tokenId].total && vestedAmount >= {clm}[tokenId] && unvestedAmount == {sch}[tokenId].total - vestedAmount && revoked.total == vestedAmount && revoked.start == {sch}[tokenId].start && revoked.end == {sch}[tokenId].end && !revoked.revocable && revoked.revokedAt == now"),
        "",
    );
    b.bind(
        &t,
        "now",
        "uint256",
        BindingSource::Clock,
        "block.timestamp",
    );
    b.bind(&t, "vestedAmount", "uint256", BindingSource::View, vested);
    b.arc(&sch, &t, &["tokenId"], "");
    b.arc(&t, &sch, &["tokenId"], "revoked");
    b.arc(&tl, &t, &[], "unvestedAmount");
    b.arc(&t, pb, &["caller"], "unvestedAmount");

    let t = p.n("burn");
    b.action(
        &t,
        "",
        &format!("from != address(0) && from == caller && {own}[tokenId] == from && {clm}[tokenId] >= {sch}[tokenId].total && claimedAmount == {clm}[tokenId]"),
        &tr_ev,
    );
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
    b.arc(&sch, &t, &["tokenId"], "");
    b.arc(&clm, &t, &["tokenId"], "claimedAmount");
    b.arc(&cre, &t, &["tokenId"], "");

    if let Some(access) = o.faucet {
        let t = p.n("fundPayout");
        b.action(&t, access, "to != address(0)", "");
        b.arc(&t, pb, &["to"], "amount");
        b.arc(&t, ps, &[], "amount");
    }
    b.event(
        &pc_ev,
        &[
            ("tokenId", "uint256", true),
            ("recipient", "address", true),
            ("claimAmount", "uint256", false),
        ],
    );
    b.constraint(
        &p.n("claimedWithinTotal"),
        &format!("forall t: {clm}[t] <= {sch}[t].total"),
    );
    b.r("place", &sch, eip(5725, "specification"))
        .r("place", &clm, eip(5725, "specification"))
        .r("event", &pc_ev, eip(5725, "specification"));
}

pub(super) fn erc5725() -> Standard {
    let mut b = B::new("ERC5725");
    ownable(&mut b);
    b.place("payoutBalances", "map[address]uint256", true, None);
    b.place("payoutSupply", "uint256", true, None);
    erc721_core(
        &mut b,
        P(""),
        Erc721Opts {
            mint: None,
            burn: false,
        },
    );
    vesting_core(
        &mut b,
        P(""),
        &VestOpts {
            payout_balances: "payoutBalances".into(),
            payout_supply: "payoutSupply".into(),
            faucet: Some("onlyOwner"),
        },
    );
    b.constraint(
        "locked",
        "sum(payoutBalances) + totalLocked == payoutSupply",
    );
    b.r("place", "payoutBalances", eip(5725, "specification"));
    b.include("pflow/Ownable", "owner", "onlyOwner");
    b.part("pflow/ERC721");
    b.finish(
        "ERC-5725: Transferable Vesting NFT",
        vec![eip(5725, "")],
        &[
            "EIP-5725: vestedPayout, claim, PayoutClaimed; the vesting token is an ERC-721 (pflow/ERC721's core, without safeMint and burn)",
            BITWRAP,
            "create funds the schedule from the creator's payout balance, revoke (bitwrap's) keeps what has vested, burn needs everything claimed; fundPayout (onlyOwner) is this model's source of the payout token, which is outside the net",
        ],
    )
}
