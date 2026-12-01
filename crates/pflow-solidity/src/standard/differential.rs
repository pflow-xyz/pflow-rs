//! The generated contracts run side by side with OpenZeppelin 5.1.0's.
//!
//! For `Ownable`, `AccessControl`, `AccessControlEnumerable` and `ERC20`
//! (OZ's wizard preset: `ERC20`, `ERC20Burnable`, `AccessControl` with a
//! `MINTER_ROLE`-gated `mint`) a seeded sequence of calls goes to both
//! contracts, with the same caller and calldata (the generated ABI is
//! OZ's). After each call the test requires the same success, the same
//! return or revert data, the same events (topics and data) and the same
//! state through the views (`owner`, `hasRole`, `getRoleAdmin`,
//! `getRoleMemberCount`/`getRoleMember`, `totalSupply`, `balanceOf`,
//! `allowance`).
//!
//! Where they differ, the difference must be one of the standard's
//! [`DIVERGENCES`], each a ruled divergence (the net means it). An
//! unclassified difference fails the test; so does a listed one the
//! sequences never produce, and each has its own deterministic test
//! (`test_ruled_*`) that fails when the difference changes. The two
//! findings v2 pinned (`zero-address-member`, `erc20-error-data`) were
//! fixed in standards v2.1: `test_agree_*` holds the agreement.
//!
//! `Views.differential.t.sol` compares the declared views with OZ's
//! presets: `supportsInterface` over every interface id involved
//! (`type(I).interfaceId`, computed by solc from OZ's interfaces), ERC-20
//! `name`/`symbol`/`decimals`, ERC-721 `name`/`symbol`/`tokenURI`
//! (before and after a mint) and ERC-1155 `uri`/`balanceOfBatch`.

use std::fmt::Write as _;

use super::EmitError;

/// A divergence from OpenZeppelin, by id.
pub struct Divergence {
    pub id: &'static str,
    /// `ruled` (the net means it); `finding` for a fault still to fix.
    pub status: &'static str,
    pub what: &'static str,
}

pub const DIVERGENCES: &[Divergence] = &[
    Divergence { id: "noop-grant", status: "ruled", what: "grantRole of a role the account holds: OZ succeeds and changes nothing; the net refuses it (PflowGuardFalse(1)), so no firing emits RoleGranted for nothing (docs/standards.md, judgment call 1)" },
    Divergence { id: "noop-revoke", status: "ruled", what: "revokeRole of a role the account lacks: OZ succeeds silently; the net refuses it (PflowGuardFalse(1))" },
    Divergence { id: "noop-renounce", status: "ruled", what: "renounceRole of a role the caller lacks: OZ succeeds silently; the net refuses it (PflowGuardFalse)" },
    Divergence { id: "infinite-allowance", status: "ruled", what: "approve(spender, type(uint256).max): OZ stores it and never spends it down; the net's values stop at int64 (PflowOverflow) (judgment call 7)" },
    Divergence { id: "batch-of-one-event", status: "ruled", what: "an ERC-1155 batch call (mintBatch, safeBatchTransferFrom, burnBatch) with one id: OZ's _update emits TransferSingle for a batch of one, the net emits the batch transition's declared TransferBatch; EIP-1155 accepts either, and the balances agree" },
    Divergence { id: "batch-balance-error", status: "ruled", what: "an ERC-1155 batch transfer or burn whose balance is short: OZ reverts ERC1155InsufficientBalance from inside its loop, the net reverts PflowUnderflow from the effect, because the guard grammar has no per-element clause (docs/standards.md, v2.1)" },
    Divergence { id: "receiver-before-balance", status: "ruled", what: "an ERC-1155 batch transfer to a receiver that refuses, whose balance is short: OZ checks the balance in _update before it calls the hook and reverts ERC1155InsufficientBalance; in the net the receiver's clause (receiverAccepted, clause 5) is part of the guard, which comes before the effect, so it reverts ERC1155InvalidReceiver (conformance v5, ERC1155/safeBatchTransferFrom/receiver-refuses-effect). The seeded sequences' receivers have no code and always accept, so only test_ruled_receiver_before_balance shows it" },
    Divergence { id: "zero-address-caller", status: "ruled", what: "msg.sender == address(0): OZ's ERC20 refuses it as a sender, approver or spender (ERC20InvalidSender/Approver/Spender); the net does not check it; no transaction has that sender" },
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len() as u64) as usize]
    }
}

const ACTORS: &[&str] = &["ADMIN", "MINTER", "B", "C"];
const SEEDS: u64 = 4;
const STEPS: usize = 60;

/// Step kinds the classifier knows (must match `_classify`).
const K_OTHER: u8 = 0;
const K_GRANT: u8 = 1;
const K_REVOKE: u8 = 2;
const K_RENOUNCE: u8 = 3;
const K_APPROVE: u8 = 4;
const K_ERC20: u8 = 5;
const K_ERC721: u8 = 6;
const K_ERC1155: u8 = 7;
/// An ERC-1155 batch transfer or burn.
const K_BATCH: u8 = 8;

struct Std {
    name: &'static str,
    divergences: &'static [&'static str],
    /// Ruled divergences the seeded sequences cannot produce (a receiver
    /// that refuses: the sequences' receivers have no code), shown only by
    /// their deterministic `test_ruled_*`.
    pinned: &'static [&'static str],
    oz: &'static str,
    roles: &'static [&'static str],
}

const STDS: &[Std] = &[
    Std {
        name: "Ownable",
        divergences: &[],
        pinned: &[],
        oz: "import {Ownable as OzOwnableBase} from \"@openzeppelin/contracts/access/Ownable.sol\";\n\ncontract OzOwnable is OzOwnableBase {\n    constructor(address initialOwner) OzOwnableBase(initialOwner) {}\n}\n",
        roles: &[],
    },
    Std {
        name: "AccessControl",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce"],
        pinned: &[],
        oz: "import {AccessControl as OzAccessControlBase} from \"@openzeppelin/contracts/access/AccessControl.sol\";\n\ncontract OzAccessControl is OzAccessControlBase {\n    constructor(address defaultAdmin) {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n    }\n}\n",
        roles: &["bytes32(0)", "keccak256(\"R1\")"],
    },
    Std {
        name: "AccessControlEnumerable",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce"],
        pinned: &[],
        oz: "import {AccessControlEnumerable as OzAccessControlEnumerableBase} from \"@openzeppelin/contracts/access/extensions/AccessControlEnumerable.sol\";\n\ncontract OzAccessControlEnumerable is OzAccessControlEnumerableBase {\n    constructor(address defaultAdmin) {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n    }\n}\n",
        roles: &["bytes32(0)", "keccak256(\"R1\")"],
    },
    Std {
        name: "ERC20",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce", "infinite-allowance", "zero-address-caller"],
        pinned: &[],
        oz: "import {ERC20 as OzERC20Base} from \"@openzeppelin/contracts/token/ERC20/ERC20.sol\";\nimport {ERC20Burnable} from \"@openzeppelin/contracts/token/ERC20/extensions/ERC20Burnable.sol\";\nimport {AccessControl} from \"@openzeppelin/contracts/access/AccessControl.sol\";\n\n/// OpenZeppelin's wizard preset: mintable (MINTER_ROLE), burnable, AccessControl;\n/// the constructor declares MINTER_ROLE's admin, as the net's genesis does.\ncontract OzERC20 is OzERC20Base, ERC20Burnable, AccessControl {\n    bytes32 public constant MINTER_ROLE = keccak256(\"MINTER_ROLE\");\n\n    constructor(address defaultAdmin, address minter, string memory name_, string memory symbol_) OzERC20Base(name_, symbol_) {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n        _grantRole(MINTER_ROLE, minter);\n        _setRoleAdmin(MINTER_ROLE, DEFAULT_ADMIN_ROLE);\n    }\n\n    function mint(address to, uint256 amount) public onlyRole(MINTER_ROLE) {\n        _mint(to, amount);\n    }\n}\n",
        roles: &["bytes32(0)", "keccak256(\"MINTER_ROLE\")"],
    },
    Std {
        name: "ERC721",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce"],
        pinned: &[],
        oz: "import {ERC721 as OzERC721Base} from \"@openzeppelin/contracts/token/ERC721/ERC721.sol\";\nimport {ERC721Burnable} from \"@openzeppelin/contracts/token/ERC721/extensions/ERC721Burnable.sol\";\nimport {AccessControl} from \"@openzeppelin/contracts/access/AccessControl.sol\";\n\n/// OpenZeppelin's wizard preset: ERC721 + Burnable + AccessControl, safeMint by MINTER_ROLE, a base URI;\n/// the constructor declares MINTER_ROLE's admin, as the net's genesis does.\ncontract OzERC721D is OzERC721Base, ERC721Burnable, AccessControl {\n    bytes32 public constant MINTER_ROLE = keccak256(\"MINTER_ROLE\");\n    string private base;\n\n    constructor(address defaultAdmin, address minter, string memory name_, string memory symbol_, string memory base_) OzERC721Base(name_, symbol_) {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n        _grantRole(MINTER_ROLE, minter);\n        _setRoleAdmin(MINTER_ROLE, DEFAULT_ADMIN_ROLE);\n        base = base_;\n    }\n\n    function _baseURI() internal view override returns (string memory) {\n        return base;\n    }\n\n    function safeMint(address to, uint256 tokenId) public onlyRole(MINTER_ROLE) {\n        _safeMint(to, tokenId);\n    }\n\n    function supportsInterface(bytes4 interfaceId) public view override(OzERC721Base, AccessControl) returns (bool) {\n        return super.supportsInterface(interfaceId);\n    }\n}\n",
        roles: &["bytes32(0)", "keccak256(\"MINTER_ROLE\")"],
    },
    Std {
        name: "ERC1155",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce", "batch-of-one-event", "batch-balance-error"],
        pinned: &["receiver-before-balance"],
        oz: "import {ERC1155 as OzERC1155Base} from \"@openzeppelin/contracts/token/ERC1155/ERC1155.sol\";\nimport {ERC1155Burnable} from \"@openzeppelin/contracts/token/ERC1155/extensions/ERC1155Burnable.sol\";\nimport {ERC1155Supply} from \"@openzeppelin/contracts/token/ERC1155/extensions/ERC1155Supply.sol\";\nimport {AccessControl} from \"@openzeppelin/contracts/access/AccessControl.sol\";\n\n/// OpenZeppelin's wizard preset: ERC1155 + Burnable + Supply + AccessControl, mint and mintBatch by\n/// MINTER_ROLE; the constructor declares MINTER_ROLE's admin, as the net's genesis does.\ncontract OzERC1155D is OzERC1155Base, AccessControl, ERC1155Burnable, ERC1155Supply {\n    bytes32 public constant MINTER_ROLE = keccak256(\"MINTER_ROLE\");\n\n    constructor(address defaultAdmin, address minter, string memory uri_) OzERC1155Base(uri_) {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n        _grantRole(MINTER_ROLE, minter);\n        _setRoleAdmin(MINTER_ROLE, DEFAULT_ADMIN_ROLE);\n    }\n\n    function mint(address account, uint256 id, uint256 amount, bytes memory data) public onlyRole(MINTER_ROLE) {\n        _mint(account, id, amount, data);\n    }\n\n    function mintBatch(address to, uint256[] memory ids, uint256[] memory amounts, bytes memory data) public onlyRole(MINTER_ROLE) {\n        _mintBatch(to, ids, amounts, data);\n    }\n\n    function _update(address from, address to, uint256[] memory ids, uint256[] memory values) internal override(OzERC1155Base, ERC1155Supply) {\n        super._update(from, to, ids, values);\n    }\n\n    function supportsInterface(bytes4 interfaceId) public view override(OzERC1155Base, AccessControl) returns (bool) {\n        return super.supportsInterface(interfaceId);\n    }\n}\n",
        roles: &["bytes32(0)", "keccak256(\"MINTER_ROLE\")"],
    },
];

