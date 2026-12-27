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

Or with the umbrella crate, from a checkout (the `pflow` on crates.io has no
such feature yet): `pflow = { path = "../pflow-rs/crates/pflow", features = ["solidity"] }`, then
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
| 2 | `pflow/AccessControl` | 3/3 · 11/11 | pending | pending | 3/3 · 11/11 |
| 3 | `pflow/AccessControlEnumerable` | 3/3 · 11/11 | pending | pending | 3/3 · 11/11 |
| 4 | `pflow/ERC20` | 8/8 · 30/30 | pending | pending | 8/8 · 30/30 |
| 5 | `pflow/ERC721` | 9/9 · 44/46 (2 n/a) | pending | pending | 9/9 · 46/46 |
| 6 | `pflow/ERC1155` | 10/10 · 57/61 (4 n/a) | pending | pending | 10/10 · 61/61 |
| 7 | `pflow/ERC2612` | 9/9 · 33/35 (2 n/a) | pending | pending | 9/9 · 35/35 |
| 8 | `pflow/ERC1363` | 11/11 · 50/53 (3 n/a) | pending | pending | 11/11 · 53/53 |
| 9 | `pflow/ERC4626` | 11/11 · 41/43 (2 n/a) | pending | pending | 11/11 · 43/43 |
| 10 | `pflow/ERC4907` | 10/10 · 44/46 (2 n/a) | pending | pending | 10/10 · 46/46 |
| 11 | `pflow/ERC5192` | 9/9 · 44/46 (2 n/a) | pending | pending | 9/9 · 46/46 |
| 12 | `pflow/ERC5725` | 11/11 · 39/43 (4 n/a) | pending | pending | 11/11 · 43/43 |
| 13 | `pflow/ZKPoll` | 6/6 · 23/24 (1 n/a) | pending | pending | 6/6 · 24/24 |
| 14 | `pflow/Combined` | 31/31 · 123/133 (10 n/a) | pending | pending | 31/31 · 133/133 |

<!-- end parity table -->

