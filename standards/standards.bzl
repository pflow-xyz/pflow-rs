"""The canonical standards as Bazel data: one row of the standard x backend
matrix per name (docs/bazel.md).

STANDARDS is pflow_tokenmodel::standards::all(), in its order, named as there
after `pflow/`. The splits fail the build when it and the data differ
(//standards:split against testdata/standards.json, //backends/cel:split
against conformance.json, both generated from standards::all() and held to the
generator by cargo's own tests), so a new standard cannot go unverified: add
it here. Consumers (pflow-cosmwasm, pflow-solana) load this file through the
pflow_rs module dep.
"""

STANDARDS = [
    "Ownable",
    "AccessControl",
    "AccessControlEnumerable",
    "ERC20",
    "ERC721",
    "ERC1155",
    "ERC2612",
    "ERC1363",
    "ERC4626",
    "ERC4907",
    "ERC5192",
    "ERC5725",
    "ZKPoll",
    "Combined",
]

# The frozen nets conformance.json keeps from version 1 besides the standards:
# go-pflow's and bitwrap-io's ERC examples (pflow_tokenmodel::erc) and
# pflow-cel's own Gate and Shop. Same list as go-pflow's cel/conformance.bzl.
LEGACY_NETS = [
    "go-pflow/ERC20Token",
    "go-pflow/ERC721Token",
    "go-pflow/ERC1155Token",
    "bitwrap/ERC20",
    "bitwrap/ERC721",
    "bitwrap/ERC1155",
    "bitwrap/ERC4626",
    "bitwrap/ERC5725",
    "bitwrap/ZKPoll",
    "bitwrap/Combined",
    "pflow-cel/Gate",
    "pflow-cel/Shop",
]

# The standards pflow-solidity's OpenZeppelin 5.1.0 differential covers
# (pflow_solidity::standard::differential::covered(); emit_standard fails when
# this and that differ).
DIFFERENTIAL = [
    "Ownable",
    "AccessControl",
    "AccessControlEnumerable",
    "ERC20",
    "ERC721",
    "ERC1155",
]

def standard_id(std):
    """ERC20 -> pflow/ERC20, the net id."""
    return "pflow/" + std

def net_slug(net):
    """go-pflow/ERC20Token -> go_pflow_ERC20Token (go-pflow's naming)."""
    return "".join([c if c.isalnum() else "_" for c in net.elems()])

def std_tags(std, backend):
    """The tags every matrix target carries, so a slice of the matrix is
    `bazel test //... --test_tag_filters=std:ERC20` (or backend:solidity)."""
    return ["std:" + std, "backend:" + backend]
