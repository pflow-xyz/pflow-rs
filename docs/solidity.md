# Solidity from Petri nets (`pflow-solidity`)

A token-model schema is a Petri net whose places hold contract state and
whose transitions are the contract's functions. `pflow-solidity` compiles
one straight to a Solidity contract, and generates the Foundry tests that
check the contract does what the net does. It is the Rust port of
go-pflow's `codegen/solidity`, kept in step with the production copy in
bitwrap-io (`solidity/`).

## ERC-20 in a few lines

```rust
use pflow_tokenmodel::erc;

// bitwrap-io's ERC-20 template: three places, five transitions, ten arcs.
let schema = erc::bitwrap::erc020("MyToken");
let sol = pflow_solidity::generate(&schema)?;            // with test helpers
let prod = pflow_solidity::generate_production(&schema)?; // without
```

Or with the umbrella crate: `pflow = { features = ["solidity"] }`, then
`pflow::solidity::generate`.

The net, as `erc::bitwrap::erc020` builds it:

```rust
s.add_state(state("totalSupply", Kind::Data, "uint256", false, None));
s.add_state(state("balances", Kind::Data, "map[address]uint256", true, None));
s.add_state(state("allowances", Kind::Data, "map[address]map[address]uint256", true, None));
s.add_action(action("transfer", "balances[from] >= amount && to != address(0)", "Transfer"));
// ...
s.add_arc(arc("balances", "transfer", &["from"], ""));   // consume balances[from]
s.add_arc(arc("transfer", "balances", &["to"], ""));     // produce balances[to]
```

becomes, for `transfer`:

```solidity
function transfer(address from, address to, uint256 amount) external {
    require(balances[from] >= amount, "insufficient balance");
    require(to != address(0), "zero address");

    balances[from] -= amount;
    balances[to] += amount;

    emit Transfer(currentEpoch, eventSequence++, from, to);
}
```

The whole contract is byte-identical to what bitwrap-io's Go generator
writes for the same schema.

As written by its authors, this model has no `caller == from` guard on
`transfer`, so anyone can move anyone's balance. The generator compiles the
model it is given. A safe ERC-20 adds `&& caller == from` to the guard,
which becomes `require(msg.sender == from, "not authorized")`.

## How a schema compiles

The template is the Go one, section for section:

1. SPDX licence and `pragma`.
2. Title comment.
3. Structs (`VestingSchedule`, when a state uses it).
4. Access control: `contractOwner`, `onlyOwner`, `Unauthorized`, `ZeroAddress`.
5. State variables.
6. One event per transition.
7. Constructor.
8. One external function per transition.
9. Epoch functions (vesting schemas).
10. View helpers.
11. Admin functions.
12. Test helpers (`generate` only; `generate_production` leaves them out).

