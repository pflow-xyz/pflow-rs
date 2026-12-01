# The canonical contract standards

`pflow_tokenmodel::standards::all()` is the contract set every backend
implements identically: pflow-solidity (EVM), pflow-solana (Anchor),
pflow-cosmwasm, and pflow-cel in Rust and Go. Each entry is one reference
schema with a stable id. Every backend's verify, every README parity table and
pflow-cel's conformance vectors are generated from this list, not from a list
of their own.

The list is also data: `crates/pflow-tokenmodel/testdata/standards.json`, from
`cargo run -p pflow-tokenmodel --example standards_dump`, has deterministic
bytes, and a test fails if it is stale. The pflow ontology's contract graph
(`crates/pflow-contract-manifest`) reads it instead of reading Rust.

## The list

| # | id | standard | composes | ACL | bindings | struct states |
|---|---|---|---|---|---|---|
| 1 | `pflow/Ownable` | OZ `Ownable` | | onlyOwner | | |
| 2 | `pflow/AccessControl` | OZ `AccessControl` | | onlyRole(getRoleAdmin(role)) | | |
| 3 | `pflow/AccessControlEnumerable` | OZ `AccessControlEnumerable` | AccessControl | onlyRole(getRoleAdmin(role)) | | |
| 4 | `pflow/ERC20` | EIP-20, OZ ERC20 + ERC20Burnable | AccessControl | mint: onlyRole(MINTER_ROLE) | | |
| 5 | `pflow/ERC721` | EIP-721, OZ ERC721 + ERC721Burnable | AccessControl | safeMint: onlyRole(MINTER_ROLE) | receiverAccepted | |
| 6 | `pflow/ERC1155` | EIP-1155, OZ ERC1155 + Burnable + Supply | AccessControl | mint, mintBatch: onlyRole(MINTER_ROLE) | receiverAccepted | |
| 7 | `pflow/ERC2612` | EIP-2612, OZ ERC20Permit | ERC20 | as ERC20 | now, signer | |
| 8 | `pflow/ERC1363` | EIP-1363 | ERC20 | as ERC20 | receiverAccepted, spenderAccepted | |
| 9 | `pflow/ERC4626` | EIP-4626, OZ ERC4626 | Ownable, ERC20 (shares) | fundAssets, harvest: onlyOwner | maxWithdraw, maxRedeem | |
| 10 | `pflow/ERC4907` | EIP-4907 | ERC721 | as ERC721 | receiverAccepted | |
| 11 | `pflow/ERC5192` | EIP-5192 | ERC721 | as ERC721 | receiverAccepted | |
| 12 | `pflow/ERC5725` | EIP-5725 | Ownable, ERC721 | fundPayout: onlyOwner | vestedAmount, now | `VestingSchedule` |
| 13 | `pflow/ZKPoll` | bitwrap vote | Ownable | createPoll, registerVoter, closePoll: onlyOwner | proofValid | |
| 14 | `pflow/Combined` | bitwrap combined | AccessControl; ERC20, ERC1155, ERC4626, ERC5725 | mints, vaultHarvest: onlyRole(MINTER_ROLE) | all of the parts' | `VestingSchedule` |

go-pflow's Counter and TestToken stay test fixtures and are not in the list.
`erc::go_pflow` and `erc::bitwrap` stay as they are: they are frozen goldens.
pflow-solidity's byte-parity tests and `erc-goldens.lock` hold them to the Go
sources.

## What a schema can say now

These fields were added to `pflow_tokenmodel::schema`. Every one is optional
and omitted from JSON when empty, so older schemas serialize byte for byte as
before.

