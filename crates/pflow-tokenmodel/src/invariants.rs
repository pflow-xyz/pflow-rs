//! P-invariants of a token model, derived from its arcs.
//!
//! A P-invariant is a weighting `w` of the numeric places such that every
//! transition leaves `sum_p w_p * total(p)` unchanged, where `total(p)` is a
//! token place's count or the sum of every leaf of a numeric data place (the
//! sum of all balances, of every allowance, and so on). ERC-20's
//! `totalSupply = sum(balances)` is one: `mint` and `burn` move both by the
//! same amount, `transfer` moves tokens between two entries of `balances`.
//!
//! The derivation reads the incidence structure and nothing else. For each
//! transition it sums, per place, the signed values its arcs add and take
//! away (the arc's value name or literal, a batch arc's `sum(values)`),
//! keeping each distinct value name as its own symbol: a transition's
//! effect on a place is `c * amount + d * shares + ...`, and an invariant
//! must zero every coefficient of every transition. The invariants are the
//! integer null space of that matrix. Treating names as independent symbols
//! makes the result sound for any values a binding takes; it can miss an
//! invariant that holds only because two names are equal under a guard
//! (`assets == shares * ...`), never claim a false one.
//!
//! Places that are not numeric (addresses, flags, structs) take no part. A
//! refused firing changes nothing, so refusals need no row.
//!
//! The generator also checks every derived invariant against every state it
//! reaches ([`holds`]), and the conformance file carries them so a backend
//! asserts each one after each step on its own storage, independently of the
//! marking the step expects.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::firing::{self, value, Bindings, Marking};
use crate::schema::{ArcType, Schema};

/// One weighted place of an invariant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    pub place: String,
    pub weight: i64,
    /// `true`: the number of entries the place holds (an address-valued map
    /// such as ERC-721's `owners`, a register: set by an output arc, cleared
    /// by an input arc). `false`: the sum of its numeric leaves.
    pub count: bool,
}

/// `sum(weight * total(place)) == total` in every reachable marking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invariant {
    /// A stable name: the places joined by `+`/`-` (`balances-totalSupply`).
    pub id: String,
    pub terms: Vec<Term>,
    /// The sum over the genesis marking, which is what it stays.
    pub total: i128,
}

impl Invariant {
    /// Readable: `1*balances - 1*totalSupply == 0`.
    pub fn display(&self) -> String {
        let mut s = String::new();
        for (i, t) in self.terms.iter().enumerate() {
            let (sign, mag) = if t.weight < 0 { ("-", -t.weight) } else { ("+", t.weight) };
            if i == 0 {
                if sign == "-" {
                    s.push('-');
                }
            } else {
                s.push_str(&format!(" {sign} "));
            }
            if mag != 1 {
                s.push_str(&format!("{mag}*"));
            }
            s.push_str(&format!("{}({})", if t.count { "count" } else { "sum" }, t.place));
        }
        format!("{s} == {}", self.total)
    }
}

/// The sum of every numeric leaf of `v`.
pub fn leaf_sum(v: &Value) -> i128 {
    match v {
        Value::Number(n) => n.as_i64().map(i128::from).unwrap_or(0),
        Value::Object(m) => m.values().map(leaf_sum).sum(),
        _ => 0,
    }
}

/// The number of entries `v` holds that are not the zero address.
pub fn leaf_count(v: &Value) -> i128 {
    match v {
        Value::Object(m) => m.values().map(leaf_count).sum(),
        Value::String(s) => i128::from(s != value::ZERO_ADDRESS),
        Value::Null => 0,
        _ => 1,
    }
}

/// `total(place)` in `m`: zero for a place the marking omits.
pub fn total(m: &Marking, place: &str, count: bool) -> i128 {
    m.get(place).map(|v| if count { leaf_count(v) } else { leaf_sum(v) }).unwrap_or(0)
}

/// `sum(weight * total(place))` of `inv` over `m`.
pub fn eval(inv: &Invariant, m: &Marking) -> i128 {
    inv.terms
        .iter()
        .map(|t| i128::from(t.weight) * total(m, &t.place, t.count))
        .sum()
}