Cells are transitions realized · conformance vectors the backend agrees with,
out of that net's vectors in pflow-cel's v5 suite (sha256 `cc41a9b3…`). For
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
  `shares == ...`, and AccessControlEnumerable's `index` (from
  `roleMemberPositions`), `count`, `shift` and `moved`. `t` derives these
  from storage (`plan::Derivation`). It also computes the declared bindings:
  `clock` is `block.timestamp`; `view` is a public view over storage
  (`maxWithdraw`, `maxRedeem`, `vestedPayout`); `signature` is EIP-712 plus
  `ecrecover`, with OZ's `Permit` type hash and a domain named for the
  token, giving the recovered `signer` (`address(0)` for an `s` in the
  upper half, which OZ's `ECDSA` refuses); `verifier` is a call to the `IPflowVerifier` passed to the
  constructor. Then `t` fires the net. Last, it calls the receiver hook that a
  `callback` binding names (OZ calls hooks after the state change) and
  hands its answer to `_pflow_t_after` (see *The receiver hook and the
  error a refusal names*, below). Where a standard has a
  `bytes data` argument, the overload without it is generated too.
- `_pflow_t(caller, ...)` is internal, and is the firing itself. Its checks
  run in `pflow_tokenmodel::firing`'s order: token enablement
  (`PflowInsufficientTokens`); the access modifier, with OZ's errors
  `OwnableUnauthorizedAccount(account)` and
  `AccessControlUnauthorizedAccount(account, role)`; then each guard clause
  as written. A clause the net maps to a custom error (`Action.errors`,
  standards v2.1) reverts with it and its arguments, such as
  `ERC20InsufficientBalance(caller, balances[caller], value)` or
  `ERC721IncorrectOwner(from, tokenId, owners[tokenId])`. Any other clause
  reverts `PflowGuardFalse(n)`. The clauses that read a receiver hook's
  answer are checked after the hook, in `_pflow_t_after`, which is also
  handed the names their errors read; a clause after the receiver's, or the
  effect, that fails is named there too (below). The effect comes next, inputs then outputs
  in arc order. Its arithmetic keeps to the firing rule's `int64`: it reverts
  `PflowUnderflow` or `PflowOverflow`, and guard arithmetic that leaves
  `int64` reverts `PflowGuardError`. Last comes the declared event, with
  arguments that read places taken before the effect, then the events the
  action also emits when their condition holds (`Action.emits`: ERC-5192
  `Locked` on a locking `safeMint`).

#### The receiver hook and the error a refusal names

On success, every backend calls the receiver hook after the effect and the
event, as OZ does: `t` runs `_pflow_t`, then asks the hook, then checks the
clauses that read its answer in `_pflow_t_after`. A refusal names the net's
first failing clause, with the hook's answer a guard binding like any other
(`receiverAccepted`, `spenderAccepted`): clauses in guard order, the guard
before the effect (`pflow_tokenmodel::firing`). With the hook called last
those two rules meet in two places, and conformance v5 has a vector for
each (standards.md, *Conformance v5*):

- a clause after the receiver's: ERC-4907 and ERC-5192 `safeTransferFrom`
  check clause 6 (`currentExpires == userExpires[tokenId]`,
  `!locked[tokenId]`) after `receiverAccepted` (clause 5);
- the effect: a short ERC-1155 batch underflows in the effect (the guard
  has no per-element balance clause), and a mint can pass `int64`.

In a transition whose guard reads a hook's answer, `_pflow_t` therefore
reverts at a failing clause before the receiver's, as before, but
*returns* the index of a failing clause after it, before the effect, and
returns `type(uint256).max` (underflow) or `type(uint256).max - 1`
(overflow) where the effect would fail, instead of reverting. The external
function then asks the hook (the transaction reverts either way, so this is
the only path on which the hook is asked before a complete effect) and
`_pflow_t_after(answer, pflowLate, ...)` walks the clauses from the
receiver's on, in guard order: a clause that reads the answer reverts with
its error when false, the returned clause reverts with its error at its
place, and the effect's failure last (`PflowUnderflow` / `PflowOverflow`).
So the hook is asked early only where its answer decides the named error,
as pflow-solana does (its `b96dbcb`). Before this, the contract named
clause 6 (`PflowGuardFalse(6)`) and the underflow (`PflowUnderflow`) where
the net names `ERC721InvalidReceiver(to)` and `ERC1155InvalidReceiver(to)`;
v4 had no vector combining the two failures, and the suite compared only
the violation's kind, so it did not see it. Since v5 `vectors::Outcome`
compares the failing clause as well, and the mutants `hook-order` hold the
new order.

OZ's own order differs in one of these cases: an ERC-1155 batch transfer
to a refusing receiver whose balance is short reverts
`ERC1155InsufficientBalance` in OZ (its `_update` runs before the
acceptance check), and `ERC1155InvalidReceiver` here. That is the ruled
divergence `receiver-before-balance` (below). For ERC-721 OZ checks the
receiver's acceptance after every other check, as the net's guard does, and
OZ has no ERC-4907/5192 preset to compare clause 6 with.

The deployment parameters (`genesis`) are the constructor's arguments, and
the constructor writes the net's initial marking. It emits the events OZ's
constructors emit: `OwnershipTransferred(0, owner)`, and
`RoleGranted(role, account, deployer)` for each initial grant, then the
net's `genesis_events` (`RoleAdminChanged(role, DEFAULT_ADMIN_ROLE,
DEFAULT_ADMIN_ROLE)` for each granted role, as an OZ constructor that calls
`_setRoleAdmin` does). The genesis parameters the declared views read
(`name`, `symbol`, `decimals`, `baseURI`, `uri`) are kept in storage. No ownership
surface the net does not state is generated. Roles are `bytes32 public
constant`s that equal their declared ids. The places are public state
variables under their own names, so `owner()`, `totalSupply()`, `nonces()`,
`locked()` and `userExpires()` are the standards' getters. OZ's view names
(`balanceOf`, `allowance`, `ownerOf`, `getApproved`, `isApprovedForAll`,
`hasRole`, `getRoleAdmin`, `getRoleMember`, `getRoleMemberCount`,
`getRoleMembers`, `totalSupply(id)`, `balanceOfBatch`, `userOf`,
`DOMAIN_SEPARATOR`) are added when their places are there. The net's
declared views (`Schema.views`: `name`, `symbol`, `decimals`, `tokenURI`,
`uri`) are generated as declared, `tokenURI` with OZ's rule. So is
`supportsInterface`, which answers the ids `Schema.interfaces` lists.

A net can pin an index into an address enumeration with
`M[k..][index] == account`. For such a place the contract keeps an inverse
index, `_pflowPos_<place>`, so that the external function can derive
`index`. Since standards v2.1 no canonical net needs it:
AccessControlEnumerable keeps the positions itself (`roleMemberPositions`).

The ZKPoll contract takes the proof verifier's address as a constructor
argument after its genesis parameters, and calls
`IPflowVerifier.verifyProof(proof, [nullifier, choice, weight])`.
pflow-solidity does not generate circuits or the Groth16 verifier: deploy one
behind that interface. Since standards v2.1 every declared event is
emitted: `RoleAdminChanged` at genesis, ERC-5192's `Locked` on a locking
mint (`Unlocked` is no longer declared).

### Conformance vectors

`make verify-solidity` runs `examples/verify_standards`, which writes a
Foundry project (`target/solidity-standards`). That project holds one test
per `pflow/*` vector of pflow-cel's conformance suite (v5, 592 vectors over
the 14 nets). Each test deploys `<Name>Harness` with the walks' genesis
arguments. It loads the vector's `marking_in`, plus a zero wherever the
genesis marking holds something the vector does not. Then it fires the
transition through the harness, with every argument explicit, and requires
what the net requires. A valid firing must leave the output marking in
storage and emit the declared event. An invalid one must revert with the
exact data the violation maps to: for `guard_false`, the failing clause's
custom error with its arguments evaluated over the vector, which is the
vector's `expect.error`, or `PflowGuardFalse(n)` when the net maps none. A `marking_mismatch` vector fires validly,
and the test checks that the storage differs from the tampered output at the
vector's place. The 74 vectors of the frozen `erc::` nets, Gate and Shop are
not compiled by this emitter: `tests/parity.rs` holds the frozen nets.

The contract computes some bindings that the vector also states. The clock
is warped to the vector's `now`. `vestedPayout` without a clock binding is
warped to a block time at which the contract computes the vector's value.
The harness takes the callback, signature and verifier answers as
arguments: it stands in for the receiver, the signer and the verifier.

| class | vectors | what the test does |
|---|---|---|
| agree | 560 | the contract does what the vector says, down to the failing clause |
| known disagreement | 0 | (v2 had 2: a `view` binding drawn at random) |
| not a contract call | 32 | a declared binding is missing; an ABI call carries every argument, and the contract computes or is handed each declared binding |

Since v3 the vectors' `view` bindings are what the contract computes
(`pflow_tokenmodel::standards::reference`), so `vectors::KNOWN_DISAGREEMENTS`
is empty. v2's `Combined/vaultWithdraw/underflow` and
`ERC5725/revoke/valid` are gone. `tests/standards.rs` fails if a vector
disagrees. Since v5 a disagreement includes naming another clause than the
net's first failing one (`vectors::Outcome::same` compared the kind only
before). That tightening found one more vector off the rule above: v4's
`Combined/vestRevoke/now-1000000000000` set the clock to 10^12 but kept the
`vestedAmount` of the original time, so the contract (which computes it)
failed clause 7 where the net failed clause 12. v5's generator computes the
view bindings of a flipped binding again; that vector and
`ERC5725/revoke/now-1000000000000` changed, and the list stays empty.

The harness bypasses the public functions, so `test/Wrappers.t.sol` checks
them end to end. It signs a real EIP-712 permit with `vm.sign`, then checks
that a replay (`ERC2612InvalidSigner`), an expired deadline
(`ERC2612ExpiredSignature`) and a mirrored (high) `s` are refused, the last
as OZ's `ECDSA` refuses one. It sends ERC-721 tokens to receivers that
accept, answer wrongly and revert (`ERC721InvalidReceiver`; OZ would bubble
a reverting receiver's reason). It checks that an ERC-1363
`transferAndCall` to an account without code is refused
(`ERC1363InvalidReceiver`). And it runs ERC-4626 deposit, harvest and
withdraw (`ERC20InsufficientAllowance`, `ERC4626ExceededMaxWithdraw`), and
ERC-5725 create, claim and revoke, at the block time.

### OpenZeppelin differential

`vendor/openzeppelin-contracts` is an unchanged subset of OpenZeppelin
Contracts v5.1.0 (MIT). For six standards, the generated contract and OZ's
receive the same seeded call sequences, with the same caller and calldata:
Ownable, AccessControl, AccessControlEnumerable, ERC20, ERC721 and ERC1155.
The token sides are OZ's wizard presets: ERC20 + ERC20Burnable +
AccessControl with a `MINTER_ROLE` mint; ERC721 + ERC721Burnable +
AccessControl with a `MINTER_ROLE` `safeMint` and a base URI; ERC1155 +
ERC1155Burnable + ERC1155Supply + AccessControl with `MINTER_ROLE` `mint`
and `mintBatch`. After every call the test requires the same success, the
same return or revert data, the same events (of a call that succeeds: a
reverted call's logs are rolled back, though Foundry records the ones
emitted before the revert), and the same state through the views (for
ERC721 `balanceOf`, `ownerOf`, `getApproved`, `isApprovedForAll`,
`tokenURI`; for ERC1155 `balanceOf`, `totalSupply(id)`, `isApprovedForAll`,
each compared as raw return or revert data). A difference must be one of
these, or the test fails:

| id | status | standards | what |
|---|---|---|---|
| `noop-grant` | ruled | AccessControl, Enumerable, ERC20, ERC721, ERC1155 | OZ grants a role the account already holds as a silent no-op. The net refuses it, so that no firing emits `RoleGranted` for nothing |
| `noop-revoke` | ruled | same | the same for revoking a role the account lacks |
| `noop-renounce` | ruled | same | the same for renouncing a role the caller lacks |
| `infinite-allowance` | ruled | ERC20 | `approve(spender, type(uint256).max)`: OZ never spends it down; the net's values stop at `int64` (`PflowOverflow`) |
| `zero-address-caller` | ruled | ERC20 | OZ refuses `msg.sender == address(0)` as a sender, approver or spender; the net does not check it, and no transaction has that sender |
| `batch-of-one-event` | ruled | ERC1155 | a batch call (`mintBatch`, `safeBatchTransferFrom`, `burnBatch`) with one id: OZ's `_update` emits `TransferSingle` for a batch of one, the net emits the batch transition's declared `TransferBatch`; EIP-1155 accepts either, and the balances agree |
| `batch-balance-error` | ruled | ERC1155 | a batch transfer or burn whose balance is short: OZ reverts `ERC1155InsufficientBalance` from inside its loop, the net `PflowUnderflow` from the effect, because the guard grammar has no per-element clause (`docs/standards.md`, v2.1) |
| `receiver-before-balance` | ruled | ERC1155 | a batch transfer to a receiver that refuses, whose balance is short: OZ checks the balance in `_update` before the hook and reverts `ERC1155InsufficientBalance(from, 1, 2, id)`; the net's receiver clause is guard, before the effect, so it reverts `ERC1155InvalidReceiver(to)` (conformance v5 `ERC1155/safeBatchTransferFrom/receiver-refuses-effect`). Shown by its deterministic test only: the sequences' receivers have no code and always accept |

These eight are the only divergences left. Each one also has a
deterministic test (`test_ruled_*`), which fails if the divergence
disappears or changes. The seeded sequences must produce every ruled
divergence of their standard (each ACL sequence opens with a grant of a
held role) except `receiver-before-balance`, which needs a receiver
contract that refuses (`Std::pinned`: `test_ruled_receiver_before_balance`
deploys one, and checks that with the balance there both refuse alike), and
the generated Ownable must not diverge at all. v2's two
findings were fixed in standards v2.1, and their tests now require
agreement. `test_agree_zero_address_member`: address(0) is an Enumerable
member like any other (the sequences grant and revoke it too), and the
enumeration after a revoke is OZ's. `test_agree_erc20_error_data`: OZ's
errors with OZ's data, the allowance checked before the receiver.

The OZ presets' constructors call `_setRoleAdmin(MINTER_ROLE,
DEFAULT_ADMIN_ROLE)`, which is what the net's genesis states, so the
constructor events agree.

The ERC721 differential found one fault, fixed with it: the generated
`balanceOf(address(0))` returned 0, where OZ reverts
`ERC721InvalidOwner(address(0))` and EIP-721 says queries about the zero
address throw. The emitter writes that check where `balanceOf(address)`
reads the ERC-721 part's balances: the unprefixed `balances` beside the
unprefixed `owners` (ERC721, 4907, 5192, 5725). A declared error does not
place the rule: Combined declares `ERC721InvalidOwner` for its `vest*`
ERC-721, but its `balanceOf(address)` is the ERC-20 part's, and OZ's
`ERC20.balanceOf(address(0))` is 0 (found by pflow-cosmwasm's OZ-query
oracle; `test_combined_balance_of_zero_is_the_erc20s` in
`Views.differential.t.sol`, `balance_of_zero_follows_the_part` in
`tests/standards.rs`). The other views that raise a declared error do so
only beside a place that one standard alone has (`owners` for
`ERC721NonexistentToken`, ERC-1155's `balances` for
`ERC1155InvalidArrayLength`).

The same oracle found that `getRoleMember(role, index)` with `index` at or
past `getRoleMemberCount(role)` returned address(0), where OZ's
AccessControlEnumerable reads `EnumerableSet.at`, `_values[index]`, and so
reverts `Panic(0x32)` (array out of bounds). The generated contract now
reverts with the same data, and the AccessControlEnumerable differential's
state check queries at the count, one past it and at `type(uint256).max`.

### Mutants

`make mutants-solidity` (CI's `solidity` job) holds the conformance and
differential tests to the faults an emitter bug would make.
`standard::mutants::MUTANTS` lists thirteen, each a one-line change inside one
generated function: a guard off by one (`erc20-transfer-balance-plus-one`,
`erc1155-transfer-balance-strict`), a dropped clause
(`erc20-transferFrom-no-receiver-check`, `erc721-transferFrom-no-owner-check`),
an output arc moving the wrong value (`erc20-transfer-credit-plus-one`,
`erc721-safeMint-owner-is-caller`), the wrong error
(`erc20-approve-generic-error`, `erc721-approve-generic-error`) and a
missing event (`erc20-approve-no-event`, `erc721-safeMint-no-event`,
`erc1155-burn-no-event`) and a failure after the receiver's clause named
before the hook has answered (`hook-order`: `erc4907-late-clause-before-hook`
reverts clause 6 at once, `erc1155-batch-underflow-before-hook` lets the
batch underflow revert in the effect). `examples/mutants.rs` checks the unmutated
contracts pass, then applies each mutant, runs `forge test --match-path
'test/<Name>.*'` and restores the source; a surviving mutant fails it. All
thirteen are killed. A unit test fails if a mutant no longer applies to the
emitted source, so a renamed function cannot turn one into a no-op.

`test/Views.differential.t.sol` holds the declared views to OZ's presets.
`supportsInterface` must answer alike for every id involved
(`type(I).interfaceId` of IERC165, IAccessControl(Enumerable), IERC721,
IERC721Metadata, IERC1155, IERC1155MetadataURI and IERC1363, as solc
computes them from OZ's interfaces, plus EIP-4907's and EIP-5192's and two
ids no one supports). It also checks ERC-20 `name`, `symbol` and
`decimals`, ERC-721 `name`, `symbol` and `tokenURI` (a nonexistent token's
revert data, a minted token, an empty base), and ERC-1155 `uri` and
`balanceOfBatch` (and its unequal-lengths revert data). The OZ ERC721 and
ERC1155 wizard presets are compiled from the vendored subset, which now
includes them.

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