/// The divergence ids a standard may show.
pub fn divergences_of(name: &str) -> &'static [&'static str] {
    STDS.iter()
        .find(|s| s.name == name)
        .map(|s| s.divergences)
        .unwrap_or(&[])
}

/// The ruled divergences of a standard only a deterministic test shows
/// (the sequences cannot produce them).
pub fn pinned_of(name: &str) -> &'static [&'static str] {
    STDS.iter()
        .find(|s| s.name == name)
        .map(|s| s.pinned)
        .unwrap_or(&[])
}

/// The standards the differential covers.
pub fn covered() -> Vec<&'static str> {
    STDS.iter().map(|s| s.name).collect()
}

/// Copies the vendored OpenZeppelin subset to `<dir>/lib/openzeppelin-contracts`.
pub fn write_vendor(dir: &std::path::Path) -> std::io::Result<()> {
    let src =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/openzeppelin-contracts");
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let t = to.join(e.file_name());
            if e.file_type()?.is_dir() {
                copy(&e.path(), &t)?;
            } else {
                std::fs::copy(e.path(), t)?;
            }
        }
        Ok(())
    }
    copy(&src, &dir.join("lib/openzeppelin-contracts"))
}

/// One step: caller, calldata, kind, role and account (for the ACL
/// kinds), value (for approve).
struct Step {
    from: String,
    data: String,
    kind: u8,
    role: String,
    account: String,
    value: String,
}

fn step(from: &str, data: String, kind: u8) -> Step {
    Step {
        from: from.into(),
        data,
        kind,
        role: "bytes32(0)".into(),
        account: "address(0)".into(),
        value: "0".into(),
    }
}

fn sequence(s: &Std, seed: u64) -> Vec<Step> {
    let mut r = Rng(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ s.name.len() as u64);
    let mut out = Vec::new();
    // address(0) is an account like any other, an Enumerable member too.
    let accounts: Vec<&str> = ACTORS.iter().copied().chain(["ZERO"]).collect();
    if !s.roles.is_empty() {
        // Every sequence opens with a grant of a held role (the admin's
        // own), so each one shows noop-grant whatever the draws.
        let mut st = step(
            "ADMIN",
            "abi.encodeWithSignature(\"grantRole(bytes32,address)\", bytes32(0), ADMIN)".into(),
            K_GRANT,
        );
        st.account = "ADMIN".into();
        out.push(st);
    }
    while out.len() < STEPS {
        // The caller: an actor, now and then address(0) (ERC20) or the owner.
        let from = if s.name == "ERC20" && r.below(25) == 0 {
            "ZERO"
        } else {
            r.pick(ACTORS)
        };
        let amt = format!("uint256({})", r.below(40));
        if s.name == "Ownable" {
            let to = r.pick(&["ADMIN", "MINTER", "B", "C", "ZERO"]);
            let from = if r.below(2) == 0 { "ADMIN" } else { from };
            if r.below(12) == 0 {
                out.push(step(
                    from,
                    "abi.encodeWithSignature(\"renounceOwnership()\")".into(),
                    K_OTHER,
                ));
            } else {
                out.push(step(
                    from,
                    format!("abi.encodeWithSignature(\"transferOwnership(address)\", {to})"),
                    K_OTHER,
                ));
            }
            continue;
        }
        let acl_pick = r.below(100);
        let token = matches!(s.name, "ERC20" | "ERC721" | "ERC1155");
        let acl = !token || acl_pick < 20;
        if acl {
            let role = r.pick(s.roles).to_string();
            let account = r.pick(&accounts);
            let from = if r.below(3) == 0 { "ADMIN" } else { from };
            let (sig, kind, who) = match r.below(3) {
                0 => ("grantRole", K_GRANT, account),
                1 => ("revokeRole", K_REVOKE, account),
                _ => (
                    "renounceRole",
                    K_RENOUNCE,
                    if r.below(4) == 0 { account } else { from },
                ),
            };
            let mut st = step(
                from,
                format!("abi.encodeWithSignature(\"{sig}(bytes32,address)\", {role}, {who})"),
                kind,
            );
            st.role = role;
            st.account = who.into();
            out.push(st);
            continue;
        }
        let to = r.pick(&["ADMIN", "MINTER", "B", "C", "ZERO"]);
        if s.name == "ERC721" {
            out.push(erc721_step(&mut r, from, to));
            continue;
        }
        if s.name == "ERC1155" {
            out.push(erc1155_step(&mut r, from, to));
            continue;
        }
        match r.below(6) {
            0 => {
                let from = if r.below(2) == 0 { "MINTER" } else { from };
                out.push(step(
                    from,
                    format!("abi.encodeWithSignature(\"mint(address,uint256)\", {to}, {amt})"),
                    K_ERC20,
                ));
            }
            1 => out.push(step(
                from,
                format!("abi.encodeWithSignature(\"transfer(address,uint256)\", {to}, {amt})"),
                K_ERC20,
            )),
            2 => {
                let infinite = from != "ZERO" && r.below(6) == 0;
                let v = if infinite {
                    "type(uint256).max".to_string()
                } else {
                    amt.clone()
                };
                let mut st = step(
                    from,
                    format!("abi.encodeWithSignature(\"approve(address,uint256)\", {to}, {v})"),
                    K_APPROVE,
                );
                st.value = v;
                out.push(st);
                if infinite {
                    // Back in step: the next call sets the same allowance on both.
                    let mut st = step(
                        from,
                        format!(
                            "abi.encodeWithSignature(\"approve(address,uint256)\", {to}, {amt})"
                        ),
                        K_APPROVE,
                    );
                    st.value = amt.clone();
                    out.push(st);
                }
            }
            3 => {
                let owner = r.pick(ACTORS);
                out.push(step(from, format!("abi.encodeWithSignature(\"transferFrom(address,address,uint256)\", {owner}, {to}, {amt})"), K_ERC20));
            }
            4 => out.push(step(
                from,
                format!("abi.encodeWithSignature(\"burn(uint256)\", {amt})"),
                K_ERC20,
            )),
            _ => {
                let from = if r.below(2) == 0 { "MINTER" } else { from };
                out.push(step(
                    from,
                    format!(
                        "abi.encodeWithSignature(\"mint(address,uint256)\", {to}, uint256({}))",
                        10 + r.below(90)
                    ),
                    K_ERC20,
                ));
            }
        }
    }
    out
}