| Net | Solidity |
|---|---|
| state `map[k]v`, `uint256`, `address`, `int` (token) | `mapping(k => v)`, `uint256`, `address`, `uint256`; `exported` → `public`; a non-zero scalar `initial` → initializer |
| transition | `function <id>(<params>) external`; `onlyOwner` for `mint`, `tokenMint`, `vaultHarvest`, `createPoll`, `closePoll` |
| guard | parsed to an AST (`pflow_tokenmodel::guard`); each top-level `&&` conjunct → one `require`; `caller` → `msg.sender` |
| input arc, number | `state[keys] -= value` (value: the arc's, else `amount` for a mapping, `1` for a scalar) |
| input arc, address/bool/struct entry | `delete state[keys]` |
| output arc, number | `state[keys] += value` |
| output arc, address/bool entry | `state[keys] = value` (no value: `to` / `isApproved`) |
| input and output arc on the same mapping entry | a read: only the output's statement |
| — | `emit <Id>(currentEpoch, eventSequence++, <keys and named values>)` |

Parameters are every arc key and named value, plus every guard identifier
that is not a state, minus `caller`. Well-known names come first (`from`,
`to`, `owner`, ..., `amount`, ...) and the rest follow sorted.

## Validating what is generated: the harness

`pflow_solidity::harness` checks a generated contract against the net it
came from, with no hand-written tests:

- **`Machine`** fires the schema as a net over typed storage, with checked
  `u128` arithmetic and guards evaluated with contract semantics. It reads
  the arcs and guards itself and does not call the code generator, so a
  generator bug is not agreed with by the code that made it. Its rules are
  in the module doc.
- **The Foundry test generator** searches each transition for a short
  history after which it fires and changes storage, and for one input the
  net rejects at that point. The search is deterministic and breadth-first
  over at most 4 calls: small value pools, three actors, and an epoch step
  for vesting. It only uses the transitions that change what the target
  depends on. For each transition it writes `test_<t>_fires` and
  `test_<t>_rejects`:
  - **`test_<t>_fires`** replays the history, then expects the exact event
    the net emits (`vm.expectEmit`) and calls the function. Afterwards every
    storage cell must hold what the net holds, read through a probe contract
    that inherits the generated one, and so must the epoch and the event
    sequence.
  - **`test_<t>_rejects`** replays the history and expects the call with
    the rejected input to revert.
- **Schema constraints** that the guard grammar can express (`sum(m) == x`,
  plain comparisons) are evaluated after each tested firing. A violated one
  is reported as a property of the model.

The tests need no forge-std. They declare the three cheatcodes they use.

### `make verify`

```sh
make verify            # every backend in the workspace; needs Foundry (forge) on PATH
make verify-solidity   # this crate only; forge fetches solc 0.8.28
```

This writes `target/solidity-verify/`, a Foundry project with every ERC
example contract in `src/`, its production variant in `production/`, the
generated tests in `test/` and a `REPORT.md` of what is covered. It then
compiles everything with solc and runs `forge test`.

`cargo test -p pflow-solidity` runs the same project through
`tests/forge.rs` when forge is on PATH. With `PFLOW_SOLIDITY_REQUIRE_FORGE=1`
(as CI sets it) a missing forge is a failure. CI's `solidity` job runs both.

For any other schema, `harness::write_project(dir, &[schema])` does the same.

### Results (2026-11-30, solc 0.8.28, forge 1.10.1)

| Example | Origin | compiles | fires tests | rejects tests | untested transitions | constraints the net breaks |
|---|---|---|---|---|---|---|
| ERC20Token | go-pflow | yes | 5/5 | 4 | — | `conservation` |
| ERC721Token | go-pflow | yes | 5/5 | 4 | — | — |
| ERC1155Token | go-pflow | yes | 5/5 | 4 | — | — |
| ERC20 | bitwrap | yes | 5/5 | 4 | — | — |
| ERC721 | bitwrap | yes | 5/5 | 4 | — | — |
| ERC1155 | bitwrap | yes | 7/7 | 5 | — | — |
| ERC4626 | bitwrap | yes | 1/5 | 1 | deposit, mint, withdraw, redeem | — |
| ERC5725 | bitwrap | yes | 5/5 | 5 | — | — |
| ZKPoll | bitwrap | yes | 3/4 | 2 | castVote | — |
| Combined | bitwrap | yes | 22/22 | 19 | — | `fungibleConservation` |

All 115 generated tests pass, and every production variant compiles. A
transition with no `rejects` test is one where every single-argument or
sender change tried also fires; ERC-20 `approve`, for example, has no guard.
`tests/harness.rs` pins this table's coverage.

What the gaps and findings mean:

- **ERC4626:** no transition produces `assetBalances`, so from the empty
  marking `deposit`, `mint`, `withdraw` and `redeem` can never fire. The
  vault's underlying asset lives outside the net.
- **ZKPoll `castVote`:** this is the hand-written function that checks a
  Groth16 proof. Its effect is not arcs.
- **`conservation` / `fungibleConservation`:** a scalar arc with no value
  moves one token (bitwrap's rule, below). These models' `totalSupply`
  therefore counts `mint` calls, while balances move `amount`. The fix
  belongs in the model: `value: amount` on the `totalSupply` arcs.
- **Constraints written with `forall` or `=>`** (go-pflow ERC-721's
  `ownership`, ERC-1155's `conservation`) are outside the guard grammar, so
  they are not checked here. pflow-cosmwasm reports that go-pflow's
  ERC721Token breaks `ownership`: anyone can `setApprovalForAll` for
  `address(0)` and then `transferFrom` an unminted token, and its value-less
  balance arcs move `amount`, not 1.
- **bitwrap's own `ERC721.sol`** (its Go output) fails the generated
  `test_burn_fires`: `owners[1]` is still set after `burn`. That is how
  difference 1 below was found.

## Parity with the Go generators

`tests/parity.rs` generates every schema from the JSON Go marshals for it.
It requires the line diff against Go's own output to be exactly the
reviewed diff in `tests/parity/<origin>/<Name>.diff`; no file means
byte-identical.

The Go outputs are written by `scripts/erc-goldens.sh` in clean worktrees of
go-pflow @ `2a9a0e5b` and bitwrap-io @ `eac38b19`, and pinned in
`erc-goldens.lock`.

| Example | Go output compiles (solc 0.8.28) | Rust output compiles | lines that differ (`generate` / `generate_production`) | why |
|---|---|---|---|---|
| bitwrap ERC20 | yes | yes | 0 / 0 | |
| bitwrap ERC1155 | yes | yes | 0 / 0 | |
| bitwrap ERC4626 | yes | yes | 0 / 0 | |
| bitwrap ERC721 | yes | yes | 2 / 2 | difference 1 (`delete approved`, `delete owners`) |
| bitwrap ERC5725 | yes | yes | 2 / 2 | difference 1 (`delete owners`, `delete creators` in `burn`) |
| bitwrap ZKPoll | yes | yes | 2 / 2 | difference 2 (`int` → `uint256`) |
| bitwrap Combined | yes | yes | no golden | Go's parameter order comes from map iteration and changes run to run (difference 4) |
| go-pflow ERC20Token | **no** (`currentEpoch` undeclared) | yes | 13 | bitwrap's later template (`currentEpoch` declared, scalar weight 1, test-helper comments) |
| go-pflow ERC721Token | **no** (`currentEpoch`; `uint256` into address and bool maps) | yes | 29 | the above, plus differences 1 and 5, and state names no longer taken as parameters |
| go-pflow ERC1155Token | **no** (`currentEpoch`; `uint256` into a bool map; `balanceOf` indexes `balances[account]` with an address) | yes | 17 | bitwrap's template, plus difference 5 |
| go-pflow TestToken | **no** (`currentEpoch`) | yes | 14 | bitwrap's template |
| go-pflow Counter | **no** (`currentEpoch`) | yes | 19 | bitwrap's template; the token place starts at `initial` and its parameter no longer shadows it |

Where go-pflow and bitwrap-io differ, this follows whichever changed the
behaviour last. That is bitwrap-io almost everywhere: production mode, read
arcs, scalar weight 1, state names never parameters, literal values,
initializers, the vote and vault templates, and the ERC-1155 `balanceOf`.
It is go-pflow for `int → uint256` and for refusing untranslatable guards.

### Deliberate differences

1. **A consumed address, bool or struct entry is cleared.** Both Go
   generators emit nothing for an input arc from an address or bool mapping.
   So ERC-721 `burn` left `owners[tokenId]` set, and `transferFrom` kept the
   approval its arc consumes. The harness found this. This port emits
   `delete state[keys]`.
2. **`int` token places are `uint256`.** This follows go-pflow's later fix;
   bitwrap emits Solidity's signed `int`.
3. **Guards print from the AST with the parentheses precedence needs, and
   an untranslatable guard is an error.**
   - go-pflow's printer drops grouping: `(a + b) * c` came out as
     `a + b * c`, and `!(a == b)` as `!a == b`.
   - Both Go versions fall back to pasting the guard text into `require(...)`
     when translation fails.
   - The untranslatable set is go-pflow's (decimal literals, `/`, `%`) plus
     unary minus.
4. **Parameters outside the fixed order lists are sorted by name.** In Go
   their order comes from map iteration and changes run to run.
5. **An output arc with no value into an address or bool mapping stores
   `to` or `isApproved`.** Both Go generators emit `= amount`, which solc
   rejects. These defaults are agreed with the sibling backends (pflow-solana,
   pflow-cosmwasm) so the same net means the same thing on every chain. A
   bool default of `approved` was tried first, but it collides with
   go-pflow's ERC-721 state named `approved`.

Behaviour kept from Go that a model author should know about:
- Events carry the arcs' keys and named values only, so ERC-20 `Transfer`
  has no `amount`.
- ERC-1155 `mintBatch` is not owner-only; only the five names above are.
- The vesting template adds `require`s by action name (`vestClaim`,
  `vestRevoke`), and the vote template sets `pollConfig`, beyond what the net
  states. The harness models both.

## Not ported

- **bitwrap-io `solidity/testgen.go`** (Foundry tests from fixed per-template
  scenarios). Replaced by the harness, which derives its tests from the net.
- **bitwrap-io `solidity/genesisgen.go`** (Foundry deploy scripts).
- **go-pflow's legacy string `translateGuard`.** Deliberately not ported
  (difference 3).
- **go-pflow `tokenmodel/guard`'s float64 `Eval` and its aggregates**
  (`aggregate.go`).
- **The Groth16 verifier contract generation** (go-pflow `zkcompile`,
  bitwrap-io `prover/`). The ZKPoll contract takes the verifier's address.

## The canonical standards (`pflow_solidity::standard`)

<!-- parity table: generated by `make contract-manifests`, do not edit -->

| # | standard | [Solidity](../docs/solidity.md) | [Anchor](https://github.com/pflow-xyz/pflow-solana) | [CosmWasm](https://github.com/pflow-xyz/pflow-cosmwasm) | [CEL](../docs/cel-validation.md) |
|---|---|---|---|---|---|
| 1 | `pflow/Ownable` | 2/2 · 10/10 | pending | pending | 2/2 · 10/10 |
| 2 | `pflow/AccessControl` | 3/3 · 10/10 | pending | pending | 3/3 · 10/10 |
| 3 | `pflow/AccessControlEnumerable` | 3/3 · 10/10 | pending | pending | 3/3 · 10/10 |
| 4 | `pflow/ERC20` | 8/8 · 20/20 | pending | pending | 8/8 · 20/20 |
| 5 | `pflow/ERC721` | 9/9 · 21/23 (2 n/a) | pending | pending | 9/9 · 23/23 |
| 6 | `pflow/ERC1155` | 10/10 · 26/30 (4 n/a) | pending | pending | 10/10 · 30/30 |
| 7 | `pflow/ERC2612` | 9/9 · 20/22 (2 n/a) | pending | pending | 9/9 · 22/22 |
| 8 | `pflow/ERC1363` | 11/11 · 23/26 (3 n/a) | pending | pending | 11/11 · 26/26 |
| 9 | `pflow/ERC4626` | 11/11 · 26/28 (2 n/a) | pending | pending | 11/11 · 28/28 |
| 10 | `pflow/ERC4907` | 10/10 · 21/23 (2 n/a) | pending | pending | 10/10 · 23/23 |
| 11 | `pflow/ERC5192` | 9/9 · 21/23 (2 n/a) | pending | pending | 9/9 · 23/23 |
| 12 | `pflow/ERC5725` | 11/11 · 23/28 (1 known, 4 n/a) | pending | pending | 11/11 · 28/28 |
| 13 | `pflow/ZKPoll` | 6/6 · 24/25 (1 n/a) | pending | pending | 6/6 · 25/25 |
| 14 | `pflow/Combined` | 31/31 · 52/63 (1 known, 10 n/a) | pending | pending | 31/31 · 63/63 |

<!-- end parity table -->

Cells are transitions realized · conformance vectors the backend agrees with,
out of that net's vectors in pflow-cel's v2 suite (sha256 `1679ab4f…`). For
Solidity, "known" counts the vectors listed as known disagreements and "n/a"
the vectors no contract call can express. The table is generated from the
contract manifests (`make contract-manifests`), and a test fails when it is
stale.

`codegen` above stays the port of the Go generators, frozen with the `erc::`
goldens. The canonical standards have their own emitter, `standard`, which
reads what those templates could not express: access modifiers, roles,
declared bindings, structs, batch arcs, genesis parameters and custom
errors. It never branches on a contract's name. What a standard is comes
from its net.

### What a transition compiles to

Every transition `t` has two functions:

- `t(...)` is public and has the standard's ABI (OpenZeppelin's, or the
  EIP's): `transfer(address to, uint256 value) returns (bool)`,
  `grantRole(bytes32 role, address account)`,
  `permit(owner, spender, value, deadline, v, r, s)`, and so on
  (`plan::SIGS`). The net pins some arguments with its guard. Examples are
  ERC-20 `approve`'s `current == allowances[caller][spender]`, ERC-4626's
  `shares == ...`, and AccessControlEnumerable's `index`, `count` and
  `moved`. `t` derives these from storage (`plan::Derivation`). It also
  computes the declared bindings: `clock` is `block.timestamp`; `view` is
  a public view over storage (`maxWithdraw`, `maxRedeem`, `vestedPayout`);
  `signature` is EIP-712 plus `ecrecover`, with OZ's `Permit` type hash and
  domain; `verifier` is a call to the `IPflowVerifier` passed to the
  constructor. Then `t` fires the net. Last, it calls the receiver hook that a
  `callback` binding names (OZ calls hooks after the state change) and
  checks the clauses that read the hook's answer. Where a standard has a
  `bytes data` argument, the overload without it is generated too.
- `_pflow_t(caller, ...)` is internal, and is the firing itself. Its checks
  run in `pflow_tokenmodel::firing`'s order: token enablement
  (`PflowInsufficientTokens`); the access modifier, with OZ's errors
  `OwnableUnauthorizedAccount(account)` and
  `AccessControlUnauthorizedAccount(account, role)`; then each guard clause
  as written, which reverts `PflowGuardFalse(n)`. Two clauses revert
  with OZ's own error instead: Ownable's `newOwner != address(0)`
  (`OwnableInvalidOwner`) and `callerConfirmation == caller`
  (`AccessControlBadConfirmation`). The effect comes next, inputs then outputs
  in arc order. Its arithmetic keeps to the firing rule's `int64`: it reverts
  `PflowUnderflow` or `PflowOverflow`, and guard arithmetic that leaves
  `int64` reverts `PflowGuardError`. Last comes the declared event, with
  arguments that read places taken before the effect.

The deployment parameters (`genesis`) are the constructor's arguments, and
the constructor writes the net's initial marking. It emits the events OZ's
constructors emit: `OwnershipTransferred(0, owner)`, and
`RoleGranted(role, account, deployer)` for each initial grant. No ownership
surface the net does not state is generated. Roles are `bytes32 public
constant`s that equal their declared ids. The places are public state
variables under their own names, so `owner()`, `totalSupply()`, `nonces()`,
`locked()` and `userExpires()` are the standards' getters. OZ's view names
(`balanceOf`, `allowance`, `ownerOf`, `getApproved`, `isApprovedForAll`,
`hasRole`, `getRoleAdmin`, `getRoleMember`, `getRoleMemberCount`,
`getRoleMembers`, `totalSupply(id)`, `userOf`, `DOMAIN_SEPARATOR`) are added
when their places are there.

A net can pin an index into an address enumeration, as
AccessControlEnumerable does: `roleMembers[role][index] == account`. For such
a place the contract keeps an inverse index, `_pflowPos_<place>`, so that the
external function can derive `index`.

The ZKPoll contract takes the proof verifier's address as a constructor
argument after its genesis parameters, and calls
`IPflowVerifier.verifyProof(proof, [nullifier, choice, weight])`.
pflow-solidity does not generate circuits or the Groth16 verifier: deploy one
behind that interface. Declared events that no transition emits stay
declared and are never emitted: `RoleAdminChanged` (there is no
`setRoleAdmin` transition) and ERC-5192's `Locked`/`Unlocked`.

### Conformance vectors

`make verify-solidity` runs `examples/verify_standards`, which writes a
Foundry project (`target/solidity-standards`). That project holds one test
per `pflow/*` vector of pflow-cel's conformance suite (v2, 341 vectors over
the 14 nets). Each test deploys `<Name>Harness` with the walks' genesis
arguments. It loads the vector's `marking_in`, plus a zero wherever the
genesis marking holds something the vector does not. Then it fires the
transition through the harness, with every argument explicit, and requires
what the net requires. A valid firing must leave the output marking in
storage and emit the declared event. An invalid one must revert with the
exact data the violation maps to. A `marking_mismatch` vector fires validly,
and the test checks that the storage differs from the tampered output at the
vector's place. The 74 vectors of the frozen `erc::` nets, Gate and Shop are
not compiled by this emitter: `tests/parity.rs` holds the frozen nets.

The contract computes some bindings that the vector also states. The clock
is warped to the vector's `now`. `vestedPayout` without a clock binding is
warped to a block time at which the contract computes the vector's value.
The harness takes the callback, signature and verifier verdicts as
arguments: it stands in for the receiver, the signer and the verifier.

| class | vectors | what the test does |
|---|---|---|
| agree | 307 | the contract does what the vector says |
| known disagreement | 2 | a `view` binding computed from the marking differs from the vector's random one and changes the outcome; the test holds the contract to the net under the computed value |
| not a contract call | 32 | a declared binding is missing; an ABI call carries every argument, and the contract computes or is handed each declared binding |

The known disagreements are pinned in `vectors::KNOWN_DISAGREEMENTS`:
`Combined/vaultWithdraw/underflow` (the computed `maxWithdraw` refuses at
clause 2, before the effect would underflow) and `ERC5725/revoke/valid`
(`vestedPayout` at the vector's `now` is not the vector's `vestedAmount`).
`tests/standards.rs` fails if a listed vector agrees or an unlisted one
disagrees.

The harness bypasses the public functions, so `test/Wrappers.t.sol` checks
them end to end. It signs a real EIP-712 permit with `vm.sign`, then checks
that a replay, an expired deadline and a mirrored (high) `s` are refused,
as OZ's `ECDSA` refuses one. It sends ERC-721 tokens to receivers that
accept, answer wrongly and revert. It checks that an ERC-1363
`transferAndCall` to an account without code is refused. And it runs
ERC-4626 deposit, harvest and withdraw, and ERC-5725 create, claim and
revoke, at the block time.

### OpenZeppelin differential

`vendor/openzeppelin-contracts` is an unchanged subset of OpenZeppelin
Contracts v5.1.0 (MIT). For four standards, the generated contract and OZ's
receive the same seeded call sequences, with the same caller and calldata:
Ownable, AccessControl, AccessControlEnumerable, and ERC20. For ERC20, the
OZ side is the wizard preset: ERC20 + ERC20Burnable + AccessControl, with a
`MINTER_ROLE` mint. After every call the test requires the same success, the
same return or revert data, the same events, and the same state through the
views. A difference must be one of these, or the test fails:

| id | status | standards | what |
|---|---|---|---|
| `noop-grant` | ruled | AccessControl, Enumerable, ERC20 | OZ grants a role the account already holds as a silent no-op. The net refuses it, so that no firing emits `RoleGranted` for nothing |
| `noop-revoke` | ruled | same | the same for revoking a role the account lacks |
| `noop-renounce` | ruled | same | the same for renouncing a role the caller lacks |
| `infinite-allowance` | ruled | ERC20 | `approve(spender, type(uint256).max)`: OZ never spends it down; the net's values stop at `int64` (`PflowOverflow`) |
| `zero-address-caller` | ruled | ERC20 | OZ refuses `msg.sender == address(0)` as a sender, approver or spender; the net does not check it, and no transaction has that sender |
| `zero-address-member` | finding (v2.1) | Enumerable | address(0) is an empty slot of `roleMembers`, so the net cannot hold that member. After a revoke, the enumeration differs from OZ's (`test_finding_zero_address_member`) |
| `erc20-error-data` | finding (v2.1) | ERC20 | the net reverts `PflowGuardFalse(n)` where OZ reverts `ERC20InvalidSender/Receiver/Spender` or `ERC20InsufficientBalance/Allowance`. OZ also spends the allowance before it checks the receiver (`test_finding_erc20_error_data`) |

Each one also has a deterministic test (`test_ruled_*`, `test_finding_*`),
which fails if the divergence disappears or changes. The seeded sequences
must produce every ruled divergence of their standard. The generated Ownable
must not diverge at all.

## Sibling backends

These are separate repositories that compile the same schemas, sharing
`pflow_tokenmodel::guard`, `pflow_tokenmodel::erc` and
`pflow_tokenmodel::standards`:

| Backend | Chain | Repository |
|---|---|---|
| `pflow-solidity` | EVM | this crate |
| `pflow-cel` | CEL validation of proposed firings | `crates/pflow-cel` in this workspace |
| `pflow-solana` | Solana (Anchor) | [pflow-xyz/pflow-solana](https://github.com/pflow-xyz/pflow-solana) |
| `pflow-cosmwasm` | Cosmos (CosmWasm) | [pflow-xyz/pflow-cosmwasm](https://github.com/pflow-xyz/pflow-cosmwasm) |
