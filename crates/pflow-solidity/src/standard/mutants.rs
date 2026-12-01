//! Mutants of the standard emitter's output: each is one small fault an
//! emitter bug would make (a guard off by one, a dropped clause, an output
//! arc moving the wrong value, the wrong error, a missing event), applied to
//! one generated contract. Each must be killed: the Foundry tests over that
//! contract (its conformance vectors and, where there is one, its
//! OpenZeppelin differential) must fail with the mutant in place.
//!
//! `cargo run --release -p pflow-solidity --example mutants -- <dir>`
//! (`make mutants-solidity`) writes the standards project, applies each
//! mutant in turn, runs `forge test --match-path 'test/<Name>.*'`, restores
//! the source, and fails if any mutant survives. CI's `solidity` job runs it.

/// One mutant: in `<contract>.sol`, inside `function <function>(`, replace
/// `from` (which must occur there exactly once) with `to`.
#[derive(Debug, Clone, Copy)]
pub struct Mutant {
    pub id: &'static str,
    /// `guard-off-by-one`, `dropped-clause`, `output-arc-value`,
    /// `wrong-error`, `missing-event`, `hook-order` (a failure after the
    /// receiver's clause named before the hook has answered) or `trace-state`
    /// (a fault only a state some earlier steps built shows).
    pub category: &'static str,
    pub contract: &'static str,
    pub function: &'static str,
    pub from: &'static str,
    pub to: &'static str,
}

const fn m(
    id: &'static str,
    category: &'static str,
    contract: &'static str,
    function: &'static str,
    from: &'static str,
    to: &'static str,
) -> Mutant {
    Mutant {
        id,
        category,
        contract,
        function,
        from,
        to,
    }
}

/// The mutant set.
pub const MUTANTS: &[Mutant] = &[
    m("erc20-transfer-balance-plus-one", "guard-off-by-one", "ERC20", "_pflow_transfer",
      "balances[caller] >= value)", "balances[caller] >= value + 1)"),
    m("erc1155-transfer-balance-strict", "guard-off-by-one", "ERC1155", "_pflow_safeTransferFrom",
      "balances[id][from] >= value)", "balances[id][from] > value)"),
    m("erc20-transferFrom-no-receiver-check", "dropped-clause", "ERC20", "_pflow_transferFrom",
      "        if (!(to != address(0))) revert ERC20InvalidReceiver(to);\n", ""),
    m("erc721-transferFrom-no-owner-check", "dropped-clause", "ERC721", "_pflow_transferFrom",
      "        if (!(owners[tokenId] == from)) revert ERC721IncorrectOwner(from, tokenId, owners[tokenId]);\n", ""),
    m("erc20-transfer-credit-plus-one", "output-arc-value", "ERC20", "_pflow_transfer",
      "balances[to] = _pflowInc(balances[to], value);", "balances[to] = _pflowInc(balances[to], value + 1);"),
    m("erc721-safeMint-owner-is-caller", "output-arc-value", "ERC721", "_pflow_safeMint",
      "owners[tokenId] = to;", "owners[tokenId] = caller;"),
    m("erc20-approve-generic-error", "wrong-error", "ERC20", "_pflow_approve",
      "revert ERC20InvalidSpender(spender);", "revert PflowGuardFalse(1);"),
    m("erc721-approve-generic-error", "wrong-error", "ERC721", "_pflow_approve",
      "revert ERC721NonexistentToken(tokenId);", "revert PflowGuardFalse(1);"),
    m("erc20-approve-no-event", "missing-event", "ERC20", "_pflow_approve",
      "        emit Approval(caller, spender, value);\n", ""),
    m("erc721-safeMint-no-event", "missing-event", "ERC721", "_pflow_safeMint",
      "        emit Transfer(address(0), to, tokenId);\n", ""),
    m("erc1155-burn-no-event", "missing-event", "ERC1155", "_pflow_burn",
      "        emit TransferSingle(caller, account, address(0), id, value);\n", ""),
    m("erc4907-late-clause-before-hook", "hook-order", "ERC4907", "_pflow_safeTransferFrom",
      "if (!(currentExpires == userExpires[tokenId])) return 6;",
      "if (!(currentExpires == userExpires[tokenId])) revert PflowGuardFalse(6);"),
    m("erc1155-batch-underflow-before-hook", "hook-order", "ERC1155", "_pflow_safeBatchTransferFrom",
      "            if (values[i] > balances[ids[i]][from]) return type(uint256).max;\n", ""),
    // Faults only a state reached by earlier steps shows (conformance v6):
    // an account against itself, a total at the edge of int64 and a mint
    // to someone else, an allowance the owner spends as its own.
    m("erc20-transfer-self-credit", "trace-state", "ERC20", "_pflow_transfer",
      "balances[caller] = _pflowDec(balances[caller], value);\n        balances[to] = _pflowInc(balances[to], value);",
      "uint256 pflowPre = balances[to];\n        balances[caller] = _pflowDec(balances[caller], value);\n        balances[to] = _pflowInc(pflowPre, value);"),
    m("erc20-mint-supply-unchecked", "trace-state", "ERC20", "_pflow_mint",
      "totalSupply = _pflowInc(totalSupply, amount);", "totalSupply = totalSupply + amount;"),
    m("erc20-transferFrom-owner-spends-free", "trace-state", "ERC20", "_pflow_transferFrom",
      "allowances[from][caller] = _pflowDec(allowances[from][caller], value);",
      "if (from != caller) allowances[from][caller] = _pflowDec(allowances[from][caller], value);"),
];

/// `source` with the mutant applied, or why it cannot be: the function is
/// missing, or `from` does not occur in its body exactly once.
pub fn apply(source: &str, m: &Mutant) -> Result<String, String> {
    let head = format!("function {}(", m.function);
    let start = source
        .find(&head)
        .ok_or_else(|| format!("{}: no function {} in {}.sol", m.id, m.function, m.contract))?;
    let end = source[start..]
        .find("\n    }\n")
        .map(|e| start + e + 1)
        .ok_or_else(|| format!("{}: {} has no end", m.id, m.function))?;
    let body = &source[start..end];
    match body.matches(m.from).count() {
        1 => Ok(format!(
            "{}{}{}",
            &source[..start],
            body.replacen(m.from, m.to, 1),
            &source[end..]
        )),
        n => Err(format!(
            "{}: {:?} occurs {n} times in {}, not once",
            m.id, m.from, m.function
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mutant applies to today's emitted contract: a renamed function
    /// or a changed line fails here, not silently in CI's forge run.
    #[test]
    fn every_mutant_applies() {
        let all = super::super::emit_all();
        for m in MUTANTS {
            let (_, c) = all
                .iter()
                .find(|(s, _)| s.name() == m.contract)
                .unwrap_or_else(|| panic!("{}: no standard {}", m.id, m.contract));
            let src = &c.as_ref().unwrap().source;
            let out = apply(src, m).unwrap();
            assert_ne!(&out, src, "{}", m.id);
        }
        for cat in [
            "guard-off-by-one",
            "dropped-clause",
            "output-arc-value",
            "wrong-error",
            "missing-event",
            "hook-order",
            "trace-state",
        ] {
            assert!(MUTANTS.iter().any(|m| m.category == cat), "{cat}");
        }
    }
}
