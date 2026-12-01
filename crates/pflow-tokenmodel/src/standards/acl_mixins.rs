//! OpenZeppelin `Ownable`, `AccessControl` and `AccessControlEnumerable`
//! (Contracts 5.x, MIT) as mixins: places and actions added to a standard
//! under construction, so every standard that needs them composes the same
//! ones.

use serde_json::json;

use super::build::{oz, B};
use super::Standard;
use crate::acl::{DEFAULT_ADMIN_ROLE_ID, OWNER, ROLES, ROLE_ADMIN};

/// The minter role's name.
pub const MINTER_ROLE: &str = "MINTER_ROLE";
/// `keccak256("MINTER_ROLE")`, as OpenZeppelin's presets define it.
pub const MINTER_ROLE_ID: &str =
    "0x9f2df0fed2c77648de5860a4cc508cd0818c85b8b8a1ab4ceeef8d981c8956a6";

fn ozr(member: &str) -> String {
    oz("access", "Ownable", member)
}

fn acr(contract: &str, member: &str) -> String {
    oz("access", contract, member)
}

/// Adds OpenZeppelin `Ownable` to `b`: the `owner` place, seeded from the
/// genesis parameter `initialOwner` (OZ's constructor argument),
/// `transferOwnership` and `renounceOwnership` (both `onlyOwner`), the
/// `OwnershipTransferred` event and OZ's two errors. No `Ownable2Step`.
pub fn ownable(b: &mut B) {
    b.genesis("initialOwner", "address");
    b.place(OWNER, "address", true, Some(json!("$initialOwner")));

    b.action(
        "transferOwnership",
        "onlyOwner",
        "newOwner != address(0)",
        "OwnershipTransferred",
    );
    b.eb(
        "transferOwnership",
        &[("previousOwner", "caller"), ("newOwner", "newOwner")],
    );
    b.err("transferOwnership", 1, "OwnableInvalidOwner", &["address(0)"]);
    b.arc(OWNER, "transferOwnership", &[], "");
    b.arc("transferOwnership", OWNER, &[], "newOwner");

    b.action("renounceOwnership", "onlyOwner", "", "OwnershipTransferred");
    b.eb(
        "renounceOwnership",
        &[("previousOwner", "caller"), ("newOwner", "address(0)")],
    );
    b.arc(OWNER, "renounceOwnership", &[], "");

    b.event(
        "OwnershipTransferred",
        &[
            ("previousOwner", "address", true),
            ("newOwner", "address", true),
        ],
    );
    b.error("OwnableUnauthorizedAccount", &[("account", "address")]);
    b.error("OwnableInvalidOwner", &[("owner", "address")]);

    b.r("place", OWNER, ozr("owner--"))
        .r("place", OWNER, ozr("_owner"))
        .r(
            "transition",
            "transferOwnership",
            ozr("transferOwnership-address-"),
        )
        .r(
            "transition",
            "renounceOwnership",
            ozr("renounceOwnership--"),
        )
        .r(
            "event",
            "OwnershipTransferred",
            ozr("OwnershipTransferred-address-address-"),
        );
}

