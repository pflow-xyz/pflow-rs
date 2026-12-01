# pflow-solidity

Solidity smart contracts from pflow token-model schemas: a Petri net goes
in, and a contract comes out together with the Foundry tests that check
the contract behaves like the net.

```rust
let schema = pflow_tokenmodel::erc::bitwrap::erc020("MyToken");
let sol = pflow_solidity::generate(&schema)?;             // with test helpers
let prod = pflow_solidity::generate_production(&schema)?;  // without
```

- `codegen` is a port of go-pflow's `codegen/solidity`, kept in step with
  bitwrap-io's production copy. It is byte-identical to bitwrap-io on its
  ERC-20, ERC-1155 and ERC-4626 templates, and every other line difference
  is recorded and explained.
- `guardgen` turns a guard AST into `require` statements. The AST is
  `pflow_tokenmodel::guard`.
- `harness` contains a reference interpreter of the net (`Machine`) and a
  Foundry test generator. For every transition, firing it in the net and
  calling the contract must leave the same storage, emit the same event and
  reject the same input.

Validate every ERC example (it needs Foundry):

```sh
make verify    # from the workspace root
```

The parity record, the deliberate differences from Go, the harness's
results and what is not ported are in
[docs/solidity.md](../../docs/solidity.md).

MIT. Ported from go-pflow (MIT, pflow.xyz) and bitwrap-io (MIT, Stackdump.com LLC).
