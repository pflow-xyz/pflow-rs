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
//! [`DIVERGENCES`]: a ruled divergence (the net means it) or a pinned
//! finding (a fault to fix in standards v2.1). An unclassified difference
//! fails the test; so does a listed one the sequences never produce, and
//! each has its own deterministic test (`test_ruled_*`, `test_finding_*`)
//! that fails when the difference changes.

use std::fmt::Write as _;

use super::EmitError;

/// A divergence from OpenZeppelin, by id.
pub struct Divergence {
    pub id: &'static str,
    /// `ruled` (the net means it) or `finding` (to fix in standards v2.1).
    pub status: &'static str,
    pub what: &'static str,
}

pub const DIVERGENCES: &[Divergence] = &[
    Divergence { id: "noop-grant", status: "ruled", what: "grantRole of a role the account holds: OZ succeeds and changes nothing; the net refuses it (PflowGuardFalse(1)), so no firing emits RoleGranted for nothing (docs/standards.md, judgment call 1)" },
    Divergence { id: "noop-revoke", status: "ruled", what: "revokeRole of a role the account lacks: OZ succeeds silently; the net refuses it (PflowGuardFalse(1))" },
    Divergence { id: "noop-renounce", status: "ruled", what: "renounceRole of a role the caller lacks: OZ succeeds silently; the net refuses it (PflowGuardFalse)" },
    Divergence { id: "infinite-allowance", status: "ruled", what: "approve(spender, type(uint256).max): OZ stores it and never spends it down; the net's values stop at int64 (PflowOverflow) (judgment call 7)" },
    Divergence { id: "zero-address-caller", status: "ruled", what: "msg.sender == address(0): OZ's ERC20 refuses it as a sender, approver or spender (ERC20InvalidSender/Approver/Spender); the net does not check it; no transaction has that sender" },
    Divergence { id: "zero-address-member", status: "finding", what: "AccessControlEnumerable granting address(0): roleMembers maps a slot to an address, and address(0) is an empty slot, so the net cannot hold that member; after a revoke the enumeration differs from OZ's" },
    Divergence { id: "erc20-error-data", status: "finding", what: "ERC20's refusals revert PflowGuardFalse(n) where OZ reverts ERC20InvalidSender/Receiver/Spender, ERC20InsufficientBalance/Allowance, and OZ checks the allowance before the addresses and the balance (transferFrom)" },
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

struct Std {
    name: &'static str,
    divergences: &'static [&'static str],
    oz: &'static str,
    roles: &'static [&'static str],
}