/// Adds OpenZeppelin `AccessControl` (and, with `enumerable`,
/// `AccessControlEnumerable`) to `b`.
///
/// `grants` are the roles the deployment starts with, besides
/// `DEFAULT_ADMIN_ROLE` for the genesis parameter `defaultAdmin`: `(role
/// name, role id, genesis parameter)`, as OZ's wizard constructors take
/// `(defaultAdmin, minter)`. Every declared role is administered by
/// `DEFAULT_ADMIN_ROLE`; OZ's `_setRoleAdmin` is internal, so the net has
/// no action for it. The deployment declares each granted role's admin as
/// an OZ constructor does with `_setRoleAdmin(role, DEFAULT_ADMIN_ROLE)`,
/// so `RoleAdminChanged(role, DEFAULT_ADMIN_ROLE, DEFAULT_ADMIN_ROLE)` is
/// emitted at genesis for it (`Schema::genesis_events`).
///
/// With `enumerable`, membership is kept as OZ's `EnumerableSet` keeps it:
/// `roleMembers[role]` (1-based slots), `roleMemberCount[role]` and
/// `roleMemberPositions[role][account]`, the account's slot (0: absent),
/// so `address(0)` can be a member and a revoke finds its slot in the
/// net. The last member moves into a revoked slot (swap and pop).
///
/// Granting a role an account holds, or revoking one it does not, is a
/// silent no-op in OpenZeppelin; here it is not a firing (the guard
/// refuses it), since a firing that changes nothing has nothing to emit.
pub fn access_control(b: &mut B, enumerable: bool, grants: &[(&str, &str, &str)]) {
    b.genesis("defaultAdmin", "address");
    b.role("DEFAULT_ADMIN_ROLE", DEFAULT_ADMIN_ROLE_ID, "");
    let mut roles = serde_json::Map::new();
    let mut members = serde_json::Map::new();
    let mut counts = serde_json::Map::new();
    let mut positions = serde_json::Map::new();
    roles.insert(DEFAULT_ADMIN_ROLE_ID.into(), json!({"$defaultAdmin": true}));
    members.insert(DEFAULT_ADMIN_ROLE_ID.into(), json!({"1": "$defaultAdmin"}));
    counts.insert(DEFAULT_ADMIN_ROLE_ID.into(), json!(1));
    positions.insert(DEFAULT_ADMIN_ROLE_ID.into(), json!({"$defaultAdmin": 1}));
    for (name, id, param) in grants {
        b.role(name, id, "");
        b.genesis(param, "address");
        roles.insert(id.to_string(), json!({ format!("${param}"): true }));
        members.insert(id.to_string(), json!({ "1": format!("${param}") }));
        counts.insert(id.to_string(), json!(1));
        positions.insert(id.to_string(), json!({ format!("${param}"): 1 }));
        b.genesis_event(
            "RoleAdminChanged",
            &[
                ("role", name),
                ("previousAdminRole", "DEFAULT_ADMIN_ROLE"),
                ("newAdminRole", "DEFAULT_ADMIN_ROLE"),
            ],
        );
    }
    b.place(
        ROLES,
        "map[bytes32]map[address]bool",
        true,
        Some(serde_json::Value::Object(roles)),
    );
    b.place(ROLE_ADMIN, "map[bytes32]bytes32", true, None);
    if enumerable {
        b.place(
            "roleMembers",
            "map[bytes32]map[uint256]address",
            true,
            Some(serde_json::Value::Object(members)),
        );
        b.place(
            "roleMemberCount",
            "map[bytes32]uint256",
            true,
            Some(serde_json::Value::Object(counts)),
        );
        b.place(
            "roleMemberPositions",
            "map[bytes32]map[address]uint256",
            true,
            Some(serde_json::Value::Object(positions)),
        );
    }
    let admin = "onlyRole(getRoleAdmin(role))";

    // grantRole(role, account)
    let g = if enumerable {
        "!hasRole(role, account) && index == roleMemberCount[role] + 1"
    } else {
        "!hasRole(role, account)"
    };
    b.action("grantRole", admin, g, "RoleGranted");
    b.eb(
        "grantRole",
        &[
            ("role", "role"),
            ("account", "account"),
            ("sender", "caller"),
        ],
    );
    b.arc("grantRole", ROLES, &["role", "account"], "true");
    if enumerable {
        b.arc("grantRole", "roleMembers", &["role", "index"], "account");
        b.arc("grantRole", "roleMemberCount", &["role"], "1");
        b.arc("grantRole", "roleMemberPositions", &["role", "account"], "index");
    }

    // revokeRole(role, account) and renounceRole(role, callerConfirmation)
    for (t, who, pre) in [
        ("revokeRole", "account", ""),
        (
            "renounceRole",
            "callerConfirmation",
            "callerConfirmation == caller && ",
        ),
    ] {
        // EnumerableSet._remove: the account's slot from its position; the
        // last member moves there (its position drops by `shift`), or
        // nothing moves when the account was last.
        let g = if enumerable {
            format!(
                "{pre}hasRole(role, {who}) && index == roleMemberPositions[role][{who}] && count == roleMemberCount[role] && shift == roleMemberCount[role] - index && ((index == count && moved == address(0)) || (index != count && moved == roleMembers[role][count]))"
            )
        } else {
            format!("{pre}hasRole(role, {who})")
        };
        b.action(
            t,
            if t == "revokeRole" { admin } else { "" },
            &g,
            "RoleRevoked",
        );
        b.eb(
            t,
            &[("role", "role"), ("account", who), ("sender", "caller")],
        );
        b.arc(ROLES, t, &["role", who], "");
        if enumerable {
            b.arc("roleMembers", t, &["role", "count"], "");
            b.arc("roleMemberCount", t, &["role"], "1");
            b.arc("roleMemberPositions", t, &["role", who], "index");
            b.arc("roleMemberPositions", t, &["role", "moved"], "shift");
            b.arc(t, "roleMembers", &["role", "index"], "moved");
        }
        if t == "renounceRole" {
            b.err(t, 1, "AccessControlBadConfirmation", &[]);
        }
    }

    b.event(
        "RoleGranted",
        &[
            ("role", "bytes32", true),
            ("account", "address", true),
            ("sender", "address", true),
        ],
    );
    b.event(
        "RoleRevoked",
        &[
            ("role", "bytes32", true),
            ("account", "address", true),
            ("sender", "address", true),
        ],
    );
    b.event(
        "RoleAdminChanged",
        &[
            ("role", "bytes32", true),
            ("previousAdminRole", "bytes32", true),
            ("newAdminRole", "bytes32", true),
        ],
    );
    b.error(
        "AccessControlUnauthorizedAccount",
        &[("account", "address"), ("neededRole", "bytes32")],
    );
    b.error("AccessControlBadConfirmation", &[]);
    b.interface("IAccessControl", "0x7965db0b");
    if enumerable {
        b.interface("IAccessControlEnumerable", "0x5a05180f");
    }

    let c = "AccessControl";
    b.r("place", ROLES, acr(c, "_roles"))
        .r("place", ROLES, acr(c, "hasRole-bytes32-address-"))
        .r("place", ROLE_ADMIN, acr(c, "getRoleAdmin-bytes32-"))
        .r(
            "role",
            "DEFAULT_ADMIN_ROLE",
            acr(c, "DEFAULT_ADMIN_ROLE-bytes32"),
        )
        .r(
            "transition",
            "grantRole",
            acr(c, "grantRole-bytes32-address-"),
        )
        .r(
            "transition",
            "revokeRole",
            acr(c, "revokeRole-bytes32-address-"),
        )
        .r(
            "transition",
            "renounceRole",
            acr(c, "renounceRole-bytes32-address-"),
        )
        .r(
            "event",
            "RoleGranted",
            acr("IAccessControl", "RoleGranted-bytes32-address-address-"),
        )
        .r(
            "event",
            "RoleRevoked",
            acr("IAccessControl", "RoleRevoked-bytes32-address-address-"),
        )
        .r(
            "event",
            "RoleAdminChanged",
            acr(
                "IAccessControl",
                "RoleAdminChanged-bytes32-bytes32-bytes32-",
            ),
        );
    for (name, _, _) in grants {
        b.r("role", name, acr(c, "onlyRole-bytes32-"));
    }
    if enumerable {
        let e = "AccessControlEnumerable";
        b.r(
            "place",
            "roleMembers",
            acr(e, "getRoleMember-bytes32-uint256-"),
        )
        .r("place", "roleMembers", acr(e, "_roleMembers"))
        .r(
            "place",
            "roleMemberCount",
            acr(e, "getRoleMemberCount-bytes32-"),
        )
        .r("place", "roleMemberPositions", acr(e, "_roleMembers"))
        .r(
            "place",
            "roleMemberPositions",
            oz("utils", "EnumerableSet", "_positions"),
        );
    }
}