/// Whether `inv` holds in `m`.
pub fn holds(inv: &Invariant, m: &Marking) -> bool {
    eval(inv, m) == inv.total
}

/// How a place is totalled: `Some(false)` by the sum of its numeric
/// leaves, `Some(true)` by the number of entries of an address-valued map,
/// `None` if it takes no part (flags, structs, ...).
fn aggregate_of(s: &Schema, st: &crate::schema::State) -> Option<bool> {
    if st.is_token() {
        return Some(false);
    }
    let t = value::state_type(st);
    match value::class_of(s, t.leaf()) {
        c if c.is_numeric() => Some(false),
        value::LeafClass::Address if t.is_map() => Some(true),
        _ => None,
    }
}

/// Per (transition, value symbol), the signed coefficient on each numeric
/// place.
fn rows(s: &Schema, places: &[String]) -> Vec<BTreeMap<usize, i64>> {
    let index: BTreeMap<&str, usize> = places.iter().enumerate().map(|(i, p)| (p.as_str(), i)).collect();
    let mut out = Vec::new();
    for a in &s.actions {
        let mut by_symbol: BTreeMap<String, BTreeMap<usize, i64>> = BTreeMap::new();
        for arc in &s.arcs {
            let (place_id, sign) = if arc.target == a.id {
                (&arc.source, -1)
            } else if arc.source == a.id {
                (&arc.target, 1)
            } else {
                continue;
            };
            let Some(&col) = index.get(place_id.as_str()) else { continue };
            let st = s.state_by_id(place_id).unwrap();
            if arc.is_read_only() || arc.typ == ArcType::Inhibitor {
                continue;
            }
            let (symbol, coeff) = if st.is_token() {
                ("#1".to_string(), arc.effective_weight())
            } else if aggregate_of(s, st) == Some(true) {
                // An entry set or cleared: one more or one fewer.
                ("#1".to_string(), 1)
            } else {
                let name = firing::arc_value_name(s, arc, &Bindings::new());
                match firing::arc_literal(name).and_then(|v| v.as_i64()) {
                    Some(n) => ("#1".to_string(), n),
                    None if arc.batch => (format!("sum({name})"), 1),
                    None => (name.to_string(), 1),
                }
            };
            *by_symbol.entry(symbol).or_default().entry(col).or_default() += sign * coeff;
        }
        out.extend(by_symbol.into_values());
    }
    out
}

// ---- exact rational null space ------------------------------------------

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Q {
    n: i128,
    d: i128,
}

