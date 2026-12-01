# The backends: what differs by platform, on purpose

Four backends implement `pflow_tokenmodel::standards::all()`
([standards.md](standards.md)): pflow-solidity (EVM, this repo),
[pflow-solana](https://github.com/pflow-xyz/pflow-solana) (Anchor),
[pflow-cosmwasm](https://github.com/pflow-xyz/pflow-cosmwasm) and pflow-cel
(validation, in Rust here and in Go in go-pflow's `cel`). They are held to
the same conformance vectors (pflow-cel's `conformance.json`, v5) and count
against the same denominator ([README](../README.md#one-denominator)).

A survey of 60 divergences between the four (the reflection pass, December
2026) ruled each one either *uniform* (made the same everywhere: the
conformance v4 changes in standards.md, the converged `Pflow*` error names)
or *document*: an inherent difference of the platform, kept, and recorded
here. A difference not in this table is a bug in one backend. The Solana
column follows pflow-solana's README; the CosmWasm column records what the
survey found, and pflow-cosmwasm's own docs are authoritative for its
details.

## The receiver hook: one rule

Row 20 below is no longer a difference. On every backend:

- **Success path:** the receiver hook (`onERC721Received`,
  `onERC1155Received`/`BatchReceived`, `onTransferReceived`,
  `onApprovalReceived`) is called after the effect and the event, as
  OpenZeppelin calls it after its writes.
- **Failure naming:** a refusal names the net's first failing clause, where
  the hook's answer is a guard binding (`receiverAccepted`,
  `spenderAccepted`): clauses in guard order, the whole guard before the
  effect (`pflow_tokenmodel::firing`). A clause before the receiver's is
  named without asking the hook. When a clause after the receiver's fails
  (ERC-4907/5192 `safeTransferFrom` clause 6), or the effect fails (a short
  ERC-1155 batch, a mint past `int64`), the backend asks the hook first
  (the transaction reverts either way) and names the receiver's clause if
  it refuses, the other failure if it accepts. That is the only path on
  which the hook is asked before a complete effect.

Conformance v5 holds it: for each transition with a hook, the hook refusing
together with each other clause and with the effect (standards.md,
*Conformance v5*). OpenZeppelin's own order differs in one such case, the
ruled divergence `receiver-before-balance` (row 14).

## Inherent platform differences

| # | difference | Solidity (EVM) | Solana (Anchor) | CosmWasm | CEL (Rust, Go) |
|---|---|---|---|---|---|
| 1 | entry-point casing | OZ's ABI: `transferFrom`, `safeMint`, `supportsInterface` | Anchor instructions in snake_case: `transfer_from`, `safe_mint`, `supports_interface` | `ExecuteMsg` / `QueryMsg` variants, snake_case on the wire (`transfer_from`) | the net's transition ids (`transferFrom`) |
| 2 | guard-pinned arguments (`current`, `shares`, `index`, `count`, `shift`, `moved`) | derived from storage by the external function, to keep OZ's ABI; the internal firing still checks the clause | instruction arguments the guard checks; a wrong one is refused | message fields the guard checks; a wrong one is refused | bindings the guard checks |
| 3 | event encoding | EVM logs: `keccak256` of the signature as topic 0, indexed fields as topics, the rest ABI-encoded data | Anchor `#[event]` (Borsh, discriminator of the event's name) | `Response` attributes and events (strings), the action named by an attribute | none; the effect is the output marking |
| 4 | an access failure that names no OZ error | OZ's `OwnableUnauthorizedAccount` / `AccessControlUnauthorizedAccount` | the same names, as Anchor error codes (`6000 +` index; no arguments) | the same where the net maps one, else the contract's `Unauthorized` fallback | `unauthorized`, with the access modifier's error |
| 5 | numeric domain | `uint256` storage, every place held to int64 by `_pflowInc`/`_pflowDec` (`PflowOverflow` / `PflowUnderflow`) | `u64` arguments and accounts, held to int64 | `Uint128`/`u64`, held to int64 | int64, CEL's integer |
| 6 | infinite allowance, `type(uint256).max` | not modelled: `approve(max)` is `PflowOverflow` (ruled divergence `infinite-allowance`, standards judgment call 7) | not expressible: `u64` | not expressible below int64 | out of range |
| 7 | the clock | `block.timestamp`, seconds, any `uint256` (`vm.warp(10^12)` runs) | Clock sysvar `unix_timestamp`, `i64` seconds | `env.block.time`, a `Timestamp` in u64 nanoseconds: at most 18446744073 s, so `now = 10^12` cannot be expressed (`not_a_call: timestamp_range`) | the `now` binding, int64 |
| 8 | storage of a map entry that returns to zero | a mapping slot set to zero | its PDA is **closed** and the rent returned to the caller; the accounts are exactly the non-zero entries | the key is removed | absent and zero are the same marking |
| 9 | rent and storage fees | gas only | the caller pays rent for each entry PDA it creates | gas only | none |
| 10 | map arity and key types | nested `mapping`s, any key type | one PDA per entry, seeds `[place, k1, .., kn]`; keys must fit a seed (32 bytes each) | `Map<(K1, .., Kn), V>`; addresses as bech32 `Addr` strings | JSON objects, keys as strings (integers in canonical decimal) |
| 11 | ERC-721 `setApprovalForAll`'s `approved` | required (`bool`) | required | optional in the message (`isApproved`), the value-less arc's default `true` when absent | `isApproved` bound, else `true` (the value-less-arc rule) |
| 12 | strings (genesis metadata: `name`, `symbol`, `baseURI`) | any length | at most 128 bytes each, in the `Metadata` PDA | any length | any length |
| 13 | where ACL state lives | contract storage, the net's places | ordinary PDAs like any place; no built-in authority | contract storage | the marking |
| 14 | ruled OZ divergences | `noop-grant`, `noop-revoke`, `noop-renounce`, `infinite-allowance`, `zero-address-caller`, `batch-of-one-event`, `batch-balance-error`, `receiver-before-balance` ([solidity.md](solidity.md#openzeppelin-differential)) | the same rules, where the instruction exists | the same rules | the net's rules (no OZ to compare) |
| 15 | the zero address as caller | `vm.prank(address(0))` runs (`zero-address-caller`) | `Pubkey::default()` has no private key: no call (`not_a_call: zero_caller`) | no signer for an empty address: no call | a binding like any other |
| 16 | role id encoding | `bytes32`, `keccak256("MINTER_ROLE")` | `[u8; 32]`, the same bytes | a hex string of the same bytes | `0x` + 64 lowercase hex digits |
| 17 | view bindings (`maxWithdraw`, `maxRedeem`, `vestedAmount`) | computed by the contract (`maxWithdraw(owner)`, `vestedPayout(tokenId)` at the block time) | computed in the instruction from the program's accounts | computed in `execute` (or a query) | handed in; the vectors carry `standards::reference`'s value |
| 18 | a bad ERC-2612 signature | `ecrecover` gives `address(0)` (and so does a high-`s` signature), which fails `signer == owner` | no verified ed25519 instruction: `Pubkey::default()` | a failed `secp256k1_verify`: the zero signer | the `signer` binding as handed in |
| 19 | a receiver that is a plain account | an EOA accepts for ERC-721/1155 and refuses for ERC-1363 (`code.length`) | the same rule for a non-program account | the same rule for an address that is not a contract | the `receiverAccepted` binding as handed in |
| 20 | the receiver hook's timing | on success after the effect and the event, as OZ; on a refusal whose named error the hook's answer decides (a clause after the receiver's, or the effect, fails), asked before `_pflow_t_after` names it (below) | the same: the CPI after every write and event, asked first on such a refusal (pflow-solana `b96dbcb`) | a `SubMsg` after the effect, `reply_on_error`; the same naming rule applies | not run: `receiverAccepted` is a binding, and the error is the first failing clause in guard order |
| 21 | ZKPoll's verifier | `IPflowVerifier`, a stub contract in tests | `rt::stub_verify`: a proof is valid iff it is the byte `1` | a stub verifier query | the `proofValid` binding |
| | | Three stubs, none of them Groth16: a deployment supplies a real verifier (on Solana the alt_bn128 syscalls). The net needs only the verdict. | | | |
| 22 | refused legacy nets | the frozen `erc::` nets compile through `codegen`, not `standard` | refused at generation (`map[string]bool`, bitwrap's ZKPoll / ERC-4626 / ERC-5725) | refused at generation, as on Solana | validated like any net |
| 23 | running the program twice | once per call | once per call | its test VM runs each execute twice; the only backend that does | once per vector |
| 24 | the conformance harness | Foundry: `<Name>Harness`, one test per vector, revert data compared byte for byte | LiteSVM: one harness for every program, `spec.json` per program, errors compared by name | its own harness over the vectors, errors compared by name | `validate_firing` per vector |
| 25 | views and ERC-165 | `function`s; `supportsInterface(bytes4)` | view instructions with return data; `supports_interface([u8; 4])` answering for the EVM ids | `QueryMsg` variants; `SupportsInterface { interface_id }` answering for the EVM ids | not views; `Schema.views` / `Schema.interfaces` are data |

The vector classes in rows 7 and 15 (and `missing_binding`, `malformed_marking`,
`field_omitted`, `negative_uint`) are the conformance file's `not_a_call`
vocabulary (standards.md, v2.2). Each backend skips the classes it cannot
express and says which in its realization manifest.

## EIP-712 profile per chain

ERC-2612's `permit` signs `Permit(owner, spender, value, nonces[owner],
deadline)` under an EIP-712 domain whose `name` is the token's name and
`version` is `"1"`. What binds the signature to one deployment, and what
signs, differs by chain:

| chain | signature scheme | the signer | domain binding | verified by |
|---|---|---|---|---|
| Solidity (EVM) | secp256k1, `(v, r, s)`, low `s` (EIP-2) | the 20-byte address `ecrecover` returns | `chainId` (`block.chainid`) and `verifyingContract` (the contract's address), as `uint256` and `address` | `ecrecover` over the EIP-712 digest |
| CosmWasm | secp256k1 | the bech32 address of the public key | `chainId` and `verifyingContract` as **strings** (the chain id, the contract's bech32 address) | `deps.api.secp256k1_verify` over the same digest |
| Solana (Anchor) | ed25519 | the `Pubkey` that signed | the **program id** in place of `chainId` and `verifyingContract` | the ed25519 program, in the instruction before `permit`, read through the instructions sysvar |
| CEL | none | the `signer` binding | none | not verified: validation is handed the recovered signer |
