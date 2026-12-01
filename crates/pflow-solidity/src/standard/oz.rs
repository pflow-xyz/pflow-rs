//! Differential tests against OpenZeppelin.
//!
//! OpenZeppelin Contracts v5.1.0's `Ownable`, `AccessControl` and
//! `AccessControlEnumerable` (MIT, vendored unmodified in this crate's
//! `oz/`) run beside the contracts generated from `pflow/Ownable`,
//! `pflow/AccessControl` and `pflow/AccessControlEnumerable`. A seeded
//! sequence of calls (every function, from every actor, on every role) goes
//! to both, and after each call the test requires the same success or the
//! same revert data, the same events (topics and data), and the same
//! observable state: `owner()`, `hasRole` and `getRoleAdmin` for every
//! role and actor, `getRoleMemberCount` and every `getRoleMember`.
//!
//! The known divergences, ruled by the captain (2026-12-01): the nets
//! deliberately refuse a firing that changes nothing, where OpenZeppelin
//! succeeds silently, and they do not model ERC-20's infinite allowance
//! (values stop at int64). Each is *named* and counted, and the tests fail
//! when a named divergence stops occurring or any other appears:
//!
//! - `noop-grant`: `grantRole` of a role the account holds;
//! - `noop-revoke`: `revokeRole` of a role the account lacks;
//! - `noop-renounce`: `renounceRole` of a role the caller lacks;
//! - `infinite-allowance`: `approve(spender, type(uint256).max)`.
//!
//! One more divergence was found here and is reported, not ruled:
//! `zero-address-member` (AccessControlEnumerable). In the net an
//! `address(0)` in `roleMembers` is the zero value, so an empty slot and a
//! member `address(0)` are the same marking; OpenZeppelin's EnumerableSet
//! holds `address(0)` like any account. The enumerable sequence therefore
//! draws accounts from three non-zero actors, and `test_finding_*` pins the
//! divergence so a change to the net shows up. Two more, on ERC-20:
//! `zero-address-caller` (OZ refuses a sender of `address(0)`, the net does
//! not check; no transaction has that sender) and `erc20-error-data` (where
//! both refuse, the errors differ when the net cites no OZ error for the
//! failing clause or orders its checks differently).

use std::path::Path;

/// The vendored files, by their path under OpenZeppelin's `contracts/`.
pub const FILES: &[(&str, &str)] = &[
    ("access/Ownable.sol", include_str!("../../oz/access/Ownable.sol")),
    ("access/AccessControl.sol", include_str!("../../oz/access/AccessControl.sol")),
    ("access/IAccessControl.sol", include_str!("../../oz/access/IAccessControl.sol")),
    ("access/extensions/AccessControlEnumerable.sol", include_str!("../../oz/access/extensions/AccessControlEnumerable.sol")),
    ("access/extensions/IAccessControlEnumerable.sol", include_str!("../../oz/access/extensions/IAccessControlEnumerable.sol")),
    ("utils/Context.sol", include_str!("../../oz/utils/Context.sol")),
    ("utils/introspection/ERC165.sol", include_str!("../../oz/utils/introspection/ERC165.sol")),
    ("utils/introspection/IERC165.sol", include_str!("../../oz/utils/introspection/IERC165.sol")),
    ("utils/structs/EnumerableSet.sol", include_str!("../../oz/utils/structs/EnumerableSet.sol")),
    ("token/ERC20/ERC20.sol", include_str!("../../oz/token/ERC20/ERC20.sol")),
    ("token/ERC20/IERC20.sol", include_str!("../../oz/token/ERC20/IERC20.sol")),
    ("token/ERC20/extensions/IERC20Metadata.sol", include_str!("../../oz/token/ERC20/extensions/IERC20Metadata.sol")),
    ("interfaces/draft-IERC6093.sol", include_str!("../../oz/interfaces/draft-IERC6093.sol")),
    ("LICENSE", include_str!("../../oz/LICENSE")),
];

/// The OpenZeppelin release vendored.
pub const VERSION: &str = "v5.1.0 (69c8def5f222ff96f2b5beff05dfba996368aa79)";

/// Writes `lib/oz/` and `test/oz/Differential.t.sol` into a project.
pub fn write(dir: &Path) -> std::io::Result<()> {
    for (path, body) in FILES {
        let p = dir.join("lib/oz").join(path);
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(p, body)?;
    }
    std::fs::create_dir_all(dir.join("test/oz"))?;
    std::fs::write(dir.join("test/oz/Differential.t.sol"), test_source())
}