| field | meaning |
|---|---|
| `Action.access` | `onlyOwner` or `onlyRole(R)`. `R` is a declared role name or a bytes32 expression such as `getRoleAdmin(role)`. It desugars to a guard conjunct (below), is checked before the guard, and a firing that fails it is `unauthorized`. |
| `Action.bindings` | `[{name, type, source, call}]`: values the transaction carries from outside the net. The guard reads each one by name. `source` is `clock`, `view`, `signature`, `callback` or `verifier`, and `call` says what the value is, in the standard's own terms. |
| `Schema.roles` | `[{name, id, admin}]`. `id` is the role's bytes32, `keccak256(name)`, or zero for `DEFAULT_ADMIN_ROLE`. An empty `admin` means `DEFAULT_ADMIN_ROLE`. |
| `Schema.types` | `[{name, fields: [{name, type}]}]`: a struct value type. Its zero value has every field at zero, so a missing key reads as that zero. |
| `Schema.genesis` | `[{name, type}]`: deployment parameters. A state's `initial` names one as `"$name"`, as a value or as an object key. `Schema::instantiate(args)` substitutes them. For a contract they are constructor arguments. |
| `Schema.errors` | OpenZeppelin's custom errors, for backends that revert with them. |
| `Action.errors` | `[{clause, error, args}]`: the custom error clause `n` (1-based top-level `&&` conjunct, as written) reverts with, its arguments guard expressions. A refusal names the error of the first clause that does not hold (`Violation::error`, conformance `expect.error`). v2.1. |
| `Action.emits` | `[{event, bindings, when}]`: events emitted after the declared one, each when `when` holds (EIP-5192 `Locked`). v2.1. |
| `Schema.genesis_events` | Events the deployment emits after writing the initial marking (`RoleAdminChanged`). v2.1. |
| `Schema.views` | `[{name, params, returns, value, require, error}]`: declared read-only functions. `value` is `$param` (a genesis parameter) or `concat($baseURI, tokenId)` (OZ's `tokenURI` rule); `require` must hold, else `error`. `instantiate` substitutes the parameters. v2.1. |
| `Schema.interfaces` | `[{name, id}]`: the ERC-165 interfaces `supportsInterface` reports, IERC165 included. v2.1. |
| `Binding.receiver` | For a `callback` binding, the argument the hook is called on (`to` for `receiverAccepted`, `spender` for `spenderAccepted`), read off the call text's `<arg>.code.length` when the schema is built. v2.2. |
| `Arc.batch` | The arc applies once per element of its array bindings (`ids`, `values`), with scalar bindings repeated. Arrays of different lengths are `malformed_bindings`. |
| arc value literals | An integer, `true` or `false`. |

### Access control is in the net

`pflow_tokenmodel::acl`. The ACL state is places, so it is part of the marking
and of the model:

- `owner: address` (OZ `Ownable._owner`);
- `roles: map[bytes32]map[address]bool` (`AccessControl._roles`);
- `roleAdmin: map[bytes32]bytes32` (`getRoleAdmin`). A missing entry is the
  zero bytes32, which is `DEFAULT_ADMIN_ROLE`, as in OZ;
- with enumeration, also `roleMembers: map[bytes32]map[uint256]address`
  (1-based slots), `roleMemberCount: map[bytes32]uint256` and
  `roleMemberPositions: map[bytes32]map[address]uint256` (each member's
  slot, 0 when absent), as OZ's `EnumerableSet` keeps `_values` and
  `_positions`.

The modifiers and the built-ins desugar to guard expressions over those
places:

```text
onlyOwner          ->  caller == owner
onlyRole(R)        ->  roles[R][caller]
hasRole(r, a)      ->  roles[r][a]
getRoleAdmin(r)    ->  roleAdmin[r]
MINTER_ROLE        ->  "0x9f2df0fed2c77648de5860a4cc508cd0818c85b8b8a1ab4ceeef8d981c8956a6"
```

`acl::access_guard` gives the access conjunct and `acl::action_guard` gives the
desugared guard. A validator checks them in that order, so it can report
`unauthorized` separately from `guard_false`. `acl::effective_guard` joins the
two into one expression, for a backend that prints one condition. An allow or
deny list is a role, not a third mechanism.

`Ownable` and `AccessControl` are mixins (`standards::ownable`,
`standards::access_control`). A standard calls them, so the same places,
actions, events and errors are composed in everywhere instead of being copied.
pflow-compose's `GuardLink` would have been the natural tool, but it lowers
conditions on a place's token count (`tokens(p) >= n`) over metamodel nets.
The ACL needs keyed predicates over data places (`roles[R][caller]`), which a
GuardLink cannot express. The composition is still recorded in GuardLink's
vocabulary: each standard's `includes` lists guard links from the gated
transitions to the observed ACL place.

### Data arcs: one implementation

`pflow_tokenmodel::firing` holds the enablement, guard and effect rules that
pflow-cel had. They moved here and were extended. pflow-cel and
`pflow_tokenmodel::Runtime` both call this one implementation, and only the
guard evaluator differs (CEL text on cel-rust, or `firing::Native`). The rules:

- a numeric place (`uint*`, `int*`) adds (output arc) or subtracts (input arc)
  the arc's value. The result is checked against int64 (`overflow`), and an
  unsigned place may not go negative (`underflow`);
- an address, bytes32, bool, string or struct place is assigned (output) or
  cleared to its zero (input);
- a keyless arc on a scalar place applies to the place itself;
- an arc that names no value carries `to` into an address place,
  `isApproved` (or `true` when unbound) into a bool place, and `amount`
  otherwise, as every contract backend reads it. The canonical schemas
  name every value anyway;
- input arcs are applied, then output arcs, each in schema order.

`Runtime::fire(action, bindings)` applies a firing with these rules
(`caller` is a binding). It is held to pflow-cel's conformance vectors
(`tests/conformance_runtime.rs`), which makes it the fifth implementation
beside the four backends.

### Two modelling conventions

**A set is a subtraction of the current value plus an addition of the new
one.** OZ `approve` sets an allowance, but a numeric place only adds and
subtracts. So the transaction carries `current`, the guard pins it
(`current == allowances[caller][spender]`), an input arc subtracts it and an
output arc adds `value`. ERC-4907's `userExpires` works the same way. A
validator never computes anything: the client proposes the value and the guard
checks it.

**A conditional effect is a binding pinned by a disjunction.** OZ's ERC-4626
`withdraw` spends allowance only when `caller != owner`. The guard says
`(caller == shareOwner && allowanceSpent == 0) || (caller != shareOwner &&
allowanceSpent == shares)`, and the arc always subtracts `allowanceSpent`. A
subtraction of 0 changes nothing. `AccessControlEnumerable` revoke does the
same with `moved` and `shift`: `index` is the member's position, the last
member moves into the freed slot and its position drops by `shift = count -
index`, or nothing moves (`moved == address(0)`, `shift == 0`) when the
revoked member was the last.

### Integers

Every value stays within int64 (2^63-1, CEL's integer): the canonical schemas
and their vectors alike. A firing that would leave int64 is `overflow`, in
every implementation (`integers_stop_at_int64`). Guard arithmetic that
overflows is a guard error. ERC-4626's `assets * (totalSupply + 1)` is the
example.

## Element ids

`<net-id>#<kind>:<local>`. This is the scheme the pflow ontology's contract
graph reads (ontology-pflow-xyz `docs/contract-manifest.md`), and
`standards::element_ids` lists every id:

| kind | local | example |
|---|---|---|
| place, transition, event, role, constraint | the schema id | `pflow/ERC20#place:balances` |
| guard | the transition | `pflow/ERC20#guard:transfer` |
| clause | transition `/` n, the 1-based top-level `&&` conjunct of the guard **as written** | `pflow/ERC20#clause:transfer/2` |
| acl | transition `/onlyOwner` or `/onlyRole`, an access modifier (not counted as a clause); or transition `/` n, the rule clause n states when it checks the caller (`acl::clause_rules`: `role`, `owner`, `operator` or `allowance` with the caller as the map's last key, `caller` compared with any other value; a balance read at the caller's key states none) | `pflow/ERC20#acl:mint/onlyRole`, `pflow/ERC20#acl:transferFrom/1` |
| view | the view's name (manifest format 1.1) | `pflow/ERC721#view:tokenURI` |
| interface | the ERC-165 interface's name (manifest format 1.1) | `pflow/ERC721#interface:IERC721` |
| arc | `source->target`, with `~k` added for the k-th arc between the same pair | `pflow/ERC20#arc:balances->transfer` |

`Standard::element_refs` keys EIP and OpenZeppelin IRIs by these ids. An EIP
IRI is `https://eips.ethereum.org/EIPS/eip-N#term`, and an OZ IRI is
`https://docs.openzeppelin.com/contracts/5.x/api/<page>#<Contract>-<member>`.

## The binding contract per backend

The platform differences every backend keeps on purpose (entry-point casing,
guard-pinned arguments, event encodings, numeric domains, the clock, the
EIP-712 profile per chain, ...) are in [backends.md](backends.md).

A declared binding is a value the net cannot compute. The schema declares it,
the guard reads it, and each backend computes it and feeds it in. A validator
(pflow-cel, or Runtime) is handed the value and checks the firing against it.
Recomputing it would mean running contract code, and validation does not do
that. A missing declared binding is `missing_binding`, and one of the wrong
type is `malformed_bindings`.

| binding | source | Solidity | Solana (Anchor) | CosmWasm |
|---|---|---|---|---|
| `now` | clock | `block.timestamp` | `Clock::get()?.unix_timestamp` (sysvar) | `env.block.time.seconds()` |
| `maxWithdraw`, `maxRedeem` (ERC-4626) | view | `maxWithdraw(owner)` / `maxRedeem(owner)`, an internal view (OZ: `_convertToAssets(balanceOf(owner), Floor)` / `balanceOf(owner)`); the reference is `standards::reference::max_withdraw` / `max_redeem` | the same computation in the instruction, over the vault's accounts | the same computation in `execute`, or a `query` |
| `vestedAmount` (ERC-5725) | view | `vestedPayout(tokenId)`; the reference is `standards::reference::vested_payout` | computed in the instruction, using the Clock sysvar | computed in `execute`, using `env.block.time` |
| `signer` (ERC-2612) | signature | the address `ecrecover` returns over the EIP-712 digest of `Permit(owner, spender, value, nonces[owner], deadline)` (the token's name as the domain name), `address(0)` for an `s` in the upper half; the guard requires `signer == owner` | secp256k1 recovery (`secp256k1_recover` syscall) over the same digest | `deps.api.secp256k1_recover_pubkey` over the same digest |
| `receiverAccepted` (ERC-1363 transfers; ERC-721 safeTransferFrom / safeMint; ERC-1155 transfers and mints) | callback | the receiver hook's return selector (`onTransferReceived`, `onERC721Received`, `onERC1155Received`/`BatchReceived`); an EOA accepts for 721/1155, and must be a contract for 1363 | a CPI to the receiver program, which accepts or fails | a `SubMsg` to the receiver with `reply_on_error`; acceptance is the reply |
| `spenderAccepted` (ERC-1363 `approveAndCall`) | callback | `onApprovalReceived` selector | CPI | `SubMsg` |
| `proofValid` (ZKPoll) | verifier | a call to the Groth16 verifier contract | a verifier program, or the alt_bn128 syscalls | a verifier contract query |

`vestedAmount`, as `vestedPayout(tokenId)` at block time `now` over
`schedules[tokenId]`:
`revokedAt != 0 ? total : now < start ? 0 : now >= end ? total : total * (now - start) / (end - start)`.

## Provenance, reconciliations and model fixes

Sources: go-pflow `examples/erc` @2a9a0e5b (MIT, pflow.xyz); bitwrap-io `erc/`
@eac38b19 (MIT, Stackdump.com LLC); the EIPs; OpenZeppelin Contracts 5.x (MIT).
The go-pflow and bitwrap duplicates are reconciled into one reference each.
These were taken from bitwrap: explicit arc values (`1` for an NFT balance,
`to` for an owner), batch actions, and events. These were taken from go-pflow:
the constraints `conservation`, `non_negative`, `ownership` and
`tokenSupply`. Names and parameters follow OZ, and events and semantics follow
the EIPs.

Each fix below is in the canonical schema. `erc::go_pflow` and `erc::bitwrap`
keep the faults, as their upstream sources do. Fixing those sources is a
separate piece of work.

| standard | fault in go-pflow / bitwrap | fix here | citation |
|---|---|---|---|
| ERC-20 | `transfer` takes `from` as a free parameter, so anyone can move anyone's balance | the arcs are keyed by `caller`: `transfer(to, value)` | EIP-20 `transfer`: "Transfers _value amount of tokens to address _to"; OZ `ERC20.transfer` uses `_msgSender()` |
| ERC-20 | `approve` adds to the allowance and takes `owner` as a parameter | sets it (`current` pinned, subtract then add), keyed by `caller` | EIP-20 `approve`: "If this function is called again it overwrites the current allowance with _value"; OZ `_approve` |
| ERC-20 | `burn(from)` with no caller check | `burn(value)` burns the caller's own balance | OZ `ERC20Burnable.burn` |
| ERC-20, -721, -1155 | `mint` and bitwrap's ERC-1155 `mintBatch` are open to anyone | `onlyRole(MINTER_ROLE)` | OZ wizard presets (`ERC20`/`721`/`1155` with `AccessControl`: `mint` / `safeMint` / `mintBatch` `onlyRole(MINTER_ROLE)`) |
| ERC-20 | go-pflow's `conservation` breaks: `balances` moves `amount`, but the value-less keyless arc on `totalSupply` moves 1 per call in generated Solidity and nothing in go-pflow's Runtime | mint and burn name their value on both arcs, and a keyless arc on a scalar applies to it | the shared data-arc rule (above) |
| ERC-20 | `transferFrom` lacks zero-address checks | `from != address(0) && to != address(0)` | OZ `ERC20InvalidSender` / `ERC20InvalidReceiver` |
| ERC-721 | `setApprovalForAll` takes `owner` as a parameter and is unguarded; go-pflow allows operator `address(0)`, which with value-less `amount` arcs lets an unminted token be transferred, breaking `ownership` | `owner` is the caller, and `operator != address(0)` | EIP-721 `setApprovalForAll` ("msg.sender"); OZ `ERC721InvalidOperator` |
| ERC-721 | value-less arcs into `balances`/`owners` move `amount` (go-pflow) | explicit `1` and `to` (bitwrap's) | EIP-721: one token per id |
| ERC-721 | `burn` does not tie `from` to `owners[tokenId]` (bitwrap), so the wrong balance is debited | `from != address(0) && owners[tokenId] == from && (caller authorized)` | OZ `ERC721Burnable.burn` → `_update(address(0), tokenId, _msgSender())` checks the owner |
| ERC-721 | `transferFrom` accepts `from == address(0)` (an unminted token whose zero owner "matches") | `from != address(0) && to != address(0)` | OZ `ERC721InvalidSender` / `ERC721InvalidReceiver` |
| ERC-721 | `approve` of a nonexistent token | `owners[tokenId] != address(0)` | OZ `ERC721NonexistentToken` |
| ERC-1155 | `setApprovalForAll` has an `owner` parameter | the caller | EIP-1155 `setApprovalForAll`; OZ `ERC1155InvalidOperator` |
| ERC-1155 | batch arrays of unequal length | `len(ids) == len(values)` | OZ `ERC1155InvalidArrayLength` |
| ERC-1155 | bitwrap tracks no supply | `tokenSupply` (go-pflow) with `forall t: sum(balances[t]) == tokenSupply[t]` | OZ `ERC1155Supply.totalSupply(id)` |
| ERC-4626 | `deposit` is dead from the empty marking, because nothing produces `assetBalances` | an asset source: `fundAssets(to, assets)` (onlyOwner), with `assetSupply` and the constraint `sum(assetBalances) + totalAssets == assetSupply` | EIP-4626 `asset`: the underlying token is outside the vault |
| ERC-4626 | `shares` and `assets` are both free parameters | OZ's conversions with virtual shares and assets, rounded as OZ rounds (floor for deposit and redeem, ceil for mint and withdraw) | OZ `ERC4626._convertToShares` / `_convertToAssets` (decimals offset 0) |
| ERC-4626 | `withdraw`/`redeem` by a non-owner spend no allowance | `allowanceSpent` pinned (see conventions) | EIP-4626 `withdraw`: "MUST support a withdraw flow where the shares are burned from owner directly where owner is msg.sender or msg.sender has EIP-20 approval over the shares of owner" |
| ERC-4626 | `harvest` is unguarded | onlyOwner | (model choice: yield accrual is privileged) |
| ERC-5725 | `claim` clears the schedule | `claim` only reads it | EIP-5725: the schedule outlives claims (`vestedPayout` stays defined) |
| ERC-5725 | `VestingSchedule` has no zero value, so a missing key is a guard error | a declared struct type with zero fields | (schema feature) |
| ERC-5725 | `claim` trusts `vestedAmount` without bounds | `vestedAmount <= schedules[tokenId].total` | EIP-5725 `vestedPayout` ≤ the total payout |
| ERC-5725 | `create` mints vested tokens from nothing | funded from the creator's `payoutBalances`, with `sum(payoutBalances) + totalLocked == payoutSupply` | EIP-5725 `payoutToken`: payouts are an ERC-20 held by the contract |
| ZKPoll | `castVote` writes `weight` into both `nullifiers` (bool) and `tallies` | `nullifiers[nullifier] := true`, `tallies[choice] += weight` | bitwrap's intent; a nullifier is a set member |
| ZKPoll | poll administration is unguarded | onlyOwner | (model choice) |
| Combined | `harvest` adds assets from nowhere and breaks `fungibleConservation` | `vaultHarvest` mints its yield (onlyRole(MINTER_ROLE)), raising `totalSupply` | bitwrap's own constraint |

## Judgment calls

Each one is recorded here with its reason, since there was nobody to ask.

1. **No-op ACL changes are not firings.** OZ treats granting a role an account
   already holds, or revoking one it lacks, as a successful no-op. Here the
   guard refuses it (`!hasRole` / `hasRole`), because a firing that changes
   nothing would emit `RoleGranted`/`RoleRevoked` for nothing.
2. **`setRoleAdmin` has no action.** OZ's `_setRoleAdmin` is internal. Every
   declared role is administered by `DEFAULT_ADMIN_ROLE`. Since v2.1 the
   deployment emits `RoleAdminChanged(role, DEFAULT_ADMIN_ROLE,
   DEFAULT_ADMIN_ROLE)` for each granted role, as an OZ constructor that
   calls `_setRoleAdmin` does (`Schema::genesis_events`).
3. **ERC-4626's `owner` parameter is `shareOwner`.** `owner` is the Ownable
   place, and a binding may not shadow a place. ABI parameter names do not
   matter on the wire.
4. **ERC-5192's lock is a `safeMint` parameter (`lock`), set once.** A token
   minted locked is soulbound, which EIP-5192 allows. With "always locked",
   `transferFrom` would be dead in every reachable marking. Since v2.1 a
   locking `safeMint` emits `Locked(tokenId)`, and `Unlocked` is not declared,
   because nothing unlocks.
5. **ERC-4907 clears the user on every transfer and burn**, including
   `from == to`. The reference implementation skips `from == to`. That
   would need a conditional arc, which is a second transition.
6. **ERC-1363's `data` is not in the net.** It travels to the receiver
   callback, whose answer is `receiverAccepted`.
7. **ERC-20 infinite allowance** (`type(uint256).max` is not decreased) is not
   modelled: values stop at int64.
8. **ZKPoll's proof is a `verifier` binding (`proofValid`).** It is the same
   mechanism as decision 4, a fifth source beside clock, view, signature and
   callback.
9. **ERC-1155 receiver acceptance is a binding on mints too.** OZ's `_mint`
   runs `_updateWithAcceptanceCheck`.
10. **Deploy-time values are `genesis` parameters** (`initialOwner`,
    `defaultAdmin`, `minter`), substituted by `Schema::instantiate`. The
    alternative was an `initialize` transition, which can be front-run.

## v2.1

Standards v2.1 closes the gaps the OpenZeppelin differential found
(`docs/solidity.md`) and regenerates the conformance vectors as version 3
(sha256 `fc1d22bc…`, 485 firings, `expect.error` on each refusal that
names a custom error). Each change, with its citation:

| change | standards | citation |
|---|---|---|
| **Membership as `EnumerableSet` keeps it.** `roleMemberPositions[role][account]` is the member's 1-based slot (0: absent), beside `roleMembers` and `roleMemberCount`. `grantRole` writes it, and revoke and renounce read the member's slot from it (`index == roleMemberPositions[role][who]`) and move the last member's position down by `shift`. `address(0)` can be a member, and swap-and-pop needs no index outside the net. pflow-solidity's `_pflowPos_roleMembers` inverse index is gone, because the net's place replaces it. The differential finding `zero-address-member` is now an agreement (`test_agree_zero_address_member`). | AccessControlEnumerable | OZ `EnumerableSet._positions`, `_add`, `_remove` (5.1); `AccessControlEnumerable._grantRole` / `_revokeRole` |
| **OZ's custom error per clause** (`Action.errors`). ERC-20: `ERC20InvalidReceiver`, `ERC20InsufficientBalance`, `ERC20InsufficientAllowance`, `ERC20InvalidApprover`, `ERC20InvalidSpender`. ERC-721: `ERC721InvalidReceiver`, `ERC721NonexistentToken`, `ERC721InsufficientApproval`, `ERC721IncorrectOwner`, `ERC721InvalidSender`, `ERC721InvalidApprover`, `ERC721InvalidOperator`. ERC-1155: `ERC1155MissingApprovalForAll`, `ERC1155InvalidReceiver`, `ERC1155InvalidSender`, `ERC1155InsufficientBalance`, `ERC1155InvalidArrayLength`, `ERC1155InvalidOperator`. Also `OwnableInvalidOwner`, `AccessControlBadConfirmation`, `ERC2612ExpiredSignature`, `ERC2612InvalidSigner`, `ERC4626ExceededMaxWithdraw`/`Redeem`, `ERC1363InvalidReceiver`/`Spender`. A refusal names the first failing clause's error (`firing::Violation::error`; pflow-cel and go-pflow's `cel` report the same), and the access modifiers name `OwnableUnauthorizedAccount` / `AccessControlUnauthorizedAccount`. The finding `erc20-error-data` is now an agreement (`test_agree_erc20_error_data`). | every standard | OZ 5.x `interfaces/draft-IERC6093.sol` (EIP-6093); `Ownable`, `AccessControl`, `ERC20Permit`, `ERC4626`, `ERC1363Utils` |
| **Clauses in OZ's order, where the order is observable.** ERC-20 `transferFrom` checks `allowances[from][caller] >= value` (`_spendAllowance`), then `from != address(0)` (`_approve`'s `ERC20InvalidApprover`), the receiver and the balance. ERC-721 `transferFrom` / `safeTransferFrom` check the receiver, then `_checkAuthorized` against the token's owner (nonexistent, then approval), then `owners[tokenId] == from` (`ERC721IncorrectOwner`), then the receiver hook. ERC-721 `burn` checks existence, then approval. ERC-1155 transfers and burns check the operator's approval first (`ERC1155MissingApprovalForAll`), then the receiver, the sender and the balance or the array lengths. ERC-2612 `permit` checks the deadline, then the signer, then `_approve`'s owner and spender. ERC-4626 `withdraw` / `redeem` check the max, then the allowance (`ERC20InsufficientAllowance`, a new clause), then the receiver last (the asset transfer). Clause numbers changed, so element ids `clause:<t>/<n>` changed with them. | ERC-20, 721, 1155, 2612, 1363, 4626 and their composites | OZ 5.x `ERC20.transferFrom`, `ERC721.transferFrom` / `_update` / `_checkAuthorized`, `ERC1155.safeTransferFrom` / `_update`, `ERC1155Burnable.burn`, `ERC20Permit.permit`, `ERC4626.withdraw` / `_withdraw` |
| **ERC-2612's signature binding is the recovered signer** (`signer: address`, guard `signer == owner`), so a refusal carries `ERC2612InvalidSigner(signer, owner)`. A malformed or high-`s` signature recovers `address(0)`. | ERC-2612 | OZ `ERC20Permit.permit`, `ECDSA.tryRecover` (EIP-2) |
| **Declared views** (`Schema.views`): ERC-20 `name`, `symbol`, `decimals` (genesis parameters); ERC-721 `name`, `symbol`, `tokenURI` (base URI and decimal id, `""` without a base, `ERC721NonexistentToken` for a missing token); ERC-1155 `uri(id)`. Composites' prefixed parts (Combined's vault and vesting NFT) declare none, so a contract has one `name`. | ERC-20, 2612, 1363, 4626, Combined (fungible); ERC-721, 4907, 5192, 5725; ERC-1155 | EIP-20 (optional metadata), EIP-721 `ERC721Metadata`, EIP-1155 `ERC1155Metadata_URI`; OZ `ERC20`, `ERC721.tokenURI`, `ERC1155.uri` |
| **ERC-165 `supportsInterface`** (`Schema.interfaces`): IERC165 `0x01ffc9a7`, plus each part's interface. IAccessControl `0x7965db0b` and IAccessControlEnumerable `0x5a05180f` for every AccessControl net, as OZ's AccessControl is ERC165. IERC721 `0x80ac58cd` and IERC721Metadata `0x5b5e139f`. IERC1155 `0xd9b67a26` and IERC1155MetadataURI `0x0e89341c`. IERC1363 `0xb0202a11`, IERC4907 `0xad092b5c`, IERC5192 `0xb45a3c0e`. ERC-5725 claims IERC721 only, because the net does not implement all of IERC5725. Ownable, ERC-4626 and ZKPoll declare none, as OZ's do not. The differential checks every id against OZ's `type(I).interfaceId`. | as listed | EIP-165 (MANDATORY for EIP-721 and EIP-1155; EIP-1363, -4907 and -5192 require it); OZ `ERC165`, `AccessControl.supportsInterface` |
| **Declared events that were never emitted.** `RoleAdminChanged` is emitted at genesis for each granted role (`Schema.genesis_events`, judgment call 2). EIP-5192 `Locked(tokenId)` is emitted by a locking `safeMint` (`Action.emits`, when `lock`). `Unlocked` is removed, because no transition unlocks and EIP-5192 emits it only on a change to unlocked. | AccessControl (with grants), ERC-5192 | OZ `AccessControl._setRoleAdmin`; EIP-5192 ("If a token is minted and the status is locked, this event SHOULD be emitted") |
| **View bindings are computed, not drawn.** The walks, and so the vectors, compute `maxWithdraw`, `maxRedeem` and `vestedAmount` from the marking with `standards::reference`, in int64. The two v2 known disagreements (`Combined/vaultWithdraw/underflow`, `ERC5725/revoke/valid`) are gone, and pflow-solidity's `KNOWN_DISAGREEMENTS` is empty. | ERC-4626, ERC-5725, Combined | EIP-4626 `maxWithdraw` / `maxRedeem`, OZ `ERC4626` (decimals offset 0); EIP-5725 `vestedPayout` |
| **ERC-5725 `revoke` requires `vestedAmount >= claimed[tokenId]`.** With block time monotonic a contract always meets it. Without it, a binding below what was already claimed revoked the schedule to a total under its claims and broke `claimedWithinTotal`, which the computed bindings exposed. | ERC-5725, Combined | EIP-5725: `vestedPayout` is monotonic in time and `claimedPayout` never exceeds it |

What v2.1 leaves as ruled divergences from OZ: `noop-grant`,
`noop-revoke`, `noop-renounce` (judgment call 1), `infinite-allowance`
(judgment call 7) and `zero-address-caller`. One fidelity gap remains
without its own error. An ERC-1155 batch transfer or burn whose balance is
short is `underflow` in the effect, where OZ reverts
`ERC1155InsufficientBalance` from inside the loop, because the guard
grammar has no per-element clause.

## v2.2

Standards v2.2 regenerates the conformance vectors as version 4 (sha256
`aa494f68…`, 600 firings, 526 of them over the `pflow/*` nets), byte-identical
in go-pflow's `cel/testdata/` with the pin moved in pflow-cel,
`Runtime`'s test, pflow-solidity and go-pflow's `cel`. Three changes, from
the reflection pass over the Solidity, Solana, CosmWasm and CEL backends:

**A callback's receiver is never the caller (B7).** A declared `callback`
binding names its receiver (`Binding.receiver`, above). The generator ranks
the walks' candidates so that no `pflow/*` vector has the receiver equal to
the caller, and, for an access-guarded transition, none has it equal to an
account the caller variants substitute (the admin, the minter, the
stranger). On Solana the receiver is a program reached by CPI, which cannot
also sign the transaction as its caller; such a vector could not run there.
`ERC1363/approveAndCall/valid` now approves the minter from the admin
(was: B to itself), `ERC4907/safeMint/receiverAccepted-false` mints to C from
the minter (was: the minter to itself), and
`Combined/vestSafeTransferFrom/receiverAccepted-false` has the minter send
its own token to the admin (was: C to itself);
`pflow-cel/tests/conformance.rs` (`callback_receivers_are_not_the_caller`)
holds every vector to it.

**Every clause with a custom error has a refusal that fails there first
(E6).** For each transition and each clause its `errors` maps, the
generator emits `<Name>/<t>/clause-<n>-<Error>` unless a vector already
fails first at that clause. The refusal comes from a reachable marking (a
seeded walk's) and a signable caller (not the zero address), with no
callback receiver as the caller: one the walks met, or else one found by
changing one binding of a transaction the walks sent, with the view
bindings computed again from the marking. 117 such vectors were added. The
Solidity contracts revert with the clause's own error on every one
(`make verify-solidity`).

### Clauses no vector fails first

The generator stops if one of these is reached, or if any other clause is
not (`UNREACHED_CLAUSES` in `examples/gen_conformance.rs`):

| net | transition | clause | error | why |
|---|---|---|---|---|
| `pflow/ERC1155` | `safeTransferFrom`, `safeBatchTransferFrom` | 3 | `ERC1155InvalidSender` | `from != address(0)` comes after clause 1, `caller == from \|\| operators[from][caller]`. With `from` the zero address, clause 1 holds only for the zero address as caller, or for an operator the zero address approved, and the zero address never signs `setApprovalForAll`. |
| `pflow/ERC1155` | `burn`, `burnBatch` | 2 | `ERC1155InvalidSender` | the same, clause 1 being the approval |
| `pflow/Combined` | `tokenSafeTransferFrom`, `tokenSafeBatchTransferFrom` | 3 | `ERC1155InvalidSender` | the same, in Combined's ERC-1155 part |
| `pflow/Combined` | `tokenBurn`, `tokenBurnBatch` | 2 | `ERC1155InvalidSender` | the same |

Two vectors still name that error with the zero address as caller
(`ERC1155/burn/guard_false-ERC1155InvalidSender`,
`Combined/tokenBurn/guard_false-ERC1155InvalidSender`), refusals the walks
met; they carry `not_a_call: ["zero_caller"]`.

**"Not a call" classes (B9).** Some vectors check the validator rather than
a contract, and each backend can send a different subset of them as calls.
Instead of each backend deciding from its own reading of the vector, the
file carries a shared vocabulary, `not_a_call_classes`, and each vector
that some backend may not express carries `not_a_call`: every class that
applies to it, computed from the net and the vector when generated. A
backend skips the vectors whose classes include one it cannot express, and
reports which.

| class | applies when |
|---|---|
| `missing_binding` | a binding the transition reads (an argument, a declared binding or the caller) is absent; a call carries every argument |
| `zero_caller` | the caller is the zero address, which no key signs for |
| `malformed_marking` | `marking_in` is not a marking any storage holds (an unknown place, a negative count, a non-canonical key, a value of the wrong type), or the vector is refused as `malformed_marking` |
| `timestamp_range` | a clock binding outside [0, 18446744073] seconds, what a u64 nanosecond timestamp (CosmWasm's `Timestamp`) holds |
| `field_omitted` | a struct-typed binding omits a field; a typed argument (an ABI tuple, a Borsh struct) carries every field |
| `negative_uint` | a binding of unsigned type (a uint argument, a uint map key) is negative |

In version 4, 45 vectors carry a class: `missing_binding` 35 (the
`without-<binding>` vectors and three hand-written ones), `malformed_marking`
4, `timestamp_range` 3 (`now = 10^12`), `zero_caller` 2, `negative_uint` 1,
`field_omitted` 0. pflow-solidity cannot express `missing_binding`,
`negative_uint` and `malformed_marking` (`vectors::NOT_A_CALL`); `vm.prank`
takes the zero address, `vm.warp` any time, and a struct literal writes an
omitted field as zero, so the other three run. CEL, go-pflow and `Runtime`
validate every vector.

**In the contract manifests.** A realization manifest's vector row whose
`result` is `not_a_contract_call` names the class the backend skipped it for,
`"not_a_call": "<class>"`, one of the classes the vector carries
(`tests/fresh.rs`, `not_a_contract_call_names_its_class`). Rows of any other
result have no `not_a_call`. The field is optional within manifest format 1.2; the ontology's
`docs/contract-manifest.md` is synced from here.

## Conformance v5: the receiver hook and the error a refusal names

The standards do not change; conformance version 5 (sha256 `cc41a9b3…`,
666 firings, 592 of them over the `pflow/*` nets) adds vectors for one rule
every backend keeps ([backends.md](backends.md#the-receiver-hook-one-rule)):

- **Success path: the hook after the effect.** Every backend calls the
  receiver hook after the effect and the event, as OpenZeppelin does.
- **Failure naming: the net's first failing clause.** The hook's answer is a
  guard binding (`receiverAccepted`, `spenderAccepted`). A refusal names the
  first failing clause in guard order, and the guard comes before the effect
  (`pflow_tokenmodel::firing`). So a clause before the receiver's is named
  over it, the receiver's clause is named over a clause after it, and the
  receiver's clause is named over the effect's failure. A backend that calls
  the hook last asks it first on a refusal only where its answer decides the
  named error: a clause after the receiver's fails, or the effect fails.

Two places in the standards put another failure after the receiver's
clause. ERC-4907 and ERC-5192 `safeTransferFrom` check clause 6
(`currentExpires == userExpires[tokenId]`, `!locked[tokenId]`) after
`receiverAccepted` (clause 5). An ERC-1155 batch transfer has no
per-element balance clause, so a short batch fails in the effect
(`underflow`), and a mint can pass `int64` in the effect (`overflow`). v4
had no vector that combined either with a refusing receiver. pflow-solidity
named clause 6 (`PflowGuardFalse(6)`) and the underflow (`PflowUnderflow`)
there, where the net names `ERC721InvalidReceiver(to)` and
`ERC1155InvalidReceiver(to)`. Its suite compared only the violation's kind,
so it did not notice. It now follows the rule ([solidity.md](solidity.md)).

**E7, the vectors.** For every transition with a callback binding, and for
every other clause `k` of its guard, the generator emits a refusal from a
reachable marking and a signable caller. With the hook accepting, clause `k`
fails first; with it refusing (the vector), the receiver's clause fails too
(`<Std>/<t>/receiver-refuses-clause-<k>`). Where the effect can fail with
every clause holding, it emits that refusal with the hook refusing
(`receiver-refuses-effect`, the receiver's error) and with it accepting
(`receiver-accepts-effect`, `underflow` / `overflow`). There are 66 of them:
ERC-721 6, ERC-1155 15, ERC-1363 8, ERC-4907 7, ERC-5192 7, ERC-5725 4 and
Combined 19. Candidates are the walks' transactions and one-binding
changes of them; for the effect, a number becomes 2^63-1 or one batch
element changes. Effect failures are reached for the ERC-1155 batch
transfers, `mint` and `mintBatch` (also in Combined). An ERC-721 or ERC-1363
output past `int64` needs a balance near 2^63 that no walk reaches, so it
has no vector. The pairs no such transaction reaches are listed in
`UNREACHED_HOOK_PAIRS`, and the generator stops if the list goes stale.
They are ERC-1155's `ERC1155InvalidSender` clause 3 in the four transfers
(ERC1155, Combined), for the reason in *Clauses no vector fails first*.

**View bindings follow a flipped binding.** A vector that turns a binding
against a transition (`<binding>-<value>`) now has its view bindings
computed again, as every other vector has since v3. Two v4 vectors change in
`vestedAmount` only: `ERC5725/revoke/now-1000000000000` and
`Combined/vestRevoke/now-1000000000000`. With the stale value, the net
failed a later clause than the contract, which computes the binding at the
warped time. The other 598 v4 vectors are byte for byte the same, in the
same order.

**OZ.** For ERC-721, OZ checks the receiver's acceptance after every other
check, as the net's guard does. OZ has no ERC-4907/5192 preset. For an
ERC-1155 batch whose balance is short and whose receiver refuses, OZ's
`_update` reverts `ERC1155InsufficientBalance` before it asks the receiver.
That is the ruled divergence `receiver-before-balance` (solidity.md,
*OpenZeppelin differential*).

## Conformance v6: the net is the oracle

The standards do not change; conformance version 6 adds bounded reachability
traces with edge values, the net's derived P-invariants asserted after every
step, and mutation kill attribution. See [conformance-v6.md](conformance-v6.md).