pub(super) fn ownable_standard() -> Standard {
    let mut b = B::new("Ownable");
    ownable(&mut b);
    b.finish(
        "Ownable: single-owner access control",
        vec![oz("access", "Ownable", "")],
        &["OpenZeppelin Contracts 5.x access/Ownable.sol (MIT): names, events, errors"],
    )
}

pub(super) fn access_control_standard(enumerable: bool) -> Standard {
    let name = if enumerable {
        "AccessControlEnumerable"
    } else {
        "AccessControl"
    };
    let mut b = B::new(name);
    access_control(&mut b, enumerable, &[]);
    let mut refs = vec![oz("access", "AccessControl", "")];
    let mut prov =
        vec!["OpenZeppelin Contracts 5.x access/AccessControl.sol (MIT): names, events, errors"];
    if enumerable {
        refs.push(oz("access", "AccessControlEnumerable", ""));
        prov.push("OpenZeppelin Contracts 5.x access/extensions/AccessControlEnumerable.sol and utils/structs/EnumerableSet.sol (MIT): getRoleMember / getRoleMemberCount; members are kept in 1-based slots with a 1-based position per account (0: absent), and the last member moves into a revoked slot, as EnumerableSet does");
        b.part("pflow/AccessControl");
    }
    b.finish(
        if enumerable {
            "AccessControlEnumerable: role-based access control with member enumeration"
        } else {
            "AccessControl: role-based access control"
        },
        refs,
        &prov,
    )
}