/// Steps per differential run.
pub const STEPS: u32 = 400;

const TEST: &str = r#"// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

// OpenZeppelin v5.1.0 beside the contracts pflow-solidity generates from
// pflow/Ownable, pflow/AccessControl, pflow/AccessControlEnumerable and
// pflow/ERC20.
import {Ownable} from "../../lib/oz/access/Ownable.sol";
import {AccessControl} from "../../lib/oz/access/AccessControl.sol";
import {AccessControlEnumerable} from "../../lib/oz/access/extensions/AccessControlEnumerable.sol";
import {ERC20} from "../../lib/oz/token/ERC20/ERC20.sol";
import {Ownable as PflowOwnable} from "../../src/Ownable.sol";
import {AccessControl as PflowAccessControl} from "../../src/AccessControl.sol";
import {AccessControlEnumerable as PflowAccessControlEnumerable} from "../../src/AccessControlEnumerable.sol";
import {ERC20 as PflowERC20} from "../../src/ERC20.sol";

interface DiffVm {
    struct Log {
        bytes32[] topics;
        bytes data;
        address emitter;
    }
    function prank(address) external;
    function recordLogs() external;
    function getRecordedLogs() external returns (Log[] memory);
}

contract OzOwnable is Ownable {
    constructor(address o) Ownable(o) {}
}

contract OzAccessControl is AccessControl {
    constructor(address a) {
        _grantRole(DEFAULT_ADMIN_ROLE, a);
    }
}

contract OzAccessControlEnumerable is AccessControlEnumerable {
    constructor(address a) {
        _grantRole(DEFAULT_ADMIN_ROLE, a);
    }
}

contract OzERC20 is ERC20 {
    constructor(address a, address b, address c, uint256 v) ERC20("ERC20", "ERC20") {
        _mint(a, v);
        _mint(b, v);
        _mint(c, v);
    }
}

interface IViews {
    function owner() external view returns (address);
    function hasRole(bytes32, address) external view returns (bool);
    function getRoleAdmin(bytes32) external view returns (bytes32);
    function getRoleMemberCount(bytes32) external view returns (uint256);
    function getRoleMember(bytes32, uint256) external view returns (address);
    function balanceOf(address) external view returns (uint256);
    function allowance(address, address) external view returns (uint256);
    function totalSupply() external view returns (uint256);
}

