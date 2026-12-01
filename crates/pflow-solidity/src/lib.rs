//! Solidity smart contracts from pflow token-model schemas.
//!
//! A [`pflow_tokenmodel::Schema`] is a Petri net whose places hold
//! contract state (scalars and mappings) and whose transitions are the
//! contract's external functions. [`generate`] compiles one to a Solidity
//! contract: state variables, one function per transition (guards as
//! `require`s, arcs as storage updates), one event per transition, access
//! control and view helpers. It is a Rust port of go-pflow's
//! `codegen/solidity`, kept in step with bitwrap-io's production copy; see
//! `docs/solidity.md` for the parity record and the deliberate differences.
//!
//! [`harness`] is how the generated code is validated: a reference
//! interpreter of the net ([`harness::Machine`]) and a generator of Foundry
//! tests that, for every transition, fire it in the net and call the
//! contract, then require the same storage, the same rejections and the
//! same events. `make verify` runs those tests over every
//! [`pflow_tokenmodel::erc`] example.
//!
//! ```
//! use pflow_tokenmodel::erc;
//! let sol = pflow_solidity::generate(&erc::bitwrap::erc020("MyToken")).unwrap();
//! assert!(sol.contains("contract MyToken {"));
//! assert!(sol.contains(r#"require(balances[from] >= amount, "insufficient balance");"#));
//! ```

pub mod codegen;
pub mod guardgen;
pub mod harness;
pub mod standard;

pub use codegen::{
    abi, generate, generate_production, generate_with, CodegenError, FunctionAbi, Options,
};
pub use guardgen::{GuardError, GuardTranslator};
