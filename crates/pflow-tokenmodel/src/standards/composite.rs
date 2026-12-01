//! The composites: ZKPoll (a secret-ballot poll) and Combined (one fungible
//! token as the asset of a vault and the payout of vesting, beside a
//! multi-token).

use super::acl_mixins::{access_control, ownable, MINTER_ROLE, MINTER_ROLE_ID};
use super::build::{eip, B, P};
use super::defi::{vault_core, vesting_core, VaultOpts, VestOpts};
use super::tokens::{erc1155_core, erc20_core, erc721_core, Erc20Opts, Erc721Opts};
use super::Standard;
use crate::schema::BindingSource;

pub(super) fn zkpoll() -> Standard {
    let mut b = B::new("ZKPoll");
    ownable(&mut b);
    b.place("pollConfig", "uint256", true, None);
    b.place("voterRegistry", "map[uint256]uint256", true, None);
    b.place("nullifiers", "map[uint256]bool", true, None);
    b.place("tallies", "map[uint256]uint256", true, None);
    b.token("registrySlots", 0);

    b.action("createPoll", "onlyOwner", "pollConfig == 0", "PollCreated");
    b.arc("createPoll", "pollConfig", &[], "1");

    b.action(
        "registerVoter",
        "onlyOwner",
        "pollConfig == 0 && weight > 0 && voterRegistry[commitment] == 0",
        "VoterRegistered",
    );
    b.eb(
        "registerVoter",
        &[("commitment", "commitment"), ("weight", "weight")],
    );
    b.arc("registerVoter", "registrySlots", &[], "");
    b.arc("registerVoter", "voterRegistry", &["commitment"], "weight");

    b.action(
        "castVote",
        "",
        "pollConfig == 1 && !nullifiers[nullifier] && weight > 0 && proofValid",
        "VoteCast",
    );
    b.bind(
        "castVote",
        "proofValid",
        "bool",
        BindingSource::Verifier,
        "Groth16 verify(proof, public inputs [registry root, nullifier, choice, weight]): the voter holds a registered commitment of this weight, and the nullifier is derived from it",
    );
    b.eb(
        "castVote",
        &[("nullifier", "nullifier"), ("choice", "choice")],
    );
    b.arc("registrySlots", "castVote", &[], "");
    b.arc("castVote", "nullifiers", &["nullifier"], "true");
    b.arc("castVote", "tallies", &["choice"], "weight");

    b.action("closePoll", "onlyOwner", "pollConfig == 1", "PollClosed");
    b.arc("closePoll", "pollConfig", &[], "1");

    b.event("PollCreated", &[]);
    b.event(
        "VoterRegistered",
        &[
            ("commitment", "uint256", true),
            ("weight", "uint256", false),
        ],
    );
    b.event(
        "VoteCast",
        &[("nullifier", "uint256", true), ("choice", "uint256", false)],
    );
    b.event("PollClosed", &[]);
    b.constraint(
        "oneVotePerSlot",
        "count(nullifiers) + registrySlots == count(voterRegistry)",
    );
    b.include("pflow/Ownable", "owner", "onlyOwner");
    b.finish(
        "ZKPoll: secret-ballot poll with Groth16-verified votes",
        vec![],
        &[
            "bitwrap-io erc/vote.go @eac38b19 (MIT): places, actions, events",
            "fixed here: the nullifier gets true and the tally gets weight (bitwrap wrote weight into both); poll administration is onlyOwner; a vote consumes a registry slot; proof validity is a verifier binding",
        ],
    )
}

pub(super) fn combined() -> Standard {
    let mut b = B::new("Combined");
    access_control(&mut b, false, &[(MINTER_ROLE, MINTER_ROLE_ID, "minter")]);
    let mint = "onlyRole(MINTER_ROLE)";
    // The fungible token: the vault's asset and the vesting payout.
    erc20_core(
        &mut b,
        P(""),
        Erc20Opts {
            mint: Some(mint),
            burn: true,
            constraints: false,
        },
    );
    erc1155_core(&mut b, P("token"), mint);
    // The vault's shares: an ERC-20 of their own.
    erc20_core(
        &mut b,
        P("vault"),
        Erc20Opts {
            mint: None,
            burn: false,
            constraints: false,
        },
    );
    vault_core(
        &mut b,
        P("vault"),
        &VaultOpts {
            asset_balances: "balances".into(),
            asset_supply: "totalSupply".into(),
            harvest: mint,
            faucet: None,
        },
    );
    // The vesting NFT: an ERC-721 of its own.
    erc721_core(
        &mut b,
        P("vest"),
        Erc721Opts {
            mint: None,
            burn: false,
        },
    );
    vesting_core(
        &mut b,
        P("vest"),
        &VestOpts {
            payout_balances: "balances".into(),
            payout_supply: "totalSupply".into(),
            faucet: None,
        },
    );
    b.constraint(
        "fungibleConservation",
        "sum(balances) + vaultTotalAssets + vestTotalLocked == totalSupply",
    );
    b.constraint(
        "vaultSharesConservation",
        "sum(vaultBalances) == vaultTotalSupply",
    );
    b.include("pflow/AccessControl", "roles", "onlyRole");
    for part in [
        "pflow/ERC20",
        "pflow/ERC1155",
        "pflow/ERC4626",
        "pflow/ERC5725",
    ] {
        b.part(part);
    }
    b.finish(
        "Combined: ERC-20 + ERC-1155 + ERC-4626 + ERC-5725 in one net",
        vec![eip(20, ""), eip(1155, ""), eip(4626, ""), eip(5725, "")],
        &[
            "bitwrap-io erc/combined.go @eac38b19 (MIT): one fungible token is the vault's asset and the vesting payout",
            "composed from the same cores as pflow/ERC20, ERC1155 (prefix token), ERC4626 (prefix vault) and ERC5725 (prefix vest)",
            "fixed here: harvest mints its yield (onlyRole(MINTER_ROLE)), so fungibleConservation holds; bitwrap's harvest broke it",
        ],
    )
}