/// One ERC-721 call: mostly mints early, then transfers, approvals and
/// burns over four token ids, from the actors (never the zero address).
fn erc721_step(r: &mut Rng, from: &str, to: &str) -> Step {
    let id = format!("uint256({})", 1 + r.below(4));
    let owner = r.pick(ACTORS);
    let sig = |f: &str, args: String| format!("abi.encodeWithSignature(\"{f}\", {args})");
    let (from, data) = match r.below(8) {
        0 | 1 => (
            if r.below(4) == 0 { from } else { "MINTER" },
            sig("safeMint(address,uint256)", format!("{to}, {id}")),
        ),
        2 => (from, sig("transferFrom(address,address,uint256)", format!("{owner}, {to}, {id}"))),
        3 => (from, sig("safeTransferFrom(address,address,uint256)", format!("{owner}, {to}, {id}"))),
        4 => (from, sig("approve(address,uint256)", format!("{to}, {id}"))),
        5 => {
            let on = if r.below(3) == 0 { "false" } else { "true" };
            (from, sig("setApprovalForAll(address,bool)", format!("{to}, {on}")))
        }
        6 => (from, sig("burn(uint256)", id.clone())),
        _ => (from, sig("safeTransferFrom(address,address,uint256,bytes)", format!("{owner}, {to}, {id}, \"\""))),
    };
    step(from, data, K_ERC721)
}

/// One ERC-1155 call over three ids: mints, single and batch transfers and
/// burns (now and then with arrays of unequal length), approvals.
fn erc1155_step(r: &mut Rng, from: &str, to: &str) -> Step {
    let id = |r: &mut Rng| format!("uint256({})", 1 + r.below(3));
    let amt = |r: &mut Rng| format!("uint256({})", r.below(20));
    let owner = r.pick(ACTORS);
    let arrays = |r: &mut Rng| -> (String, String) {
        let n = 1 + r.below(2);
        let m = if r.below(8) == 0 { 3 - n } else { n };
        let ids: Vec<String> = (0..n).map(|_| id(r)).collect();
        let vs: Vec<String> = (0..m).map(|_| amt(r)).collect();
        (format!("arr({})", ids.join(", ")), format!("arr({})", vs.join(", ")))
    };
    let sig = |f: &str, args: String| format!("abi.encodeWithSignature(\"{f}\", {args})");
    let (from, data, kind) = match r.below(8) {
        0 | 1 => {
            let from = if r.below(4) == 0 { from } else { "MINTER" };
            let v = format!("uint256({})", 1 + r.below(30));
            (from, sig("mint(address,uint256,uint256,bytes)", format!("{to}, {}, {v}, \"\"", id(r))), K_ERC1155)
        }
        2 => {
            let from = if r.below(4) == 0 { from } else { "MINTER" };
            let (i, v) = arrays(r);
            (from, sig("mintBatch(address,uint256[],uint256[],bytes)", format!("{to}, {i}, {v}, \"\"")), K_BATCH)
        }
        3 => (from, sig("safeTransferFrom(address,address,uint256,uint256,bytes)", format!("{owner}, {to}, {}, {}, \"\"", id(r), amt(r))), K_ERC1155),
        4 => {
            let (i, v) = arrays(r);
            (from, sig("safeBatchTransferFrom(address,address,uint256[],uint256[],bytes)", format!("{owner}, {to}, {i}, {v}, \"\"")), K_BATCH)
        }
        5 => {
            let on = if r.below(3) == 0 { "false" } else { "true" };
            (from, sig("setApprovalForAll(address,bool)", format!("{to}, {on}")), K_ERC1155)
        }
        6 => (from, sig("burn(address,uint256,uint256)", format!("{owner}, {}, {}", id(r), amt(r))), K_ERC1155),
        _ => {
            let (i, v) = arrays(r);
            (from, sig("burnBatch(address,uint256[],uint256[])", format!("{owner}, {i}, {v}")), K_BATCH)
        }
    };
    step(from, data, kind)
}

/// The differential test files, `(file name, source)`.
pub fn test_files() -> Result<Vec<(String, String)>, EmitError> {
    Ok(STDS
        .iter()
        .map(|s| (format!("{}.differential.t.sol", s.name), file(s)))
        .collect())
}

