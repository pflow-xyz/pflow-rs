# CEL validation: checking a firing, not running it

`pflow-cel` (this repo) and go-pflow's `cel` package validate proposed
Petri-net firings, with guards written in [CEL](https://cel.dev), Google's
Common Expression Language. The two implement one API and are held to one
conformance file.

## Validation, not execution

A transaction is a **proposed firing**: a net, an input marking, a
transition, the transaction's bindings (its named arguments) and the output
marking it claims. A validator computes nothing on the transaction's behalf;
it only asserts. The firing is valid iff

- **(a) enabled**: the input marking enables the transition. Every normal or
  read arc from a token place finds at least its weight, no inhibitor arc
  finds its weight, and no token place ends above its capacity (capacity is
  a post-firing bound, netting out what the firing consumes; 0 is unbounded,
  as in the metamodel firing rule);
- **(b) guarded**: the transition's guard, in CEL, evaluates to `true` over
  the input marking and the bindings;
- **(c) conserved**: the proposed output marking equals the input marking
  plus the transition's incidence column, bound by the transaction.

`validate_firing(net, marking_in, transition, bindings, marking_out)` returns
`Ok(())` or the first `Violation`, whose kind names the rule broken
(`insufficient_tokens`, `inhibited`, `capacity_exceeded`, `guard_false`,
`guard_error`, `guard_untranslatable`, `underflow`, `overflow`,
`marking_mismatch`, and the malformed-proposal kinds). Where the standard
mandates a custom error for the refusal, `Violation::error` names it:
OpenZeppelin's `OwnableUnauthorizedAccount` /
`AccessControlUnauthorizedAccount` for `unauthorized`, and for
`guard_false` the `errors` entry of the first guard clause (top-level `&&`
conjunct, in order) that does not hold, such as `ERC20InsufficientBalance`
(docs/standards.md, "v2.1"). Every contract backend reverts with that error,
so Solana and CosmWasm can match it too. `propose_firing` gives
the output a valid firing must claim: what a client builds a transaction
with, never what a validator trusts.

CEL fits this job because it is not Turing-complete: no loops, no recursion,
evaluation bounded by the expression's size, and one specification with
implementations in Go, Java, C++ and Rust. Two validators in two languages
can be made to agree, and the conformance file checks that they do. Later, a
ZK circuit compiled from the same net is a third implementation, checked
against this plain one.

## Worked example: an ERC-20 transfer

go-pflow's `examples/erc` ERC-20 (`erc::go_pflow::erc020` here) has a data
place `balances: map[address]uint256`, an action `transfer` with the guard
`balances[from] >= amount && to != address(0)`, and two arcs:
`balances -[from]-> transfer` and `transfer -[to]-> balances`, each carrying
`amount`.

The guard in CEL, as both implementations write it:

```text
(((from in balances ? balances[from] : 0) >= amount) && (to != "0x0000000000000000000000000000000000000000"))
```

A read of a key the map does not hold yields the value type's zero, as
contract storage does, instead of CEL's "no such key" error, so the
translation needs the schema as well as the AST. `address(0)` is the zero
address string.

The proposal:

```json
{
  "transition": "transfer",
  "bindings":    {"from": "0x…a1", "to": "0x…b0", "amount": 25},
  "marking_in":  {"totalSupply": 100, "balances": {"0x…a1": 60, "0x…b0": 40}},
  "marking_out": {"totalSupply": 100, "balances": {"0x…a1": 35, "0x…b0": 65}}
}
```

(a) holds (no token places), (b) is `60 >= 25 && to != 0x0…0`, and (c): the
input arc subtracts 25 at `balances[from]`, the output arc adds 25 at
`balances[to]`, giving exactly `marking_out`. Valid. Claim `"0x…b0": 66` and
the verdict is `marking_mismatch` at `balances`; claim `"totalSupply": 101`
and it is `marking_mismatch` at `totalSupply`; ask to move 61 and it is
`guard_false`. A transfer whose amount empties a balance may write the zero
out or leave the entry absent: absent entries hold their type's zero, so
both are the same marking.

The model has no `caller == from` guard, so anyone may move anyone's tokens,
and the vectors say so (`erc20-transfer-by-stranger` is valid). A model is
the place to fix that; the validator checks the model as written.

## The initial marking is a point from the unit

`initial_marking(net)` is a pure value, not a special first transaction. In
the monoidal category of markings, the unit `I` is the marking of no places
(`unit()`), each place's initial value is a point `I → P` from the unit into
that place's state space (`point(state)`: its declared initial value, or its
type's zero), and a net's initial marking is those points tensored together
(`tensor`, defined only on disjoint places):

```text
initial_marking(net) = point(p1) ⊗ point(p2) ⊗ … ⊗ point(pn)
```

So genesis is not a special case: it is this value, and the first
transaction (`erc20-mint-genesis` in the vectors) is validated against it like
any other. Composition of nets (Baez and Master's open Petri nets) composes
initial markings the same way, place by place: a net built only by
tensoring and gluing gets its initial marking from its parts, with nothing
to special-case.

## Semantics, precisely

- **Markings.** A token place holds a non-negative integer. A data place
  holds a value of its declared type: integers (int64 for now), addresses as
  `"0x…"` strings, bools, strings, objects for structs, and for
  `map[K]V` a JSON object (integer keys as canonical decimal strings, which
  become CEL `int` keys). Absent places and entries are zero; comparison is
  on the canonical form, which drops zero entries.
- **Arcs on data places** follow the contract backends (and, since
  version 2, `pflow_tokenmodel::Runtime`, which shares this crate's
  checks and effect through `pflow_tokenmodel::firing`): a numeric value is
  subtracted (input) or added (output); an address, bytes32, bool, string or
  struct value is cleared (input) or assigned (output). An arc's value is a
  binding or a literal (an integer, `true`, `false`); an arc with none
  carries `to` into an address place, `isApproved` (or `true` when unbound)
  into a bool place, and `amount` otherwise. An arc with no keys on a scalar
  place applies to the scalar (`mint → totalSupply`). A batch arc applies
  once per element of its array bindings. Inputs apply before outputs, each
  in arc order, and an unsigned place that would go below zero is
  `underflow`.
- **Access** (`onlyOwner`, `onlyRole(R)`) is checked after enablement and
  before the guard, as its own CEL conjunct (`access_cel` in the vectors):
  `caller == owner`, or `roles[R][caller]` with the zero-default reads. A
  caller who fails it is `unauthorized`. In guards, `hasRole(r, a)` is
  `roles[r][a]`, `getRoleAdmin(r)` is `roleAdmin[r]`, and a declared role's
  name is its bytes32 id as a string literal. See `docs/standards.md`.
- **Declared bindings** (`now`, `maxWithdraw`, `signatureValid`,
  `receiverAccepted`, …) are values the transaction carries from outside the
  net: a missing one is `missing_binding`, one of the wrong type
  `malformed_bindings`. The validator checks the firing against the value;
  it cannot recompute it.
- **Struct types** declared in the schema have a zero value: a missing key
  reads as `{"total": 0, "start": 0, …}` (every field, in declaration
  order), and a stored struct missing a field reads that field's zero.
- **Capacity** is a token place's `capacity` in the schema (a `Net`'s
  `capacity` map still works and wins).
- **Guards** translate operator for operator, fully parenthesized. `len` is
  CEL's `size`. A float literal, a function CEL has not got (`sum`, or
  contract code such as ERC-5725's `vestedAmount`), or a CEL reserved word is
  `guard_untranslatable`: a validator cannot call contract code. An
  evaluation error (an unbound name, `/ 0`, int64 overflow) is `guard_error`.
  CEL's `&&` and `||` absorb errors (`false && error` is `false`), and the
  vectors pin that.
- **Bindings** may not share a name with a place (`binding_shadows_state`):
  a guard identifier must mean one thing.

## Conformance

`crates/pflow-cel/testdata/conformance.json` here and
`cel/testdata/conformance.json` in go-pflow are the same bytes; each repo's
test suite pins its sha256, so a change in one fails both until the copies
and both pins agree. Version 5 (sha256 `cc41a9b3…`) holds the nets (every `erc::all()` schema,
every canonical standard `standards::all()` instantiated with the walk's
genesis arguments, a token net with weights, a read arc, an inhibitor and
capacities, and a data net with arithmetic, comparison, string and bool
guards), the CEL text of every guard and access conjunct (which both
implementations must write byte for byte), every net's initial marking, and
666 proposed firings, each naming the element id of its transition
(`transition_id`), and, for a refusal the standard maps to a custom error,
that error (`expect.error`; 25 distinct errors across the vectors). Version 1's
74 hand-written firings are kept (one,
`erc721-go-pflow-mint`, is now valid under the value-less-arc rule). The
standards' vectors are generated from seeded walks: a valid firing of every
transition, owner/member/stranger callers for every access-guarded one,
missing and adverse declared bindings, one refusal of each kind and of each
custom error the walks met, one refusal per clause with a custom error that
fails first at that clause (E6; the eight clauses no signable transaction
reaches are listed in `docs/standards.md`), for each transition with a
receiver hook the hook refusing together with each other clause and with
the effect (E7, version 5: the error is the first failing clause in guard
order, the guard before the effect), a tampered output, and int64 boundary cases (mint 2^63-1, then
`overflow`; a guard whose arithmetic leaves int64, `guard_error`). Each is
checked against the native evaluator and CEL when generated, error name
included. A `view` binding (ERC-4626 `maxWithdraw`/`maxRedeem`, ERC-5725
`vestedAmount`) is not drawn at random but computed from the marking by
`pflow_tokenmodel::standards::reference` (the EIP-4626 and EIP-5725
formulas, int64), so a contract that computes the binding itself agrees
with every vector. `pflow_tokenmodel::Runtime` runs every vector too
(`crates/pflow-tokenmodel/tests/conformance_runtime.rs`, which pins the same
sha256).

Version 4 (standards v2.2) also: a callback's receiver (`to`, `spender`) is
never the caller in a `pflow/*` vector (B7); and a vector some backend cannot
send as a contract call carries `not_a_call`, the classes that apply from the
file's `not_a_call_classes` (B9, `docs/standards.md`). CEL, go-pflow and
Runtime run every vector whatever its classes.

Version 3 changes from version 2 (sha256 `1679ab4f…`, 415 firings): the
`error` of each refusal; the standards v2.1 nets (OZ clause order and
errors, `roleMemberPositions`, ERC-2612's `signer` binding, views,
interfaces, genesis events); computed view bindings; one vector per custom
error a walk met.

The file is generated here (`make cel-vectors`, from
`crates/pflow-cel/examples/gen_conformance.rs`); `make verify` regenerates it
and fails on any difference, runs the vectors, and compares go-pflow's copy
when that repo is checked out beside this one (`GO_PFLOW=../go-pflow`).

Libraries: [cel-rust](https://github.com/cel-rust/cel-rust) (crate `cel`
0.16, MIT) here; [cel-go](https://github.com/google/cel-go) (module
`cel.dev/cel-go` v0.33, Apache-2.0) in go-pflow, where `cel` is its own Go
module so cel-go and protobuf stay out of go-pflow's core dependency graph.
`pflow-cel` is behind the umbrella crate's `cel` feature.

## Limits and open questions

- Integers are int64; uint256 balances beyond 2^63 need a big-integer CEL
  value (cel-go has none built in either).
- Default-on-missing reads repeat the map expression
  (`operators[owners[tokenId]][caller]` grows quickly). cel-go's optional
  syntax (`m[?k].orValue(0)`) is shorter but cel-rust lacks it.
- Address strings are compared as written; nothing normalizes case.
- An undeclared struct type (bitwrap's `VestingSchedule` in the frozen
  `erc::bitwrap` schemas) still has no known zero; the canonical standards
  declare theirs.
- cel-rust's parser recurses deeply on the long zero-default reads, so
  `eval_cel` runs a long program on a thread with a large stack.

## Mutants

`make mutants-cel` (CI's `test` job, release build;
`crates/pflow-cel/tests/mutants.rs`, an ignored test in a debug run) holds
the vectors to the faults a translator bug would make. For every clause
(top-level `&&` conjunct, as written) of every `pflow/*` guard: the clause
dropped (replaced by `true`, so the other clauses keep their numbers and
errors), and for a comparison the wrong comparison (`>=`/`>`, `<=`/`<`,
`==`/`!=` swapped). 602 mutants. Each must be killed:

| by | killed |
|---|---|
| a conformance vector of its net getting another verdict (validity, violation, place or error) | 462 |
| a transaction from the seeded walks (seeds 1..=40, 400 per transition spread over them) getting another verdict from pflow-cel | 77 |
| such a transaction with one binding changed (a number by one or to zero, an address to another account, a bool or struct field flipped or moved by one), with the guard's equality-pinned bindings pinned again or not | 61 |
| listed as equivalent, with why | 2 |

The two equivalent mutants drop ERC-5725's `schedules[tokenId].revokedAt ==
0` (in `pflow/ERC5725` `revoke` and `pflow/Combined` `vestRevoke`): `revoke`
sets `revokedAt` and clears `revocable` in one write, so clause 2
(`revocable`) refuses every reachable schedule that clause 3 would. The test
fails on a survivor and on a listed mutant that something kills.

## Rust and Go, over random walks

`make cel-differential` (CI's `cel-go` job) runs seeded random walks over
`standards::all()` (`examples/cel_walks.rs`, seeds 1..=16: 14 nets, 133
guards, 65,600 firings) and pipes them, as JSON lines, to go-pflow's
`cel/cmd/celdiff`. That requires go-pflow's `cel` (cel-go) to write the same
CEL for every guard and access conjunct, byte for byte, and to give every
firing pflow-cel's verdict: valid, or the same violation, place and custom
error. The vectors pin both to a fixed set; the walks reach transactions the
vectors do not hold. The CI job checks out go-pflow `main` and skips, with a
warning, until `cel/cmd/celdiff` is there (go-pflow PR 26).