impl Q {
    fn new(n: i128, d: i128) -> Q {
        let g = gcd(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Q { n: s * n / g, d: s * d / g }
    }
    fn int(n: i128) -> Q {
        Q { n, d: 1 }
    }
    fn zero(self) -> bool {
        self.n == 0
    }
    fn sub(self, o: Q) -> Q {
        Q::new(self.n * o.d - o.n * self.d, self.d * o.d)
    }
    fn mul(self, o: Q) -> Q {
        Q::new(self.n * o.n, self.d * o.d)
    }
    fn div(self, o: Q) -> Q {
        Q::new(self.n * o.d, self.d * o.n)
    }
}

/// A basis of `{x : M x = 0}`, each vector scaled to coprime integers whose
/// first non-zero entry is positive.
fn null_space(m: &[BTreeMap<usize, i64>], cols: usize) -> Vec<Vec<i64>> {
    let mut a: Vec<Vec<Q>> = m
        .iter()
        .map(|r| (0..cols).map(|c| Q::int(i128::from(r.get(&c).copied().unwrap_or(0)))).collect())
        .collect();
    let mut pivots: Vec<usize> = Vec::new();
    let mut row = 0;
    for col in 0..cols {
        let Some(p) = (row..a.len()).find(|&r| !a[r][col].zero()) else { continue };
        a.swap(row, p);
        let pv = a[row][col];
        for x in a[row].iter_mut() {
            *x = x.div(pv);
        }
        for r in 0..a.len() {
            if r != row && !a[r][col].zero() {
                let f = a[r][col];
                for c in 0..cols {
                    let sub = a[row][c].mul(f);
                    a[r][c] = a[r][c].sub(sub);
                }
            }
        }
        pivots.push(col);
        row += 1;
    }
    let mut out = Vec::new();
    for free in (0..cols).filter(|c| !pivots.contains(c)) {
        let mut v = vec![Q::int(0); cols];
        v[free] = Q::int(1);
        for (r, &pc) in pivots.iter().enumerate() {
            v[pc] = Q::new(-a[r][free].n, a[r][free].d);
        }
        let l = v.iter().fold(1i128, |l, q| l / gcd(l, q.d) * q.d);
        let mut w: Vec<i128> = v.iter().map(|q| q.n * (l / q.d)).collect();
        let g = w.iter().fold(0, |g, x| gcd(g, *x)).max(1);
        w.iter_mut().for_each(|x| *x /= g);
        if w.iter().find(|x| **x != 0).is_some_and(|x| *x < 0) {
            w.iter_mut().for_each(|x| *x = -*x);
        }
        out.push(w.into_iter().map(|x| x as i64).collect());
    }
    out
}

/// The P-invariants of `s`, evaluated at `genesis` (the marking the schema
/// instantiates to). A place that no arc touches is left out: it is
/// constant, not an invariant of the net's behavior.
pub fn derive(s: &Schema, genesis: &Marking) -> Vec<Invariant> {
    // A place only a read or inhibitor arc touches never changes.
    let moved = |id: &str| {
        s.arcs
            .iter()
            .any(|a| (a.source == id || a.target == id) && !a.is_read_only() && a.typ != ArcType::Inhibitor)
    };
    let places: Vec<String> = s
        .states
        .iter()
        .filter(|st| aggregate_of(s, st).is_some() && moved(&st.id))
        .map(|st| st.id.clone())
        .collect();
    let m = rows(s, &places);
    let mut out: Vec<Invariant> = null_space(&m, places.len())
        .into_iter()
        .map(|w| {
            let terms: Vec<Term> = places
                .iter()
                .zip(&w)
                .filter(|(_, w)| **w != 0)
                .map(|(p, w)| Term {
                    place: p.clone(),
                    weight: *w,
                    count: aggregate_of(s, s.state_by_id(p).unwrap()) == Some(true),
                })
                .collect();
            let mut inv = Invariant { id: String::new(), terms, total: 0 };
            inv.id = inv
                .terms
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let sign = if t.weight < 0 { "-" } else if i == 0 { "" } else { "+" };
                    format!("{sign}{}{}", if t.count { "count:" } else { "" }, t.place)
                })
                .collect::<Vec<_>>()
                .join("");
            inv.total = eval(&inv, genesis);
            inv
        })
        .filter(|i| !i.terms.is_empty())
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn erc20_supply_is_the_sum_of_balances() {
        let s = crate::standards::get("pflow/ERC20").unwrap();
        let schema = s.schema.instantiate(&crate::standards::walk::genesis_args()).unwrap();
        let g: Marking = schema.states.iter().filter_map(|x| x.initial.clone().map(|v| (x.id.clone(), v))).collect();
        let inv = derive(&schema, &firing::canonical(&schema, &g));
        let supply = inv
            .iter()
            .find(|i| i.terms.iter().any(|t| t.place == "balances") && i.terms.iter().any(|t| t.place == "totalSupply"))
            .unwrap_or_else(|| panic!("no supply invariant in {inv:?}"));
        assert_eq!(supply.terms.len(), 2, "{supply:?}");
        assert_eq!(supply.terms[0].weight, -supply.terms[1].weight);
        assert_eq!(supply.total, 0);
        let m: Marking = serde_json::from_value(json!({"balances": {"0xa": 3, "0xb": 4}, "totalSupply": 7})).unwrap();
        assert!(holds(supply, &m));
        let m: Marking = serde_json::from_value(json!({"balances": {"0xa": 3}, "totalSupply": 7})).unwrap();
        assert!(!holds(supply, &m));
    }

    #[test]
    fn null_space_of_a_cycle() {
        // p1 -> t -> p2 (weights 1 and 2): w1*(-1) + w2*2 = 0 -> (2, 1).
        let rows = vec![BTreeMap::from([(0, -1), (1, 2)])];
        assert_eq!(null_space(&rows, 2), vec![vec![2, 1]]);
    }
}