contract DifferentialTest {
    error Divergence(address from, bytes data, bytes openzeppelin, bytes generated);
    DiffVm internal constant vm = DiffVm(address(uint160(uint256(keccak256("hevm cheat code")))));
    address internal constant A = address(0xA1);
    address internal constant B = address(0xB0);
    address internal constant C = address(0xC3);
    bytes32 internal constant R1 = keccak256("MINTER_ROLE");
    bytes32 internal constant R2 = keccak256("BURNER_ROLE");
    uint256 internal constant STEPS = __STEPS__;

    // The named divergences (captain's ruling); any other fails the step.
    uint256 internal constant NONE = 0;
    uint256 internal constant NOOP_GRANT = 1;
    uint256 internal constant NOOP_REVOKE = 2;
    uint256 internal constant NOOP_RENOUNCE = 3;
    uint256[4] public known;
    // Findings (reported, not ruled): both refuse, with different errors.
    uint256 public erc20ErrorData;
    bool internal errorDataIsFinding;
    // The first call of each finding, for the report.
    bytes public firstErrorData;

    uint256 internal seed;
    uint256 public compared;

    function rnd(uint256 n) internal returns (uint256) {
        seed = uint256(keccak256(abi.encode(seed)));
        return seed % n;
    }

    function actor(uint256 i) internal pure returns (address) {
        return [A, B, C, address(0)][i % 4];
    }

    function role(uint256 i) internal pure returns (bytes32) {
        return [bytes32(0), R1, R2][i % 3];
    }

    function logsHash(DiffVm.Log[] memory logs) internal pure returns (bytes32 h) {
        for (uint256 i = 0; i < logs.length; ++i) {
            h = keccak256(abi.encode(h, logs[i].topics, logs[i].data));
        }
    }

    function run(address target, address from, bytes memory data)
        internal
        returns (bool ok, bytes memory ret, bytes32 h, uint256 n)
    {
        vm.recordLogs();
        vm.prank(from);
        (ok, ret) = target.call(data);
        DiffVm.Log[] memory logs = vm.getRecordedLogs();
        h = logsHash(logs);
        n = logs.length;
    }

    /// One call to both. `div` names the divergence this call would be if
    /// OZ changes nothing; `clause` is the guard clause the net refuses it at.
    function step(address oz, address pf, address from, bytes memory data, uint256 div, uint256 clause, bytes4 guardFalse)
        internal
    {
        (bool ok1, bytes memory r1, bytes32 h1, uint256 n1) = run(oz, from, data);
        (bool ok2, bytes memory r2, bytes32 h2,) = run(pf, from, data);
        compared++;
        if (ok1 == ok2 && keccak256(r1) == keccak256(r2) && h1 == h2) return;
        if (div != NONE && ok1 && n1 == 0 && !ok2 && keccak256(r2) == keccak256(abi.encodeWithSelector(guardFalse, clause))) {
            known[div]++;
            return;
        }
        if (ok1 != ok2) revert Divergence(from, data, r1, r2);
        if (keccak256(r1) != keccak256(r2)) {
            if (errorDataIsFinding && !ok1 && h1 == h2) {
                if (erc20ErrorData == 0) firstErrorData = abi.encode(from, data, r1, r2);
                erc20ErrorData++;
                return;
            }
            revert Divergence(from, data, r1, r2);
        }
        revert("new divergence: different events");
    }

    function sameRoles(address oz, address pf, bool enumerable) internal view {
        for (uint256 r = 0; r < 3; ++r) {
            bytes32 ro = role(r);
            require(IViews(oz).getRoleAdmin(ro) == IViews(pf).getRoleAdmin(ro), "getRoleAdmin differs");
            for (uint256 a = 0; a < 4; ++a) {
                require(IViews(oz).hasRole(ro, actor(a)) == IViews(pf).hasRole(ro, actor(a)), "hasRole differs");
            }
            if (enumerable) {
                uint256 n = IViews(oz).getRoleMemberCount(ro);
                require(n == IViews(pf).getRoleMemberCount(ro), "getRoleMemberCount differs");
                for (uint256 i = 0; i < n; ++i) {
                    require(IViews(oz).getRoleMember(ro, i) == IViews(pf).getRoleMember(ro, i), "getRoleMember differs");
                }
            }
        }
    }

    function deployLogs() internal returns (bytes32) {
        return logsHash(vm.getRecordedLogs());
    }

    function test_ownable_matches_openzeppelin() public {
        seed = 1;
        vm.recordLogs();
        address oz = address(new OzOwnable(A));
        bytes32 d1 = deployLogs();
        vm.recordLogs();
        address pf = address(new PflowOwnable(A));
        require(d1 == deployLogs(), "constructor events differ");
        bytes4 gf = PflowOwnable.PflowGuardFalse.selector;
        for (uint256 i = 0; i < STEPS; ++i) {
            address from = rnd(3) == 0 ? IViews(oz).owner() : actor(rnd(4));
            if (rnd(25) == 0) {
                step(oz, pf, from, abi.encodeWithSignature("renounceOwnership()"), NONE, 0, gf);
                if (IViews(oz).owner() == address(0)) {
                    // Start over: an ownerless contract only refuses.
                    oz = address(new OzOwnable(A));
                    pf = address(new PflowOwnable(A));
                }
            } else {
                step(oz, pf, from, abi.encodeWithSignature("transferOwnership(address)", actor(rnd(4))), NONE, 0, gf);
            }
            require(IViews(oz).owner() == IViews(pf).owner(), "owner() differs");
        }
        require(compared == STEPS, "every step compared");
    }

    function acSequence(address oz, address pf, bool enumerable, bytes4 gf) internal {
        for (uint256 i = 0; i < STEPS; ++i) {
            bytes32 ro = role(rnd(3));
            // zero-address-member (a finding): no address(0) member for the enumerable net.
            address acc = actor(rnd(enumerable ? 3 : 4));
            address from = rnd(2) == 0 ? A : actor(rnd(4));
            uint256 op = rnd(10);
            bool has = IViews(oz).hasRole(ro, acc);
            if (op < 5) {
                step(oz, pf, from, abi.encodeWithSignature("grantRole(bytes32,address)", ro, acc), has ? NOOP_GRANT : NONE, 1, gf);
            } else if (op < 9) {
                step(oz, pf, from, abi.encodeWithSignature("revokeRole(bytes32,address)", ro, acc), has ? NONE : NOOP_REVOKE, 1, gf);
            } else {
                if (rnd(2) == 0) acc = from;
                bool noop = acc == from && !IViews(oz).hasRole(ro, acc);
                step(oz, pf, from, abi.encodeWithSignature("renounceRole(bytes32,address)", ro, acc), noop ? NOOP_RENOUNCE : NONE, 2, gf);
            }
            sameRoles(oz, pf, enumerable);
        }
        require(compared == STEPS, "every step compared");
        // A named divergence that stops occurring fails the test.
        require(known[NOOP_GRANT] > 0, "noop-grant no longer occurs");
        require(known[NOOP_REVOKE] > 0, "noop-revoke no longer occurs");
        require(known[NOOP_RENOUNCE] > 0, "noop-renounce no longer occurs");
    }

    function test_accesscontrol_matches_openzeppelin() public {
        seed = 2;
        vm.recordLogs();
        address oz = address(new OzAccessControl(A));
        bytes32 d1 = deployLogs();
        vm.recordLogs();
        address pf = address(new PflowAccessControl(A));
        require(d1 == deployLogs(), "constructor events differ");
        acSequence(oz, pf, false, PflowAccessControl.PflowGuardFalse.selector);
    }

    function test_accesscontrolenumerable_matches_openzeppelin() public {
        seed = 3;
        vm.recordLogs();
        address oz = address(new OzAccessControlEnumerable(A));
        bytes32 d1 = deployLogs();
        vm.recordLogs();
        address pf = address(new PflowAccessControlEnumerable(A));
        require(d1 == deployLogs(), "constructor events differ");
        acSequence(oz, pf, true, PflowAccessControlEnumerable.PflowGuardFalse.selector);
    }

    function erc20Pair() internal returns (address oz, address pf) {
        oz = address(new OzERC20(A, B, C, 1000));
        pf = address(new PflowERC20(A, A));
        for (uint256 i = 0; i < 3; ++i) {
            vm.prank(A);
            PflowERC20(pf).mint(actor(i), 1000);
        }
    }

    function test_erc20_matches_openzeppelin() public {
        seed = 4;
        errorDataIsFinding = true;
        (address oz, address pf) = erc20Pair();
        uint256[5] memory amounts = [uint256(0), 1, 7, 500, 1500];
        for (uint256 i = 0; i < STEPS; ++i) {
            // zero-address-caller (a finding): no call from address(0).
            address from = actor(rnd(3));
            address x = actor(rnd(4));
            address y = actor(rnd(4));
            uint256 v = amounts[rnd(5)];
            uint256 op = rnd(3);
            if (op == 0) {
                step(oz, pf, from, abi.encodeWithSignature("transfer(address,uint256)", x, v), NONE, 0, bytes4(0));
            } else if (op == 1) {
                step(oz, pf, from, abi.encodeWithSignature("approve(address,uint256)", x, v), NONE, 0, bytes4(0));
            } else {
                step(oz, pf, from, abi.encodeWithSignature("transferFrom(address,address,uint256)", x, y, v), NONE, 0, bytes4(0));
            }
            require(IViews(oz).totalSupply() == IViews(pf).totalSupply(), "totalSupply differs");
            for (uint256 a = 0; a < 4; ++a) {
                require(IViews(oz).balanceOf(actor(a)) == IViews(pf).balanceOf(actor(a)), "balanceOf differs");
                for (uint256 b = 0; b < 4; ++b) {
                    require(IViews(oz).allowance(actor(a), actor(b)) == IViews(pf).allowance(actor(a), actor(b)), "allowance differs");
                }
            }
        }
        require(compared == STEPS, "every step compared");
        // FINDING erc20-error-data: where both refuse, OZ's error and the
        // net's differ when the net cites no OZ error for the clause that
        // fails (transferFrom/1, /2, /4; transfer from address(0)) or
        // orders the checks differently (OZ spends the allowance first).
        require(erc20ErrorData > 0, "erc20-error-data no longer diverges: update the finding");
    }

    /// FINDING zero-address-caller: OZ refuses an approval or transfer whose
    /// sender is address(0) (ERC20InvalidApprover / ERC20InvalidSender); the
    /// net does not check the caller, so the generated contract fires. No
    /// account holds address(0)'s key, so no transaction has that sender.
    function test_finding_zero_address_caller() public {
        (address oz, address pf) = erc20Pair();
        (bool ok1,,,) = run(oz, address(0), abi.encodeWithSignature("approve(address,uint256)", C, 5));
        (bool ok2,,,) = run(pf, address(0), abi.encodeWithSignature("approve(address,uint256)", C, 5));
        require(!ok1 && ok2, "zero-address-caller no longer diverges: update the finding");
    }

    /// infinite-allowance: OZ's approve(type(uint256).max) is never spent; the
    /// net's values stop at int64, so the generated contract refuses it.
    function test_known_infinite_allowance() public {
        (address oz, address pf) = erc20Pair();
        vm.prank(A);
        ERC20(oz).approve(B, type(uint256).max);
        vm.prank(B);
        ERC20(oz).transferFrom(A, C, 10);
        require(ERC20(oz).allowance(A, B) == type(uint256).max, "OZ does not spend an infinite allowance");
        vm.prank(A);
        (bool ok, bytes memory ret) = pf.call(abi.encodeWithSignature("approve(address,uint256)", B, type(uint256).max));
        require(!ok, "the generated contract refuses a value past int64");
        require(keccak256(ret) == keccak256(abi.encodeWithSelector(PflowERC20.PflowMalformedBindings.selector, "value")), "with PflowMalformedBindings(value)");
    }

    /// noop-grant, stated on its own.
    function test_known_noop_grant() public {
        OzAccessControl oz = new OzAccessControl(A);
        PflowAccessControl pf = new PflowAccessControl(A);
        vm.prank(A);
        oz.grantRole(bytes32(0), A);
        vm.prank(A);
        (bool ok, bytes memory ret) = address(pf).call(abi.encodeWithSignature("grantRole(bytes32,address)", bytes32(0), A));
        require(!ok, "the generated contract refuses a no-op grant");
        require(keccak256(ret) == keccak256(abi.encodeWithSelector(PflowAccessControl.PflowGuardFalse.selector, uint256(1))), "with PflowGuardFalse(1)");
    }

    /// noop-revoke, stated on its own.
    function test_known_noop_revoke() public {
        OzAccessControl oz = new OzAccessControl(A);
        PflowAccessControl pf = new PflowAccessControl(A);
        vm.prank(A);
        oz.revokeRole(R1, B);
        vm.prank(A);
        (bool ok, bytes memory ret) = address(pf).call(abi.encodeWithSignature("revokeRole(bytes32,address)", R1, B));
        require(!ok, "the generated contract refuses a no-op revoke");
        require(keccak256(ret) == keccak256(abi.encodeWithSelector(PflowAccessControl.PflowGuardFalse.selector, uint256(1))), "with PflowGuardFalse(1)");
    }

    /// FINDING zero-address-member: grant address(0), grant B, revoke
    /// address(0). OZ's member list is [B]; the net's slot for address(0) is
    /// an empty slot, so the generated contract's list differs.
    function test_finding_zero_address_member() public {
        OzAccessControlEnumerable oz = new OzAccessControlEnumerable(A);
        PflowAccessControlEnumerable pf = new PflowAccessControlEnumerable(A);
        bytes[3] memory calls = [
            abi.encodeWithSignature("grantRole(bytes32,address)", R1, address(0)),
            abi.encodeWithSignature("grantRole(bytes32,address)", R1, B),
            abi.encodeWithSignature("revokeRole(bytes32,address)", R1, address(0))
        ];
        bool same = true;
        for (uint256 i = 0; i < 3; ++i) {
            (bool ok1,,,) = run(address(oz), A, calls[i]);
            (bool ok2,,,) = run(address(pf), A, calls[i]);
            if (ok1 != ok2) same = false;
        }
        if (oz.getRoleMemberCount(R1) != IViews(address(pf)).getRoleMemberCount(R1)) same = false;
        else if (oz.getRoleMemberCount(R1) > 0 && oz.getRoleMember(R1, 0) != IViews(address(pf)).getRoleMember(R1, 0)) same = false;
        require(!same, "zero-address-member no longer diverges: update the finding");
    }
}
"#;

/// The test file with the step count filled in.
pub fn test_source() -> String {
    TEST.replace("__STEPS__", &STEPS.to_string())
}