const STDS: &[Std] = &[
    Std {
        name: "Ownable",
        divergences: &[],
        oz: "import {Ownable as OzOwnableBase} from \"@openzeppelin/contracts/access/Ownable.sol\";\n\ncontract OzOwnable is OzOwnableBase {\n    constructor(address initialOwner) OzOwnableBase(initialOwner) {}\n}\n",
        roles: &[],
    },
    Std {
        name: "AccessControl",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce"],
        oz: "import {AccessControl as OzAccessControlBase} from \"@openzeppelin/contracts/access/AccessControl.sol\";\n\ncontract OzAccessControl is OzAccessControlBase {\n    constructor(address defaultAdmin) {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n    }\n}\n",
        roles: &["bytes32(0)", "keccak256(\"R1\")"],
    },
    Std {
        name: "AccessControlEnumerable",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce"],
        oz: "import {AccessControlEnumerable as OzAccessControlEnumerableBase} from \"@openzeppelin/contracts/access/extensions/AccessControlEnumerable.sol\";\n\ncontract OzAccessControlEnumerable is OzAccessControlEnumerableBase {\n    constructor(address defaultAdmin) {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n    }\n}\n",
        roles: &["bytes32(0)", "keccak256(\"R1\")"],
    },
    Std {
        name: "ERC20",
        divergences: &["noop-grant", "noop-revoke", "noop-renounce", "infinite-allowance", "zero-address-caller", "erc20-error-data"],
        oz: "import {ERC20 as OzERC20Base} from \"@openzeppelin/contracts/token/ERC20/ERC20.sol\";\nimport {ERC20Burnable} from \"@openzeppelin/contracts/token/ERC20/extensions/ERC20Burnable.sol\";\nimport {AccessControl} from \"@openzeppelin/contracts/access/AccessControl.sol\";\n\n/// OpenZeppelin's wizard preset: mintable (MINTER_ROLE), burnable, AccessControl.\ncontract OzERC20 is OzERC20Base, ERC20Burnable, AccessControl {\n    bytes32 public constant MINTER_ROLE = keccak256(\"MINTER_ROLE\");\n\n    constructor(address defaultAdmin, address minter) OzERC20Base(\"ERC20\", \"ERC20\") {\n        _grantRole(DEFAULT_ADMIN_ROLE, defaultAdmin);\n        _grantRole(MINTER_ROLE, minter);\n    }\n\n    function mint(address to, uint256 amount) public onlyRole(MINTER_ROLE) {\n        _mint(to, amount);\n    }\n}\n",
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
    let enumerable = s.name == "AccessControlEnumerable";
    let accounts: Vec<&str> = if enumerable {
        ACTORS.to_vec()
    } else {
        ACTORS.iter().copied().chain(["ZERO"]).collect()
    };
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
        let erc20 = s.name == "ERC20";
        let acl = !erc20 || acl_pick < 20;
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
        _ => ("new OzERC20(ADMIN, MINTER)", "new NetERC20(ADMIN, MINTER)"),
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
            f.push_str("            uint256 count = a.getRoleMemberCount(rs[r]);\n            require(count == b.getRoleMemberCount(rs[r]), \"getRoleMemberCount\");\n            for (uint256 i = 0; i < count; ++i) require(a.getRoleMember(rs[r], i) == b.getRoleMember(rs[r], i), \"getRoleMember\");\n");
        }
        f.push_str("        }\n");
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
            "zero-address-caller" => "from == address(0) && !okA && (sa == bytes4(keccak256(\"ERC20InvalidSender(address)\")) || sa == bytes4(keccak256(\"ERC20InvalidApprover(address)\")) || sa == bytes4(keccak256(\"ERC20InvalidSpender(address)\")))".to_string(),
            "erc20-error-data" => format!("(kind == {K_ERC20} || kind == {K_APPROVE}) && !okA && !okB && sb == NetX.PflowGuardFalse.selector && (sa == bytes4(keccak256(\"ERC20InvalidSender(address)\")) || sa == bytes4(keccak256(\"ERC20InvalidReceiver(address)\")) || sa == bytes4(keccak256(\"ERC20InvalidSpender(address)\")) || sa == bytes4(keccak256(\"ERC20InvalidApprover(address)\")) || sa == bytes4(keccak256(\"ERC20InsufficientBalance(address,uint256,uint256)\")) || sa == bytes4(keccak256(\"ERC20InsufficientAllowance(address,uint256,uint256)\")))"),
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
        r.same = r.okA == r.okB && keccak256(r.retA) == keccak256(r.retB) && sameLogs(la, lb);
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
    for d in s.divergences {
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
            "zero-address-caller" => {
                f.push_str(&both(
                    "ZERO",
                    "abi.encodeWithSignature(\"transfer(address,uint256)\", B, uint256(0))",
                ));
                f.push_str("        require(!okA && keccak256(retA) == keccak256(abi.encodeWithSignature(\"ERC20InvalidSender(address)\", address(0))), \"OZ refuses the zero sender\");\n        require(okB, \"the net moves nothing from address(0)\");\n        retB;\n");
            }
            "zero-address-member" => {}
            "erc20-error-data" => {
                f.push_str(&both(
                    "B",
                    "abi.encodeWithSignature(\"transfer(address,uint256)\", ZERO, uint256(1))",
                ));
                let _ = writeln!(f, "        require(!okA && keccak256(retA) == keccak256(abi.encodeWithSignature(\"ERC20InvalidReceiver(address)\", address(0))), \"OZ: ERC20InvalidReceiver\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowGuardFalse.selector, uint256(1))), \"net: clause 1\");");
                f.push_str("        (okA, retA, ) = call(oz, B, abi.encodeWithSignature(\"transfer(address,uint256)\", C, uint256(1)));\n        (okB, retB, ) = call(net, B, abi.encodeWithSignature(\"transfer(address,uint256)\", C, uint256(1)));\n");
                let _ = writeln!(f, "        require(!okA && keccak256(retA) == keccak256(abi.encodeWithSignature(\"ERC20InsufficientBalance(address,uint256,uint256)\", B, uint256(0), uint256(1))), \"OZ: ERC20InsufficientBalance\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowGuardFalse.selector, uint256(2))), \"net: clause 2\");");
                f.push_str("        // OZ spends the allowance before it checks the receiver; the net checks the addresses first.\n");
                f.push_str("        (okA, retA, ) = call(oz, C, abi.encodeWithSignature(\"transferFrom(address,address,uint256)\", B, ZERO, uint256(1)));\n        (okB, retB, ) = call(net, C, abi.encodeWithSignature(\"transferFrom(address,address,uint256)\", B, ZERO, uint256(1)));\n");
                let _ = writeln!(f, "        require(!okA && keccak256(retA) == keccak256(abi.encodeWithSignature(\"ERC20InsufficientAllowance(address,uint256,uint256)\", C, uint256(0), uint256(1))), \"OZ: allowance first\");\n        require(!okB && keccak256(retB) == keccak256(abi.encodeWithSelector(Net{n}.PflowGuardFalse.selector, uint256(2))), \"net: the receiver first\");");
            }
            _ => unreachable!(),
        }
        f.push_str("    }\n");
    }
    if n == "AccessControlEnumerable" {
        let _ = writeln!(f, "\n    /// FINDING zero-address-member: fix in standards v2.1; this fails when it changes.");
        f.push_str("    function test_finding_zero_address_member() public {\n        deploy();\n");
        f.push_str("        call(oz, ADMIN, abi.encodeWithSignature(\"grantRole(bytes32,address)\", R1, ZERO));\n        call(net, ADMIN, abi.encodeWithSignature(\"grantRole(bytes32,address)\", R1, ZERO));\n");
        f.push_str("        call(oz, ADMIN, abi.encodeWithSignature(\"grantRole(bytes32,address)\", R1, B));\n        call(net, ADMIN, abi.encodeWithSignature(\"grantRole(bytes32,address)\", R1, B));\n");
        f.push_str("        checkState();\n");
        f.push_str("        (bool okA, , ) = call(oz, ADMIN, abi.encodeWithSignature(\"revokeRole(bytes32,address)\", R1, ZERO));\n        (bool okB, , ) = call(net, ADMIN, abi.encodeWithSignature(\"revokeRole(bytes32,address)\", R1, ZERO));\n");
        f.push_str("        require(okA && okB, \"both revoke\");\n");
        f.push_str("        require(IViews(oz).getRoleMemberCount(R1) == 1 && IViews(net).getRoleMemberCount(R1) == 1, \"one member left\");\n");
        f.push_str(
            "        require(IViews(oz).getRoleMember(R1, 0) == B, \"OZ: B is the member\");\n",
        );
        f.push_str("        require(IViews(net).getRoleMember(R1, 0) == address(0), \"net: the enumeration lost B\");\n    }\n");
    }
    f
}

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
        ERC2612 t = new ERC2612(ADMIN, MINTER);
        uint256 pk = 0xA11CE;
        address owner = vm.addr(pk);
        bytes32 typehash = keccak256("Permit(address owner,address spender,uint256 value,uint256 nonce,uint256 deadline)");
        bytes32 digest = keccak256(abi.encodePacked(hex"1901", t.DOMAIN_SEPARATOR(), keccak256(abi.encode(typehash, owner, B, uint256(7), uint256(0), uint256(100)))));
        (uint8 v, bytes32 r, bytes32 s) = vm.sign(pk, digest);
        vm.warp(50);
        t.permit(owner, B, 7, 100, v, r, s);
        require(t.allowance(owner, B) == 7 && t.nonces(owner) == 1, "permit sets the allowance and uses the nonce");
        // Replayed: the nonce moved, so the signature no longer recovers the owner (clause 2).
        vm.expectRevert(abi.encodeWithSelector(ERC2612.PflowGuardFalse.selector, uint256(2)));
        t.permit(owner, B, 7, 100, v, r, s);
        // Expired (clause 1).
        digest = keccak256(abi.encodePacked(hex"1901", t.DOMAIN_SEPARATOR(), keccak256(abi.encode(typehash, owner, B, uint256(9), uint256(1), uint256(100)))));
        (v, r, s) = vm.sign(pk, digest);
        vm.warp(101);
        vm.expectRevert(abi.encodeWithSelector(ERC2612.PflowGuardFalse.selector, uint256(1)));
        t.permit(owner, B, 9, 100, v, r, s);
        // The same signature with s mirrored into the upper half recovers the owner, and is refused as OZ refuses it.
        vm.warp(50);
        bytes32 hs = bytes32(uint256(0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141) - uint256(s));
        vm.expectRevert(abi.encodeWithSelector(ERC2612.PflowGuardFalse.selector, uint256(2)));
        t.permit(owner, B, 9, 100, v == 27 ? 28 : 27, r, hs);
        t.permit(owner, B, 9, 100, v, r, s);
        require(t.allowance(owner, B) == 9, "set over the current allowance");
    }

    function test_erc721_receiver_hooks() public {
        ERC721 t = new ERC721(ADMIN, MINTER);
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
        vm.expectRevert(abi.encodeWithSelector(ERC721.PflowGuardFalse.selector, uint256(5)));
        t.safeTransferFrom(B, address(wrong), 2, "");
        vm.prank(B);
        vm.expectRevert(abi.encodeWithSelector(ERC721.PflowGuardFalse.selector, uint256(5)));
        t.safeTransferFrom(B, address(reverts), 2);
        require(t.ownerOf(2) == B && t.balanceOf(B) == 1, "a refused transfer changes nothing");
        vm.prank(MINTER);
        vm.expectRevert(abi.encodeWithSelector(ERC721.PflowGuardFalse.selector, uint256(3)));
        t.safeMint(address(wrong), 3);
    }

    function test_erc1363_needs_a_contract() public {
        ERC1363 t = new ERC1363(ADMIN, MINTER);
        vm.prank(MINTER);
        t.mint(ADMIN, 10);
        vm.prank(ADMIN);
        vm.expectRevert(abi.encodeWithSelector(ERC1363.PflowGuardFalse.selector, uint256(3)));
        t.transferAndCall(B, 1);
        vm.prank(ADMIN);
        require(t.transfer(B, 1), "plain transfer");
    }

    function test_erc4626_deposit_withdraw() public {
        ERC4626 v = new ERC4626(ADMIN);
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
        vm.prank(ADMIN);
        vm.expectRevert(abi.encodeWithSelector(ERC4626.PflowUnderflow.selector));
        v.redeem(1, ADMIN, B);
    }

    function test_erc5725_create_claim_at_block_time() public {
        ERC5725 t = new ERC5725(ADMIN);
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