fn file(s: &Std) -> String {
    let n = s.name;
    let erc20 = n == "ERC20";
    let acl = !s.roles.is_empty();
    let enumerable = n == "AccessControlEnumerable";
    let mut f = String::new();
    let _ = writeln!(f, "// SPDX-License-Identifier: MIT");
    let _ = writeln!(
        f,
        "// Generated by pflow-solidity: the generated {n} against OpenZeppelin 5.1.0's, over"
    );
    let _ = writeln!(f, "// seeded call sequences. Do not edit; regenerate.");
    let _ = writeln!(f, "pragma solidity ^0.8.20;\n");
    let _ = writeln!(f, "import {{{n} as Net{n}}} from \"../src/{n}.sol\";");
    f.push_str(s.oz);
    f.push('\n');
    f.push_str(super::vectors::VM_INTERFACE);
    f.push_str("interface IViews {\n    function owner() external view returns (address);\n    function hasRole(bytes32, address) external view returns (bool);\n    function getRoleAdmin(bytes32) external view returns (bytes32);\n    function getRoleMemberCount(bytes32) external view returns (uint256);\n    function getRoleMember(bytes32, uint256) external view returns (address);\n    function totalSupply() external view returns (uint256);\n    function balanceOf(address) external view returns (uint256);\n    function allowance(address, address) external view returns (uint256);\n}\n\n");
    if !s.pinned.is_empty() && n == "ERC1155" {
        f.push_str("/// An ERC-1155 receiver that refuses every transfer (a wrong selector).\ncontract Refuser1155 {\n    function onERC1155Received(address, address, uint256, uint256, bytes calldata) external pure returns (bytes4) {\n        return 0xdeadbeef;\n    }\n\n    function onERC1155BatchReceived(address, address, uint256[] calldata, uint256[] calldata, bytes calldata) external pure returns (bytes4) {\n        return 0xdeadbeef;\n    }\n}\n\n");
    }
    let _ = writeln!(f, "contract {n}DifferentialTest {{");
    f.push_str(
        "    Vm constant vm = Vm(address(uint160(uint256(keccak256(\"hevm cheat code\")))));\n",
    );
    f.push_str("    address constant ADMIN = address(uint160(0xa1));\n    address constant MINTER = address(uint160(0xa2));\n    address constant B = address(uint160(0xb0));\n    address constant C = address(uint160(0xc3));\n    address constant ZERO = address(0);\n");
    f.push_str("    bytes32 constant R1 = keccak256(\"R1\");\n\n");
    f.push_str("    address oz;\n    address net;\n    mapping(bytes32 => uint256) public seen;\n    uint256 public divergent;\n\n");
    let (ozc, netc) = match n {
        "Ownable" => ("new OzOwnable(ADMIN)", "new NetOwnable(ADMIN)"),
        "AccessControl" => ("new OzAccessControl(ADMIN)", "new NetAccessControl(ADMIN)"),
        "AccessControlEnumerable" => (
            "new OzAccessControlEnumerable(ADMIN)",
            "new NetAccessControlEnumerable(ADMIN)",
        ),
        "ERC721" => (
            "new OzERC721D(ADMIN, MINTER, \"Pflow Token\", \"PFLOW\", \"https://pflow.xyz/token/\")",
            "new NetERC721(ADMIN, MINTER, \"Pflow Token\", \"PFLOW\", \"https://pflow.xyz/token/\")",
        ),
        "ERC1155" => (
            "new OzERC1155D(ADMIN, MINTER, \"https://pflow.xyz/token/{id}.json\")",
            "new NetERC1155(ADMIN, MINTER, \"https://pflow.xyz/token/{id}.json\")",
        ),
        _ => (
            "new OzERC20(ADMIN, MINTER, \"Pflow Token\", \"PFLOW\")",
            "new NetERC20(ADMIN, MINTER, \"Pflow Token\", \"PFLOW\", 18)",
        ),
    };
    let _ = writeln!(f, "    function deploy() internal {{");
    let _ = writeln!(f, "        vm.recordLogs();\n        oz = address({ozc});\n        Vm.Log[] memory a = vm.getRecordedLogs();");
    let _ = writeln!(f, "        vm.recordLogs();\n        net = address({netc});\n        Vm.Log[] memory b = vm.getRecordedLogs();");
    f.push_str("        require(sameLogs(a, b), \"constructor events differ\");\n        checkState();\n    }\n\n");
    f.push_str(r#"    function sameLogs(Vm.Log[] memory a, Vm.Log[] memory b) internal pure returns (bool) {
        if (a.length != b.length) return false;
        for (uint256 i = 0; i < a.length; ++i) {
            if (keccak256(abi.encode(a[i].topics)) != keccak256(abi.encode(b[i].topics))) return false;
            if (keccak256(a[i].data) != keccak256(b[i].data)) return false;
        }
        return true;
    }

    function sel(bytes memory ret) internal pure returns (bytes4 s) {
        if (ret.length >= 4) s = bytes4(ret);
    }

    /// The same view call on both: the same success and the same return or revert data.
    function sameView(bytes memory data, string memory what) internal view {
        (bool okA, bytes memory a) = oz.staticcall(data);
        (bool okB, bytes memory b) = net.staticcall(data);
        require(okA == okB && keccak256(a) == keccak256(b), what);
    }

    function arr(uint256 a) internal pure returns (uint256[] memory v) {
        v = new uint256[](1);
        v[0] = a;
    }

    function arr(uint256 a, uint256 b) internal pure returns (uint256[] memory v) {
        v = new uint256[](2);
        v[0] = a;
        v[1] = b;
    }

    function call(address target, address from, bytes memory data) internal returns (bool ok, bytes memory ret, Vm.Log[] memory logs) {
        vm.recordLogs();
        vm.prank(from);
        (ok, ret) = target.call(data);
        logs = vm.getRecordedLogs();
    }

"#);
    // State comparison.
    f.push_str("    function checkState() internal view {\n        IViews a = IViews(oz);\n        IViews b = IViews(net);\n");
    f.push_str("        address[5] memory who = [ADMIN, MINTER, B, C, ZERO];\n");
    if n == "Ownable" {
        f.push_str("        require(a.owner() == b.owner(), \"owner\");\n");
    }
    if acl {
        let roles: Vec<&str> = s.roles.to_vec();
        let _ = writeln!(
            f,
            "        bytes32[{}] memory rs = [{}];",
            roles.len(),
            roles
                .iter()
                .map(|r| format!("bytes32({r})"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        f.push_str("        for (uint256 r = 0; r < rs.length; ++r) {\n            require(a.getRoleAdmin(rs[r]) == b.getRoleAdmin(rs[r]), \"getRoleAdmin\");\n            for (uint256 i = 0; i < who.length; ++i) require(a.hasRole(rs[r], who[i]) == b.hasRole(rs[r], who[i]), \"hasRole\");\n");
        if enumerable {
            f.push_str("            uint256 count = a.getRoleMemberCount(rs[r]);\n            require(count == b.getRoleMemberCount(rs[r]), \"getRoleMemberCount\");\n            for (uint256 i = 0; i < count; ++i) require(a.getRoleMember(rs[r], i) == b.getRoleMember(rs[r], i), \"getRoleMember\");\n            // Past the count: OZ's EnumerableSet.at is Panic(0x32), the same revert data.\n            sameView(abi.encodeWithSignature(\"getRoleMember(bytes32,uint256)\", rs[r], count), \"getRoleMember at the count\");\n            sameView(abi.encodeWithSignature(\"getRoleMember(bytes32,uint256)\", rs[r], count + 1), \"getRoleMember past the count\");\n            sameView(abi.encodeWithSignature(\"getRoleMember(bytes32,uint256)\", rs[r], type(uint256).max), \"getRoleMember at the largest index\");\n");
        }
        f.push_str("        }\n");
    }
    if n == "ERC721" {
        f.push_str("        for (uint256 i = 0; i < who.length; ++i) {\n            sameView(abi.encodeWithSignature(\"balanceOf(address)\", who[i]), \"balanceOf\");\n            for (uint256 j = 0; j < who.length; ++j) sameView(abi.encodeWithSignature(\"isApprovedForAll(address,address)\", who[i], who[j]), \"isApprovedForAll\");\n        }\n        for (uint256 id = 1; id <= 4; ++id) {\n            sameView(abi.encodeWithSignature(\"ownerOf(uint256)\", id), \"ownerOf\");\n            sameView(abi.encodeWithSignature(\"getApproved(uint256)\", id), \"getApproved\");\n            sameView(abi.encodeWithSignature(\"tokenURI(uint256)\", id), \"tokenURI\");\n        }\n");
    }
    if n == "ERC1155" {
        f.push_str("        for (uint256 id = 1; id <= 3; ++id) {\n            sameView(abi.encodeWithSignature(\"totalSupply(uint256)\", id), \"totalSupply\");\n            for (uint256 i = 0; i < who.length; ++i) sameView(abi.encodeWithSignature(\"balanceOf(address,uint256)\", who[i], id), \"balanceOf\");\n        }\n        for (uint256 i = 0; i < who.length; ++i) {\n            for (uint256 j = 0; j < who.length; ++j) sameView(abi.encodeWithSignature(\"isApprovedForAll(address,address)\", who[i], who[j]), \"isApprovedForAll\");\n        }\n");
    }
    if erc20 {
        f.push_str("        require(a.totalSupply() == b.totalSupply(), \"totalSupply\");\n        for (uint256 i = 0; i < who.length; ++i) {\n            require(a.balanceOf(who[i]) == b.balanceOf(who[i]), \"balanceOf\");\n            // address(0)'s own allowances exist only after a zero-address-caller divergence.\n            if (who[i] == ZERO) continue;\n            for (uint256 j = 0; j < who.length; ++j) require(a.allowance(who[i], who[j]) == b.allowance(who[i], who[j]), \"allowance\");\n        }\n");
    }
    f.push_str("    }\n\n");
    // Classifier.
    f.push_str("    /// The divergence a differing step is, or \"\" when it is none this standard allows.\n");
    f.push_str("    function classify(address from, uint8 kind, bool preHas, uint256 value, bool okA, bytes memory retA, bool okB, bytes memory retB) internal pure returns (string memory) {\n");
    f.push_str("        bytes4 sa = sel(retA);\n        bytes4 sb = sel(retB);\n        sa; sb; from; kind; preHas; value; okA; okB;\n");
    for d in s.divergences {
        let cond = match *d {
            "noop-grant" => format!("kind == {K_GRANT} && okA && !okB && sb == NetX.PflowGuardFalse.selector && preHas"),
            "noop-revoke" => format!("kind == {K_REVOKE} && okA && !okB && sb == NetX.PflowGuardFalse.selector && !preHas"),
            "noop-renounce" => format!("kind == {K_RENOUNCE} && okA && !okB && sb == NetX.PflowGuardFalse.selector && !preHas"),
            "infinite-allowance" => format!("kind == {K_APPROVE} && value > uint256(uint64(type(int64).max)) && okA && !okB && sb == NetX.PflowOverflow.selector"),
            "batch-of-one-event" => format!("kind == {K_BATCH} && okA && okB && keccak256(retA) == keccak256(retB)"),
            "batch-balance-error" => format!("kind == {K_BATCH} && !okA && !okB && sa == bytes4(keccak256(\"ERC1155InsufficientBalance(address,uint256,uint256,uint256)\")) && sb == NetX.PflowUnderflow.selector"),
            "zero-address-caller" => "from == address(0) && !okA && (sa == bytes4(keccak256(\"ERC20InvalidSender(address)\")) || sa == bytes4(keccak256(\"ERC20InvalidApprover(address)\")) || sa == bytes4(keccak256(\"ERC20InvalidSpender(address)\")))".to_string(),
            _ => unreachable!(),
        };
        let _ = writeln!(
            f,
            "        if ({}) return \"{d}\";",
            cond.replace("NetX", &format!("Net{n}"))
        );
    }
    f.push_str("        return \"\";\n    }\n\n");
    // One step.
    f.push_str(r#"    struct Res {
        bool okA;
        bytes retA;
        bool okB;
        bytes retB;
        bool same;
    }

    function both(address from, bytes memory data) internal returns (Res memory r) {
        Vm.Log[] memory la;
        Vm.Log[] memory lb;
        (r.okA, r.retA, la) = call(oz, from, data);
        (r.okB, r.retB, lb) = call(net, from, data);
        // A reverted call's logs are rolled back; Foundry still records the
        // ones emitted before the revert (OZ's ERC721 emits Transfer, then
        // reverts ERC721IncorrectOwner), so only a success's logs count.
        r.same = r.okA == r.okB && keccak256(r.retA) == keccak256(r.retB) && (!r.okA || sameLogs(la, lb));
    }

    function step(uint256 at, address from, bytes memory data, uint8 kind, bytes32 role, address account, uint256 value) internal {
        bool preHas;
        if (kind >= 1 && kind <= 3) preHas = IViews(oz).hasRole(role, account);
        Res memory r = both(from, data);
        bytes32 d;
        if (!r.same) {
            string memory c = classify(from, kind, preHas, value, r.okA, r.retA, r.okB, r.retB);
            if (bytes(c).length == 0) {
                revert(string(abi.encodePacked("unclassified divergence at step ", toString(at))));
            }
            d = keccak256(bytes(c));
            seen[d] += 1;
            divergent += 1;
        }
        // infinite-allowance leaves the allowances apart until the next step resets them.
        if (d != keccak256("infinite-allowance")) checkState();
    }

    function toString(uint256 v) internal pure returns (string memory) {
        if (v == 0) return "0";
        bytes memory b;
        while (v > 0) {
            b = abi.encodePacked(bytes1(uint8(48 + v % 10)), b);
            v /= 10;
        }
        return string(b);
    }

"#);
    for seed in 0..SEEDS {
        let _ = writeln!(f, "    function run{seed}() internal {{\n        deploy();");
        for (i, st) in sequence(s, seed).iter().enumerate() {
            let _ = writeln!(
                f,
                "        step({}, {}, {}, {}, {}, {}, {});",
                seed as usize * 1000 + i,
                st.from,
                st.data,
                st.kind,
                if st.role == "bytes32(0)" {
                    "bytes32(0)".to_string()
                } else {
                    format!("bytes32({})", st.role)
                },
                st.account,
                st.value
            );
        }
        f.push_str("    }\n\n");
    }
    let _ = writeln!(f, "    /// Every seeded sequence: every difference a listed divergence, and each listed one seen.");
    f.push_str("    function test_differential() public {\n");
    for seed in 0..SEEDS {
        let _ = writeln!(f, "        run{seed}();");
    }
    for d in s.divergences {
        let _ = writeln!(
            f,
            "        require(seen[keccak256(\"{d}\")] > 0, \"divergence {d} not seen\");"
        );
    }
    if s.divergences.is_empty() {
        f.push_str("        require(divergent == 0, \"no divergence is allowed\");\n");
    }
    f.push_str("    }\n");
    f.push_str(&pinned(s));
    f.push_str("}\n");
    f
}

/// One deterministic test per divergence the standard shows.
fn pinned(s: &Std) -> String {
    let n = s.name;
    let mut f = String::new();
    let both = |from: &str, data: &str| -> String {
        format!(
            "        (bool okA, bytes memory retA, ) = call(oz, {from}, {data});\n        (bool okB, bytes memory retB, ) = call(net, {from}, {data});\n"
        )
    };
    for d in s.divergences.iter().chain(s.pinned) {
        let id = d.replace('-', "_");
        let kind = DIVERGENCES
            .iter()
            .find(|x| x.id == *d)
            .map(|x| x.status)
            .unwrap();
        let _ = writeln!(
            f,
            "\n    function test_{kind}_{id}() public {{\n        deploy();"
        );
        match *d {
            "noop-grant" => {
                f.push_str(&both(
                    "ADMIN",
                    "abi.encodeWithSignature(\"grantRole(bytes32,address)\", bytes32(0), ADMIN)",
                ));
                let _ = writeln!(f, "        require(okA && retA.length == 0, \"OZ grants a held role silently\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowGuardFalse.selector, uint256(1))), \"the net refuses it\");");
            }
            "noop-revoke" => {
                f.push_str(&both(
                    "ADMIN",
                    "abi.encodeWithSignature(\"revokeRole(bytes32,address)\", bytes32(0), C)",
                ));
                let _ = writeln!(f, "        require(okA, \"OZ revokes a missing role silently\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowGuardFalse.selector, uint256(1))), \"the net refuses it\");");
            }
            "noop-renounce" => {
                let clause =
                    if n == "AccessControlEnumerable" || n == "AccessControl" || n == "ERC20" {
                        2
                    } else {
                        2
                    };
                f.push_str(&both(
                    "C",
                    "abi.encodeWithSignature(\"renounceRole(bytes32,address)\", bytes32(0), C)",
                ));
                let _ = writeln!(f, "        require(okA, \"OZ renounces a missing role silently\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowGuardFalse.selector, uint256({clause}))), \"the net refuses it\");");
            }
            "infinite-allowance" => {
                f.push_str(&both(
                    "B",
                    "abi.encodeWithSignature(\"approve(address,uint256)\", C, type(uint256).max)",
                ));
                let _ = writeln!(f, "        require(okA && IViews(oz).allowance(B, C) == type(uint256).max, \"OZ stores the infinite allowance\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowOverflow.selector)), \"the net stops at int64\");\n        retA;");
            }
            "batch-of-one-event" => {
                f.push_str("        bytes memory data = abi.encodeWithSignature(\"mintBatch(address,uint256[],uint256[],bytes)\", B, arr(uint256(1)), arr(uint256(5)), \"\");\n");
                f.push_str("        (bool okA, , Vm.Log[] memory la) = call(oz, MINTER, data);\n        (bool okB, , Vm.Log[] memory lb) = call(net, MINTER, data);\n");
                f.push_str("        bytes32 single = keccak256(\"TransferSingle(address,address,address,uint256,uint256)\");\n        bytes32 batch = keccak256(\"TransferBatch(address,address,address,uint256[],uint256[])\");\n");
                f.push_str("        require(okA && okB, \"both mint\");\n        require(la[la.length - 1].topics[0] == single, \"OZ emits TransferSingle for a batch of one\");\n        require(lb[lb.length - 1].topics[0] == batch, \"the net emits TransferBatch\");\n        checkState();\n");
            }
            "batch-balance-error" => {
                f.push_str(&both(
                    "B",
                    "abi.encodeWithSignature(\"burnBatch(address,uint256[],uint256[])\", B, arr(uint256(1)), arr(uint256(1)))",
                ));
                let _ = writeln!(f, "        require(!okA && keccak256(retA) == keccak256(abi.encodeWithSignature(\"ERC1155InsufficientBalance(address,uint256,uint256,uint256)\", B, uint256(0), uint256(1), uint256(1))), \"OZ: ERC1155InsufficientBalance from its loop\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowUnderflow.selector)), \"the net: underflow in the effect\");");
            }
            "receiver-before-balance" => {
                f.push_str("        address refuser = address(new Refuser1155());\n");
                f.push_str("        bytes memory mint = abi.encodeWithSignature(\"mint(address,uint256,uint256,bytes)\", B, uint256(1), uint256(1), \"\");\n");
                f.push_str("        (bool m1, , ) = call(oz, MINTER, mint);\n        (bool m2, , ) = call(net, MINTER, mint);\n        require(m1 && m2, \"both mint\");\n");
                f.push_str(&both(
                    "B",
                    "abi.encodeWithSignature(\"safeBatchTransferFrom(address,address,uint256[],uint256[],bytes)\", B, refuser, arr(uint256(1)), arr(uint256(2)), \"\")",
                ));
                let _ = writeln!(f, "        require(!okA && keccak256(retA) == keccak256(abi.encodeWithSignature(\"ERC1155InsufficientBalance(address,uint256,uint256,uint256)\", B, uint256(1), uint256(2), uint256(1))), \"OZ: the balance, from _update, before the hook\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.ERC1155InvalidReceiver.selector, refuser)), \"the net: the receiver's clause, the guard before the effect\");");
                f.push_str("        // A balance that suffices: both name the receiver.\n");
                f.push_str("        Res memory q = both(B, abi.encodeWithSignature(\"safeBatchTransferFrom(address,address,uint256[],uint256[],bytes)\", B, refuser, arr(uint256(1)), arr(uint256(1)), \"\"));\n        require(!q.okA && q.same, \"the same refusal\");\n        checkState();\n");
            }
            "zero-address-caller" => {
                f.push_str(&both(
                    "ZERO",
                    "abi.encodeWithSignature(\"transfer(address,uint256)\", B, uint256(0))",
                ));
                f.push_str("        require(!okA && keccak256(retA) == keccak256(abi.encodeWithSignature(\"ERC20InvalidSender(address)\", address(0))), \"OZ refuses the zero sender\");\n        require(okB, \"the net moves nothing from address(0)\");\n        retB;\n");
            }
            _ => unreachable!(),
        }
        f.push_str("    }\n");
    }
    if n == "AccessControlEnumerable" {
        let _ = writeln!(f, "\n    /// v2.1 (was the finding zero-address-member): address(0) is a member, and the");
        let _ = writeln!(f, "    /// enumeration after a revoke is OZ's.");
        f.push_str("    function test_agree_zero_address_member() public {\n        deploy();\n");
        f.push_str("        address[3] memory grants = [ZERO, B, C];\n        for (uint256 i = 0; i < grants.length; ++i) {\n            Res memory g = both(ADMIN, abi.encodeWithSignature(\"grantRole(bytes32,address)\", R1, grants[i]));\n            require(g.same && g.okA, \"grant agrees\");\n        }\n        checkState();\n");
        f.push_str("        Res memory r = both(ADMIN, abi.encodeWithSignature(\"revokeRole(bytes32,address)\", R1, ZERO));\n        require(r.same && r.okA, \"revoke address(0) agrees\");\n        checkState();\n");
        f.push_str("        require(IViews(net).getRoleMemberCount(R1) == 2 && IViews(net).getRoleMember(R1, 0) == C && IViews(net).getRoleMember(R1, 1) == B, \"C moved into address(0)'s slot\");\n");
        f.push_str("        r = both(ADMIN, abi.encodeWithSignature(\"grantRole(bytes32,address)\", R1, ZERO));\n        require(r.same && r.okA, \"grant address(0) again\");\n        r = both(ADMIN, abi.encodeWithSignature(\"revokeRole(bytes32,address)\", R1, C));\n        require(r.same && r.okA, \"revoke C: address(0), the last, moves\");\n        checkState();\n");
        f.push_str("        require(IViews(net).getRoleMember(R1, 0) == ZERO, \"address(0) enumerates\");\n    }\n");
    }
    if n == "ERC20" {
        let _ = writeln!(f, "\n    /// v2.1 (was the finding erc20-error-data): OZ's errors, with OZ's data, in OZ's order.");
        f.push_str("    function test_agree_erc20_error_data() public {\n        deploy();\n");
        f.push_str("        bytes[6] memory calls = [\n            abi.encodeWithSignature(\"transfer(address,uint256)\", ZERO, uint256(1)),\n            abi.encodeWithSignature(\"transfer(address,uint256)\", C, uint256(1)),\n            abi.encodeWithSignature(\"transferFrom(address,address,uint256)\", B, ZERO, uint256(1)),\n            abi.encodeWithSignature(\"approve(address,uint256)\", ZERO, uint256(1)),\n            abi.encodeWithSignature(\"burn(uint256)\", uint256(1)),\n            abi.encodeWithSignature(\"mint(address,uint256)\", ZERO, uint256(1))\n        ];\n");
        f.push_str("        address[6] memory from = [B, B, C, B, B, MINTER];\n");
        f.push_str("        for (uint256 i = 0; i < calls.length; ++i) {\n            Res memory r = both(from[i], calls[i]);\n            require(!r.okA && r.same, string(abi.encodePacked(\"the same refusal, call \", toString(i))));\n        }\n");
        f.push_str("        // OZ spends the allowance before it checks the receiver: ERC20InsufficientAllowance.\n");
        f.push_str("        (, bytes memory ret, ) = call(net, C, calls[2]);\n        require(keccak256(ret) == keccak256(abi.encodeWithSignature(\"ERC20InsufficientAllowance(address,uint256,uint256)\", C, uint256(0), uint256(1))), \"allowance first\");\n");
        f.push_str("        // With the allowance, the receiver: ERC20InvalidReceiver(address(0)).\n");
        f.push_str("        require(both(MINTER, abi.encodeWithSignature(\"mint(address,uint256)\", B, uint256(5))).same, \"mint\");\n        require(both(B, abi.encodeWithSignature(\"approve(address,uint256)\", C, uint256(3))).same, \"approve\");\n");
        f.push_str("        Res memory q = both(C, calls[2]);\n        require(!q.okA && q.same && keccak256(q.retB) == keccak256(abi.encodeWithSignature(\"ERC20InvalidReceiver(address)\", ZERO)), \"then the receiver\");\n");
        f.push_str("        q = both(C, abi.encodeWithSignature(\"transferFrom(address,address,uint256)\", B, C, uint256(4)));\n        require(!q.okA && q.same, \"allowance short of 4\");\n");
        f.push_str("        q = both(B, abi.encodeWithSignature(\"burn(uint256)\", uint256(6)));\n        require(!q.okA && q.same && keccak256(q.retB) == keccak256(abi.encodeWithSignature(\"ERC20InsufficientBalance(address,uint256,uint256)\", B, uint256(5), uint256(6))), \"burn beyond the balance\");\n");
        f.push_str("        checkState();\n    }\n");
    }
    f
}

/// The declared views (standards v2.1) against OpenZeppelin's presets:
/// `supportsInterface` over every interface id involved, ERC-20 metadata,
/// ERC-721 `tokenURI`, ERC-1155 `uri` and `balanceOfBatch`.
pub fn views_tests() -> (String, String) {
    ("Views.differential.t.sol".into(), VIEWS.into())
}

const VIEWS: &str = r#"// SPDX-License-Identifier: MIT
// Generated by pflow-solidity: the declared views (standards v2.1) against
// OpenZeppelin 5.1.0's presets. Do not edit; regenerate.
pragma solidity ^0.8.20;

import {ERC20 as NetERC20} from "../src/ERC20.sol";
import {ERC721 as NetERC721} from "../src/ERC721.sol";
import {ERC1155 as NetERC1155} from "../src/ERC1155.sol";
import {ERC1363 as NetERC1363} from "../src/ERC1363.sol";
import {ERC4907 as NetERC4907} from "../src/ERC4907.sol";
import {ERC5192 as NetERC5192} from "../src/ERC5192.sol";
import {AccessControl as NetAccessControl} from "../src/AccessControl.sol";
import {AccessControlEnumerable as NetAccessControlEnumerable} from "../src/AccessControlEnumerable.sol";
import {Combined as NetCombined} from "../src/Combined.sol";
import {ERC20} from "@openzeppelin/contracts/token/ERC20/ERC20.sol";
import {ERC721} from "@openzeppelin/contracts/token/ERC721/ERC721.sol";
import {ERC721Burnable} from "@openzeppelin/contracts/token/ERC721/extensions/ERC721Burnable.sol";
import {ERC1155} from "@openzeppelin/contracts/token/ERC1155/ERC1155.sol";
import {ERC1155Burnable} from "@openzeppelin/contracts/token/ERC1155/extensions/ERC1155Burnable.sol";
import {ERC1155Supply} from "@openzeppelin/contracts/token/ERC1155/extensions/ERC1155Supply.sol";
import {AccessControl} from "@openzeppelin/contracts/access/AccessControl.sol";
import {AccessControlEnumerable} from "@openzeppelin/contracts/access/extensions/AccessControlEnumerable.sol";
import {IAccessControl} from "@openzeppelin/contracts/access/IAccessControl.sol";
import {IAccessControlEnumerable} from "@openzeppelin/contracts/access/extensions/IAccessControlEnumerable.sol";
import {IERC165} from "@openzeppelin/contracts/utils/introspection/IERC165.sol";
import {IERC721} from "@openzeppelin/contracts/token/ERC721/IERC721.sol";
import {IERC721Metadata} from "@openzeppelin/contracts/token/ERC721/extensions/IERC721Metadata.sol";
import {IERC1155} from "@openzeppelin/contracts/token/ERC1155/IERC1155.sol";
import {IERC1155MetadataURI} from "@openzeppelin/contracts/token/ERC1155/extensions/IERC1155MetadataURI.sol";
import {IERC1363} from "@openzeppelin/contracts/interfaces/IERC1363.sol";

/// EIP-4907 and EIP-5192 as the EIPs write them (OZ has neither).
interface IERC4907 {
    function setUser(uint256 tokenId, address user, uint64 expires) external;
    function userOf(uint256 tokenId) external view returns (address);
    function userExpires(uint256 tokenId) external view returns (uint256);
}

interface IERC5192 {
    function locked(uint256 tokenId) external view returns (bool);
}

/// OpenZeppelin's wizard preset: ERC721 + Burnable + AccessControl, safeMint by MINTER_ROLE, a base URI.
contract OzERC721 is ERC721, ERC721Burnable, AccessControl {
    bytes32 public constant MINTER_ROLE = keccak256("MINTER_ROLE");
    string private base;

    constructor(address defaultAdmin, address minter, string memory name_, string memory symbol_, string memory base_) ERC721(name_, symbol_) {
        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);
        _grantRole(MINTER_ROLE, minter);
        base = base_;
    }

    function _baseURI() internal view override returns (string memory) {
        return base;
    }

    function safeMint(address to, uint256 tokenId) public onlyRole(MINTER_ROLE) {
        _safeMint(to, tokenId);
    }

    function supportsInterface(bytes4 interfaceId) public view override(ERC721, AccessControl) returns (bool) {
        return super.supportsInterface(interfaceId);
    }
}

/// OpenZeppelin's wizard preset: ERC1155 + Burnable + Supply + AccessControl, minting by MINTER_ROLE.
contract OzERC1155 is ERC1155, AccessControl, ERC1155Burnable, ERC1155Supply {
    bytes32 public constant MINTER_ROLE = keccak256("MINTER_ROLE");

    constructor(address defaultAdmin, address minter, string memory uri_) ERC1155(uri_) {
        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);
        _grantRole(MINTER_ROLE, minter);
    }

    function mint(address account, uint256 id, uint256 amount, bytes memory data) public onlyRole(MINTER_ROLE) {
        _mint(account, id, amount, data);
    }

    function _update(address from, address to, uint256[] memory ids, uint256[] memory values) internal override(ERC1155, ERC1155Supply) {
        super._update(from, to, ids, values);
    }

    function supportsInterface(bytes4 interfaceId) public view override(ERC1155, AccessControl) returns (bool) {
        return super.supportsInterface(interfaceId);
    }
}

/// OpenZeppelin's wizard preset for ERC20 with AccessControl (ERC-165 from AccessControl).
contract OzERC20Views is ERC20, AccessControl {
    constructor(string memory name_, string memory symbol_) ERC20(name_, symbol_) {}
}

contract OzAccessControlViews is AccessControl {}

contract OzAccessControlEnumerableViews is AccessControlEnumerable {}

interface IVm {
    function prank(address) external;
}

contract ViewsDifferentialTest {
    IVm constant vm = IVm(address(uint160(uint256(keccak256("hevm cheat code")))));
    address constant ADMIN = address(uint160(0xa1));
    address constant MINTER = address(uint160(0xa2));
    address constant B = address(uint160(0xb0));
    string constant NAME = "Pflow Token";
    string constant SYMBOL = "PFLOW";
    string constant BASE = "https://pflow.xyz/token/";
    string constant URI = "https://pflow.xyz/token/{id}.json";

    function ids() internal pure returns (bytes4[12] memory) {
        return [
            type(IERC165).interfaceId,
            type(IAccessControl).interfaceId,
            type(IAccessControlEnumerable).interfaceId,
            type(IERC721).interfaceId,
            type(IERC721Metadata).interfaceId,
            type(IERC1155).interfaceId,
            type(IERC1155MetadataURI).interfaceId,
            type(IERC1363).interfaceId,
            type(IERC4907).interfaceId,
            type(IERC5192).interfaceId,
            bytes4(0xffffffff),
            bytes4(0x12345678)
        ];
    }

    /// supportsInterface answers alike for every id.
    function same165(address oz, address net) internal view {
        bytes4[12] memory xs = ids();
        for (uint256 i = 0; i < xs.length; ++i) {
            require(IERC165(oz).supportsInterface(xs[i]) == IERC165(net).supportsInterface(xs[i]), "supportsInterface differs");
        }
    }

    function eq(string memory a, string memory b) internal pure returns (bool) {
        return keccak256(bytes(a)) == keccak256(bytes(b));
    }

    function call(address target, bytes memory data) internal view returns (bool ok, bytes memory ret) {
        (ok, ret) = target.staticcall(data);
    }

    function test_access_control_views() public {
        same165(address(new OzAccessControlViews()), address(new NetAccessControl(ADMIN)));
        same165(address(new OzAccessControlEnumerableViews()), address(new NetAccessControlEnumerable(ADMIN)));
    }

    function test_erc20_views() public {
        OzERC20Views oz = new OzERC20Views(NAME, SYMBOL);
        NetERC20 net = new NetERC20(ADMIN, MINTER, NAME, SYMBOL, 18);
        require(eq(oz.name(), net.name()) && eq(oz.symbol(), net.symbol()), "name, symbol");
        require(oz.decimals() == net.decimals(), "decimals");
        same165(address(oz), address(net));
    }

    /// Combined's balanceOf(address) is its ERC-20 part's, which OZ answers
    /// with 0 for address(0), though the net also declares ERC721InvalidOwner
    /// (its vest* ERC-721); the ERC-721's rule stays with the ERC-721.
    function test_combined_balance_of_zero_is_the_erc20s() public {
        OzERC20Views oz = new OzERC20Views(NAME, SYMBOL);
        NetCombined net = new NetCombined(ADMIN, MINTER, NAME, SYMBOL, 18);
        bytes memory q = abi.encodeWithSignature("balanceOf(address)", address(0));
        (bool okA, bytes memory a) = call(address(oz), q);
        (bool okB, bytes memory b) = call(address(net), q);
        require(okA && okB && keccak256(a) == keccak256(b) && abi.decode(b, (uint256)) == 0, "ERC-20 balanceOf(address(0)) is 0");
        NetERC721 t721 = new NetERC721(ADMIN, MINTER, NAME, SYMBOL, BASE);
        (okB, b) = call(address(t721), q);
        require(!okB && keccak256(b) == keccak256(abi.encodeWithSignature("ERC721InvalidOwner(address)", address(0))), "ERC-721 balanceOf(address(0)) reverts");
    }

    function test_erc721_views() public {
        OzERC721 oz = new OzERC721(ADMIN, MINTER, NAME, SYMBOL, BASE);
        NetERC721 net = new NetERC721(ADMIN, MINTER, NAME, SYMBOL, BASE);
        require(eq(oz.name(), net.name()) && eq(oz.symbol(), net.symbol()), "name, symbol");
        same165(address(oz), address(net));
        // A token that does not exist: the same revert data.
        (bool okA, bytes memory a) = call(address(oz), abi.encodeWithSignature("tokenURI(uint256)", uint256(1234)));
        (bool okB, bytes memory b) = call(address(net), abi.encodeWithSignature("tokenURI(uint256)", uint256(1234)));
        require(!okA && !okB && keccak256(a) == keccak256(b), "tokenURI of a nonexistent token");
        vm.prank(MINTER);
        oz.safeMint(B, 1234);
        vm.prank(MINTER);
        net.safeMint(B, 1234);
        require(eq(oz.tokenURI(1234), net.tokenURI(1234)), "tokenURI");
        require(eq(net.tokenURI(1234), "https://pflow.xyz/token/1234"), "base and decimal id");
        vm.prank(MINTER);
        oz.safeMint(B, 0);
        vm.prank(MINTER);
        net.safeMint(B, 0);
        require(eq(oz.tokenURI(0), net.tokenURI(0)), "tokenURI(0)");
        // Without a base URI, OZ's tokenURI is "".
        OzERC721 oz2 = new OzERC721(ADMIN, MINTER, NAME, SYMBOL, "");
        NetERC721 net2 = new NetERC721(ADMIN, MINTER, NAME, SYMBOL, "");
        vm.prank(MINTER);
        oz2.safeMint(B, 7);
        vm.prank(MINTER);
        net2.safeMint(B, 7);
        require(eq(oz2.tokenURI(7), net2.tokenURI(7)) && bytes(net2.tokenURI(7)).length == 0, "empty base");
    }

    function test_erc1155_views() public {
        OzERC1155 oz = new OzERC1155(ADMIN, MINTER, URI);
        NetERC1155 net = new NetERC1155(ADMIN, MINTER, URI);
        require(eq(oz.uri(0), net.uri(0)) && eq(oz.uri(7), net.uri(7)), "uri");
        same165(address(oz), address(net));
        vm.prank(MINTER);
        oz.mint(B, 3, 5, "");
        vm.prank(MINTER);
        net.mint(B, 3, 5, "");
        address[] memory accts = new address[](2);
        accts[0] = B;
        accts[1] = ADMIN;
        uint256[] memory xs = new uint256[](2);
        xs[0] = 3;
        xs[1] = 3;
        uint256[] memory ra = oz.balanceOfBatch(accts, xs);
        uint256[] memory rb = net.balanceOfBatch(accts, xs);
        require(ra.length == 2 && rb.length == 2 && ra[0] == rb[0] && ra[1] == rb[1] && rb[0] == 5, "balanceOfBatch");
        uint256[] memory one = new uint256[](1);
        (bool okA, bytes memory a) = call(address(oz), abi.encodeWithSignature("balanceOfBatch(address[],uint256[])", accts, one));
        (bool okB, bytes memory b) = call(address(net), abi.encodeWithSignature("balanceOfBatch(address[],uint256[])", accts, one));
        require(!okA && !okB && keccak256(a) == keccak256(b), "balanceOfBatch of unequal lengths");
    }

    /// The extensions report the EIPs' interface ids, computed by solc.
    function test_extension_interface_ids() public {
        NetERC1363 t1363 = new NetERC1363(ADMIN, MINTER, NAME, SYMBOL, 18);
        require(t1363.supportsInterface(type(IERC1363).interfaceId) && t1363.supportsInterface(type(IERC165).interfaceId), "IERC1363");
        NetERC4907 t4907 = new NetERC4907(ADMIN, MINTER, NAME, SYMBOL, BASE);
        require(t4907.supportsInterface(type(IERC4907).interfaceId) && t4907.supportsInterface(type(IERC721).interfaceId), "IERC4907");
        NetERC5192 t5192 = new NetERC5192(ADMIN, MINTER, NAME, SYMBOL, BASE);
        require(t5192.supportsInterface(type(IERC5192).interfaceId) && !t5192.supportsInterface(type(IERC4907).interfaceId), "IERC5192");
    }
}
"#;

/// End-to-end tests of the public functions, which the conformance harness
/// bypasses: a real EIP-712 permit signed with `vm.sign` (replayed,
/// expired, and with a malleable `s`), receiver hooks that accept, refuse
/// and revert, and ERC-4626 / ERC-5725 through their own ABIs.
pub fn wrapper_tests() -> (String, String) {
    ("Wrappers.t.sol".into(), WRAPPERS.into())
}

const WRAPPERS: &str = r#"// SPDX-License-Identifier: MIT
// Generated by pflow-solidity: the generated contracts' public functions end
// to end (derived arguments, computed bindings, receiver hooks). Do not edit.
pragma solidity ^0.8.20;

import {ERC2612} from "../src/ERC2612.sol";
import {ERC721, IERC721Receiver} from "../src/ERC721.sol";
import {ERC1363} from "../src/ERC1363.sol";
import {ERC4626} from "../src/ERC4626.sol";
import {ERC5725} from "../src/ERC5725.sol";

interface VmW {
    function addr(uint256) external returns (address);
    function sign(uint256, bytes32) external returns (uint8, bytes32, bytes32);
    function prank(address) external;
    function warp(uint256) external;
    function expectRevert(bytes calldata) external;
    function expectPartialRevert(bytes4) external;
}

contract Receiver is IERC721Receiver {
    bytes4 answer;
    bool fail;

    constructor(bytes4 a, bool f) {
        answer = a;
        fail = f;
    }

    function onERC721Received(address, address, uint256, bytes calldata) external view returns (bytes4) {
        require(!fail, "refused");
        return answer;
    }
}

contract WrappersTest {
    VmW constant vm = VmW(address(uint160(uint256(keccak256("hevm cheat code")))));
    address constant ADMIN = address(uint160(0xa1));
    address constant MINTER = address(uint160(0xa2));
    address constant B = address(uint160(0xb0));

    function test_permit_signed_replayed_expired_malleable() public {
        ERC2612 t = new ERC2612(ADMIN, MINTER, "Pflow Token", "PFLOW", 18);
        uint256 pk = 0xA11CE;
        address owner = vm.addr(pk);
        bytes32 typehash = keccak256("Permit(address owner,address spender,uint256 value,uint256 nonce,uint256 deadline)");
        bytes32 digest = keccak256(abi.encodePacked(hex"1901", t.DOMAIN_SEPARATOR(), keccak256(abi.encode(typehash, owner, B, uint256(7), uint256(0), uint256(100)))));
        (uint8 v, bytes32 r, bytes32 s) = vm.sign(pk, digest);
        vm.warp(50);
        t.permit(owner, B, 7, 100, v, r, s);
        require(t.allowance(owner, B) == 7 && t.nonces(owner) == 1, "permit sets the allowance and uses the nonce");
        // Replayed: the nonce moved, so the signature recovers someone else
        // (clause 2: ERC2612InvalidSigner(signer, owner), as OZ).
        vm.expectPartialRevert(ERC2612.ERC2612InvalidSigner.selector);
        t.permit(owner, B, 7, 100, v, r, s);
        // Expired (clause 1: ERC2612ExpiredSignature(deadline)).
        digest = keccak256(abi.encodePacked(hex"1901", t.DOMAIN_SEPARATOR(), keccak256(abi.encode(typehash, owner, B, uint256(9), uint256(1), uint256(100)))));
        (v, r, s) = vm.sign(pk, digest);
        vm.warp(101);
        vm.expectRevert(abi.encodeWithSelector(ERC2612.ERC2612ExpiredSignature.selector, uint256(100)));
        t.permit(owner, B, 9, 100, v, r, s);
        // The same signature with s mirrored into the upper half recovers the owner; it is refused
        // as OZ's ECDSA refuses it, with no signer (address(0)).
        vm.warp(50);
        bytes32 hs = bytes32(uint256(0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141) - uint256(s));
        vm.expectRevert(abi.encodeWithSelector(ERC2612.ERC2612InvalidSigner.selector, address(0), owner));
        t.permit(owner, B, 9, 100, v == 27 ? 28 : 27, r, hs);
        t.permit(owner, B, 9, 100, v, r, s);
        require(t.allowance(owner, B) == 9, "set over the current allowance");
    }

    function test_erc721_receiver_hooks() public {
        ERC721 t = new ERC721(ADMIN, MINTER, "Pflow Token", "PFLOW", "https://pflow.xyz/token/");
        Receiver good = new Receiver(IERC721Receiver.onERC721Received.selector, false);
        Receiver wrong = new Receiver(bytes4(0xdeadbeef), false);
        Receiver reverts = new Receiver(IERC721Receiver.onERC721Received.selector, true);
        vm.prank(MINTER);
        t.safeMint(B, 1);
        vm.prank(B);
        t.safeTransferFrom(B, address(good), 1);
        require(t.ownerOf(1) == address(good), "an accepting receiver gets the token");
        vm.prank(MINTER);
        t.safeMint(B, 2);
        vm.prank(B);
        vm.expectRevert(abi.encodeWithSelector(ERC721.ERC721InvalidReceiver.selector, address(wrong)));
        t.safeTransferFrom(B, address(wrong), 2, "");
        // OZ bubbles a reverting receiver's reason; the net's hook answer is false.
        vm.prank(B);
        vm.expectRevert(abi.encodeWithSelector(ERC721.ERC721InvalidReceiver.selector, address(reverts)));
        t.safeTransferFrom(B, address(reverts), 2);
        require(t.ownerOf(2) == B && t.balanceOf(B) == 1, "a refused transfer changes nothing");
        vm.prank(MINTER);
        vm.expectRevert(abi.encodeWithSelector(ERC721.ERC721InvalidReceiver.selector, address(wrong)));
        t.safeMint(address(wrong), 3);
    }

    function test_erc1363_needs_a_contract() public {
        ERC1363 t = new ERC1363(ADMIN, MINTER, "Pflow Token", "PFLOW", 18);
        vm.prank(MINTER);
        t.mint(ADMIN, 10);
        vm.prank(ADMIN);
        vm.expectRevert(abi.encodeWithSelector(ERC1363.ERC1363InvalidReceiver.selector, B));
        t.transferAndCall(B, 1);
        vm.prank(ADMIN);
        require(t.transfer(B, 1), "plain transfer");
    }

    function test_erc4626_deposit_withdraw() public {
        ERC4626 v = new ERC4626(ADMIN, "Pflow Vault", "PVLT", 18);
        vm.prank(ADMIN);
        v.fundAssets(B, 100);
        vm.prank(B);
        uint256 shares = v.deposit(40, B);
        require(shares == 40 && v.balanceOf(B) == 40 && v.totalAssets() == 40, "deposit at 1:1");
        vm.prank(ADMIN);
        v.harvest(40);
        // OZ: shares * (totalAssets + 1) / (totalSupply + 1), down: 40 * 81 / 41.
        require(v.maxWithdraw(B) == 79, "maxWithdraw floors");
        vm.prank(B);
        uint256 burned = v.withdraw(20, B, B);
        // OZ previewWithdraw: ceil(20 * 41 / 81) = 11.
        require(burned == 11, "withdraw rounds the shares up");
        require(v.assetBalances(B) == 80, "assets back to the receiver");
        // Not B's and no allowance: OZ's ERC20InsufficientAllowance(spender, 0, shares).
        vm.prank(ADMIN);
        vm.expectRevert(abi.encodeWithSelector(ERC4626.ERC20InsufficientAllowance.selector, ADMIN, uint256(0), uint256(1)));
        v.redeem(1, ADMIN, B);
        vm.prank(B);
        // 29 shares * (60 + 1) / (29 + 1), down.
        vm.expectRevert(abi.encodeWithSelector(ERC4626.ERC4626ExceededMaxWithdraw.selector, B, uint256(1000), uint256(58)));
        v.withdraw(1000, B, B);
    }

    function test_erc5725_create_claim_at_block_time() public {
        ERC5725 t = new ERC5725(ADMIN, "Pflow Vesting", "PVEST", "https://pflow.xyz/vest/");
        vm.prank(ADMIN);
        t.fundPayout(B, 1000);
        vm.prank(B);
        t.create(B, 1000, ERC5725.VestingSchedule({total: 1000, start: 100, end: 200, revocable: true, revokedAt: 0}));
        require(t.ownerOf(1) == B && t.nextTokenId() == 2, "token 1 created");
        vm.warp(150);
        require(t.vestedPayout(1) == 500, "half vested");
        vm.prank(B);
        t.claim(1);
        require(t.claimed(1) == 500 && t.payoutBalances(B) == 500, "claimed what vested");
        vm.prank(B);
        vm.expectRevert(abi.encodeWithSelector(ERC5725.PflowGuardFalse.selector, uint256(3)));
        t.claim(1);
        vm.warp(175);
        vm.prank(B);
        t.revoke(1);
        (uint256 total, , , bool revocable, uint256 revokedAt) = t.schedules(1);
        require(total == 750 && !revocable && revokedAt == 175, "revoked at the vested amount");
    }
}
"#;
