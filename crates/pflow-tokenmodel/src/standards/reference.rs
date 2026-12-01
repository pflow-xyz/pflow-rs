//! Reference implementations of the canonical standards' `view` bindings:
//! what a contract computes from its own state and hands the net. A
//! validator is handed the value and cannot recompute it; these are for
//! clients that build transactions (the seeded walks, and so pflow-cel's
//! conformance vectors) and for tests, so a vector's `view` binding is the
//! value a contract computes from the vector's marking.
//!
//! Integers are `int64`, as everywhere in the nets: a result that leaves
//! `int64` is `None`.
//!
//! - `maxWithdraw(owner)`, EIP-4626 with OpenZeppelin's ERC4626 (decimals
//!   offset 0): `_convertToAssets(balanceOf(owner), Floor)`, which is
//!   `balances[owner] * (totalAssets + 1) / (totalSupply + 1)`;
//! - `maxRedeem(owner)`: `balanceOf(owner)`;
//! - `vestedPayout(tokenId)`, EIP-5725 at block time `now`, over
//!   `schedules[tokenId]`: `revokedAt != 0 ? total : now < start ? 0 :
//!   now >= end ? total : total * (now - start) / (end - start)`.

use serde_json::Value;

use crate::firing::{arc_value_name, value::state_type, Bindings, Marking};
use crate::schema::{Action, BindingSource, Schema};

fn int(v: Option<&Value>) -> i128 {
    v.and_then(Value::as_i64).unwrap_or(0) as i128
}

fn fit(x: i128) -> Option<i64> {
    i64::try_from(x).ok()
}

fn key_of(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// EIP-4626 `maxWithdraw` (OZ, decimals offset 0).
pub fn max_withdraw(balance: i64, total_assets: i64, total_supply: i64) -> Option<i64> {
    let (b, a, s) = (balance as i128, total_assets as i128, total_supply as i128);
    fit(b * (a + 1) / (s + 1))
}

/// EIP-4626 `maxRedeem`: the owner's shares.
pub fn max_redeem(balance: i64) -> Option<i64> {
    Some(balance)
}

/// EIP-5725 `vestedPayout` over a `VestingSchedule` value at time `now`.
pub fn vested_payout(schedule: Option<&Value>, now: i64) -> Option<i64> {
    let f = |n: &str| int(schedule.and_then(|s| s.get(n)));
    let (total, start, end, revoked) = (f("total"), f("start"), f("end"), f("revokedAt"));
    let t = now as i128;
    fit(if revoked != 0 {
        total
    } else if t < start {
        0
    } else if t >= end || end <= start {
        total
    } else {
        total * (t - start) / (end - start)
    })
}

/// The view function a `view` binding's `call` names, and its argument
/// names (`maxWithdraw(shareOwner)`).
pub fn view_call(call: &str) -> Option<(String, Vec<String>)> {
    let head = call.split('=').next().unwrap_or(call).trim();
    let (f, rest) = head.split_once('(')?;
    let args = rest.split(')').next().unwrap_or("");
    Some((
        f.trim().to_string(),
        args.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    ))
}

/// The place an input arc of `action` with these keys and value reads.
fn input_place<'a>(s: &'a Schema, a: &Action, keys: &[&str], value: &str) -> Option<&'a str> {
    s.arcs
        .iter()
        .find(|arc| {
            arc.target == a.id
                && arc.keys.iter().map(String::as_str).eq(keys.iter().copied())
                && arc_value_name(s, arc, &Bindings::new()) == value
        })
        .map(|arc| arc.source.as_str())
}

/// The vesting schedules place `action` reads: a place of structs with a
/// `revokedAt` field that the guard indexes.
fn schedules_place<'a>(s: &'a Schema, a: &Action) -> Option<&'a str> {
    s.states
        .iter()
        .find(|st| {
            let leaf = state_type(st).leaf().to_string();
            s.struct_type(&leaf)
                .is_some_and(|t| t.fields.iter().any(|f| f.name == "revokedAt"))
                && a.guard.contains(&format!("{}[", st.id))
        })
        .map(|st| st.id.as_str())
}

/// The value a contract computes for the declared `view` binding `name` of
/// `action`, over `m` and the transaction's other bindings; `now` is the
/// block time when the action has no clock binding of its own. `None` when
/// the binding is not a view this module knows, or the result leaves
/// `int64`.
pub fn view_binding(
    s: &Schema,
    action: &str,
    name: &str,
    m: &Marking,
    b: &Bindings,
    now: i64,
) -> Option<i64> {
    let a = s.action_by_id(action)?;
    let d = a
        .bindings
        .iter()
        .find(|d| d.name == name && d.source == BindingSource::View)?;
    let (func, args) = view_call(&d.call)?;
    let get = |place: &str, key: Option<String>| -> i64 {
        let v = m.get(place);
        match key {
            Some(k) => v.and_then(|v| v.get(&k)).and_then(Value::as_i64).unwrap_or(0),
            None => v.and_then(Value::as_i64).unwrap_or(0),
        }
    };
    match func.as_str() {
        "maxWithdraw" | "maxRedeem" => {
            let owner = args.first()?;
            let bal = input_place(s, a, &[owner.as_str()], "shares")?;
            let bal = get(bal, key_of(b.get(owner)));
            if func == "maxRedeem" {
                return max_redeem(bal);
            }
            let sup = get(input_place(s, a, &[], "shares")?, None);
            let ta = get(input_place(s, a, &[], "assets")?, None);
            max_withdraw(bal, ta, sup)
        }
        "vestedPayout" => {
            let id = args.first()?;
            let place = schedules_place(s, a)?;
            let sc = m.get(place).and_then(|v| v.get(key_of(b.get(id))?));
            let clock = a
                .bindings
                .iter()
                .find(|d| d.source == BindingSource::Clock)
                .and_then(|d| b.get(&d.name))
                .and_then(Value::as_i64)
                .unwrap_or(now);
            vested_payout(sc, clock)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formulas() {
        assert_eq!(max_withdraw(10, 3, 3), Some(10));
        assert_eq!(max_withdraw(10, 1, 4), Some(4));
        assert_eq!(max_withdraw(i64::MAX, i64::MAX, 0), None);
        let sc = json!({"total": 100, "start": 10, "end": 20});
        assert_eq!(vested_payout(Some(&sc), 5), Some(0));
        assert_eq!(vested_payout(Some(&sc), 15), Some(50));
        assert_eq!(vested_payout(Some(&sc), 20), Some(100));
        let rv = json!({"total": 40, "start": 10, "end": 20, "revokedAt": 12});
        assert_eq!(vested_payout(Some(&rv), 0), Some(40));
        assert_eq!(vested_payout(None, 7), Some(0));
    }
}
