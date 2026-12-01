# Conformance v6: the net is the oracle

`crates/pflow-cel/testdata/conformance.json`, version 6. One file, one source
of truth: the Petri net. Every backend (Solidity, Anchor, CosmWasm, CEL, the
Runtime, go-pflow's `cel`) is judged against what the net's firing rule
(`pflow_tokenmodel::firing`) says, over a bounded part of the net's
reachability graph, with the net's own invariants asserted after every step.

A proof can sit behind this as a third witness. It is not built. What is
built is the bounded check and the invariants, because a check that runs
against the deployed bytecode, the compiled program and the Wasm contract
catches what a proof of the model cannot (the compiler, the codegen, the
platform), and because a failing trace is a concrete transaction anyone can
replay.

## Before v6

v1 to v5 held each backend to single firings: a marking loaded into
storage, one transaction, the marking or the refusal expected. The firings
were two kinds. About 74 were written by hand, with verdicts worked out from
the arcs and guards. The `pflow/*` ones came from seeded random walks over
`standards::all()` (`standards::walk`), each expectation computed by the
firing rule and cross-checked against CEL. Nothing enumerated the net's
reachability graph, nothing chose edge values on purpose (a handful of
hand-built int64 vectors apart), and nothing checked an invariant.

## What v6 adds

Three sections beside the unchanged v5 `firings`, `guards` and
`initial_markings`:

| section | what it is |
|---|---|
| `traces` | paths from the genesis marking through the bounded reachability graph |
| `invariants` | the net's P-invariants, derived from its arcs |
| `trace_bounds` | the domains and bounds used, and what each exploration found |

### The bounded reachability graph (`standards::bounded`)

`explore(net, genesis, domain, bounds)` builds the graph level by level.
At every state it asks the firing rule what each transaction a `Domain`
offers comes to (`standards::enumerate`): a next marking, or the refusal
(violation kind, where, the standard's custom error). A valid transaction
leads to a state; a refused one leaves the state alone. The transactions of
an action are the combinations of its free variables over the domain, built
the way a wallet builds them (the bindings the guard pins by equality are
pinned, as `walk` does), deduplicated, in a fixed order. When a domain offers
more than `combinations_per_action` combinations, a fixed-seed draw picks
that many. Nothing else is random, and the same inputs give the same file.

Two tiers per net:

| tier | accounts | integers | depth | beam |
|---|---|---|---|---|
| `small` | admin, minter, B, C, the zero address | 0 to 3, and what the marking holds (and +-1), up to 6 | 4 | 24 |
| `edge` | admin, minter, B, the zero address | 0, 1, 2, `i64::MAX - 1`, `i64::MAX`, and what the marking holds (+-1) at those edges | 3 | 16 |

`edge` is where the bounds are chosen to find what small numbers miss:

- integers `0`, `1`, `2`, `i64::MAX - 1`, `i64::MAX`. "Max" is int64 max
  (docs/standards.md, Integers), every backend's common integer; a value
  that would leave int64 is the net's `overflow`, and the graph reaches it
  from a state that holds `i64::MAX` (a mint to someone else past a full
  supply), not by sending an out-of-range number;
- the zero address as a caller and as every address operand;
- an account against itself (self-transfer, self-approval, a role granted to
  oneself);
- the boundaries of a balance or an allowance, because the integer domain
  includes what the marking holds and one more and one less than it, and the
  pins' `<=` boundary: `amount == balance - 1`, `== balance`, `== balance + 1`.

When the graph outgrows `depth` x `beam`, each level keeps the `beam`
richest new states (those holding int64 edges first, then more places in
use, then more entries) and `complete` is `false`: the graph is a beam
search, and `trace_bounds.graphs[]` says so per net and tier. It is
`true` for Ownable and Gate. Every kept state has every offered
transaction evaluated, kept or not.

Today: 30 graphs, 1,872 states, about 1.4 million transactions evaluated by
the firing rule (190,922 of them valid).

### Traces

`select` cuts paths from genesis until every action and outcome is covered
(`action|outcome`: each transition valid, and each way it is refused by
violation kind, place and error), then spends what is left of the step
budget on the same keys at the domain's edges (zero address, same account,
`0`, `1`, `i64::MAX - 1`, `i64::MAX`, and the pairs of an address flag with
an integer flag, so a self-transfer of zero does not stand in for a
self-transfer of one). Refusals leave the state alone, so a trace takes the
refusals worth covering at a state before it leaves it. A refusal a backend
cannot send (the zero address as the caller) counts last.

```json
{ "name": "ERC20/edge/03", "net": "pflow/ERC20", "tier": "edge",
  "initial": { ...genesis marking... },
  "steps": [
    { "transition": "mint", "bindings": {...},
      "expect": {"valid": true}, "marking": { ...the marking after... } },
    { "transition": "transfer", "bindings": {...},
      "expect": {"valid": false, "violation": "guard_false", "at": "transfer",
                 "error": "ERC20InsufficientBalance"},
      "not_a_call": ["zero_caller"] } ] }
```

A valid step carries the whole marking after it. A refused step carries
none: the marking is the one before. A valid step never has `not_a_call`
(the generator leaves such a transaction out of the graph and counts it in
`valid_edges_not_a_call`). A refused step may; the classes are those of
`not_a_call_classes`, and a backend that cannot send it skips it, which
changes nothing.

### How a backend replays a trace

1. Deploy once; the state is the genesis marking (check it).
2. For each step, in order: send the transaction with the step's bindings.
   - valid: it must succeed, emit the declared event, and afterwards the
     state must equal the step's marking, key by key, for every key the
     trace ever mentions (a key the marking omits reads zero), and for every
     address the trace mentions at an address-keyed position (so a credit to
     the wrong account is read back).
   - refused: it must fail with the error the violation maps to (the same
     map the v5 firings use) and the state must be as it was.
3. After every step, each invariant of the net, summed over those keys from
   the backend's own storage, equals its genesis total. This reads the
   backend's getters, not the expected marking, so it is a second check, not
   the first one restated.

This is the difference from v5. A v5 firing loads `marking_in` and fires
once; a bug that depends on what earlier transactions left behind (a stale
read, a second write to a key, a total that stops tracking) cannot show.
A trace carries the state.

### Invariants (`pflow_tokenmodel::invariants`)

A P-invariant is a weighting of places that every transition leaves
unchanged. The derivation reads only the arcs. For each transition it sums,
per place, what its arcs add and take away, each distinct value name
(`amount`, `shares`, a literal) its own symbol, then takes the integer null
space of that matrix. Two kinds of total:

- `sum(place)`: the sum of every numeric leaf of a numeric place (every
  balance; every allowance). ERC-20: `sum(totalSupply) - sum(balances) == 0`.
  ERC-4626 has two, ERC-5725 `sum(payoutBalances) - sum(payoutSupply) +
  sum(totalLocked) == 0`, Combined five.
- `count(place)`: the number of entries of an address-valued register
  (ERC-721's `owners`). ERC-721: `count(owners) - sum(balances) == 0`.

17 invariants over 10 nets today (`invariants[]`: terms, `total` at genesis,
`basis`).

The sums are exact for any binding. The derivation can miss an invariant
that holds only because two names are equal under a guard; it cannot name a
false sum. A count assumes the guards make each set and each clear change
presence, which the arcs do not say: ERC-4907's
`count(tokenApprovals) - count(users) == 0` was derived and refuted by the
first state that breaks it, and is recorded in
`trace_bounds.invariants_refuted`, not shipped. The generator checks every
derived invariant against every explored state (2,628 state and invariant
pairs); a failing sum stops it. Each backend asserts the shipped ones after
every step.

Not derived: invariants that hold because a guard ties two names (ERC-4626's
share price), and any that are not linear (a product). Those need a proof
or a hand-written property; the field is open for them.

## The rules kept

- One `conformance.json`, sha256 pinned in pflow-cel, the Runtime test and
  pflow-solidity, byte-identical in go-pflow's `cel/testdata`.
- Values stay within int64. The zero-address caller is the `zero_caller`
  not-a-call class (Solana cannot sign for it).
- View bindings come from `standards::reference`, never drawn.
- `Outcome::same` compares the failing clause, not only the kind.
- Harnesses ship in the repo of their generator: pflow-solidity here,
  pflow-solana and pflow-cosmwasm in theirs.

## Mutation testing on top

A suite that has never failed has shown nothing. Each backend keeps its
mutants (a guard off by one, a dropped clause, a wrong arc value, a wrong
error, a missing event, hook order) and v6 adds ones that only a carried
state shows: `erc20-transfer-self-credit` (a stale read in a self-transfer),
`erc20-mint-supply-unchecked` (a total past int64 after a mint to someone
else), `erc20-transferFrom-owner-spends-free`.
`cargo run --release -p pflow-solidity --example mutants` runs each mutant
against all of the contract's tests, the v6 traces alone, and everything
but the traces, and prints which killed it.

## Regenerating

```sh
make cel-vectors      # the generator, then the sha256
# update the pin in pflow-cel/tests/conformance.rs, pflow-tokenmodel/tests/
# conformance_runtime.rs and pflow-solidity's vectors.rs, then:
make contract-manifests
```

then copy the file to go-pflow's `cel/testdata/` and move the pins in the
backends (Cargo rev and Bazel `git_override` together). The generator takes
about three minutes.
