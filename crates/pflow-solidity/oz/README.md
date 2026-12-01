# Vendored OpenZeppelin Contracts

Thirteen files of [OpenZeppelin Contracts](https://github.com/OpenZeppelin/openzeppelin-contracts)
**v5.1.0** (commit `69c8def5f222ff96f2b5beff05dfba996368aa79`), unmodified, under their MIT
license (`LICENSE`). They are not part of the generated contracts: `src/standard/oz.rs` writes
them into the Foundry project `make verify-solidity` builds, where the differential tests run
OpenZeppelin's `Ownable`, `AccessControl` and `AccessControlEnumerable` beside the contracts
pflow-solidity generates from `pflow/Ownable`, `pflow/AccessControl` and
`pflow/AccessControlEnumerable`, on the same call sequence, and compare return data, reverts,
events and state.

To update: copy the same paths from a newer tag's `contracts/` and change the version here.
