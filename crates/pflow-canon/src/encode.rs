//! The canonical form, written as canonical JSON text, and its CID.
//!
//! Canonical JSON text is pflow-xyz `docs/model-identity.md`'s: object keys
//! sorted by code point, no whitespace, strings escaped only for `"`, `\`
//! and controls below 0x20 (`\b \f \n \r \t`, else `\u00xx`). Numbers are
//! written as the shortest decimal that reads back as the same double, with
//! no exponent (Rust's `{}` for `f64`, Go's `strconv.FormatFloat(x, 'f',
//! -1, 64)`), so an integral value is written as an integer.

use crate::net::{Node, ShapeNet};
use crate::search::{canonical_order, SearchStats};
use crate::SHAPE_VERSION;

/// A JSON string literal, escaped as canonical JSON text escapes it.
pub fn canonical_json_string(s: &str) -> String {
    json_string(s)
}

pub(crate) fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn num(x: f64) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    format!("{x}")
}

pub(crate) fn num_vec(v: &[f64]) -> String {
    let parts: Vec<String> = v.iter().map(|&x| num(x)).collect();
    format!("[{}]", parts.join(","))
}

/// Element-wise numeric order, a proper prefix first.
pub(crate) fn cmp_vec(a: &[f64], b: &[f64]) -> std::cmp::Ordering {
    for (x, y) in a.iter().zip(b) {
        match x.partial_cmp(y).expect("finite") {
            std::cmp::Ordering::Equal => {}
            o => return o,
        }
    }
    a.len().cmp(&b.len())
}

const MULTICODEC_DAG_JSON: [u8; 2] = [0xa9, 0x02]; // varint(0x0129)
const MULTIHASH_SHA2_256: u8 = 0x12;

/// The CIDv1 of `bytes`: dag-json codec, sha2-256 multihash, base58btc with
/// the `z` multibase prefix — the encoding of the document `cid`.
pub fn cid_of(bytes: &[u8]) -> String {
    let hash = crate::sha256::sha256(bytes);
    let mut raw = vec![0x01];
    raw.extend_from_slice(&MULTICODEC_DAG_JSON);
    raw.push(MULTIHASH_SHA2_256);
    raw.push(hash.len() as u8);
    raw.extend_from_slice(&hash);
    format!("z{}", base58(&raw))
}

fn base58(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits: Vec<u8> = Vec::new(); // base 58, least significant first
    for &b in bytes {
        let mut carry = b as u32;
        for d in digits.iter_mut() {
            carry += (*d as u32) << 8;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let zeros = bytes.iter().take_while(|&&b| b == 0).count();
    let mut s = String::with_capacity(zeros + digits.len());
    for _ in 0..zeros {
        s.push('1');
    }
    for &d in digits.iter().rev() {
        s.push(ALPHABET[d as usize] as char);
    }
    s
}

impl ShapeNet {
    /// The canonical ordering: positions of places (`0..P`), then
    /// transitions, then role vertices, as vertex numbers of
    /// [`crate::graph::Graph::of`] (places `0..P`, transitions `P..P+T`).
    pub fn canonical_order(&self) -> Vec<u32> {
        self.canonical_order_with_stats().0
    }

    /// [`ShapeNet::canonical_order`] with the search's statistics.
    pub fn canonical_order_with_stats(&self) -> (Vec<u32>, SearchStats) {
        canonical_order(&crate::graph::Graph::of(self))
    }

    /// The canonical JSON text of the shape under `order` (a canonical
    /// ordering from [`ShapeNet::canonical_order`]).
    ///
    /// ```text
    /// {"arcs":[[s,t,inhibit,[w…]],…],"guardRefs":[[t,k,p],…],
    ///  "places":[[[initial…],[capacity…]],…],"roles":[[t,…],…],
    ///  "transitions":[guard|null,…],"v":1}
    /// ```
    ///
    /// Nodes are named by canonical index: `i < P` is `places[i]`, `P + j`
    /// is `transitions[j]`. An arc is source, target, `inhibit` (0 or 1) and
    /// its weight; `arcs` is sorted by (source, target, inhibit, weight), the
    /// weight element-wise with a proper prefix first, and keeps parallel
    /// arcs. `guardRefs` (`transitions[t - P]`'s guard names place `p` as
    /// `${k}`) is sorted; `roles` lists each role class's transitions,
    /// ascending, classes sorted.
    pub fn canonical_json(&self, order: &[u32]) -> String {
        let np = self.places.len();
        let nt = self.transitions.len();
        // pos[v]: the canonical index of vertex v (places then transitions).
        let mut pos = vec![0usize; np + nt];
        for (i, &v) in order.iter().enumerate() {
            let v = v as usize;
            if v < np + nt {
                assert_eq!(v < np, i < np, "places come first in a canonical ordering");
                pos[v] = i;
            }
        }
        let node = |x: Node| match x {
            Node::Place(p) => pos[p],
            Node::Transition(t) => pos[np + t],
        };

        let mut places = vec![String::new(); np];
        for (p, pl) in self.places.iter().enumerate() {
            places[pos[p]] = format!("[{},{}]", num_vec(&pl.initial), num_vec(&pl.capacity));
        }
        let mut transitions = vec![String::new(); nt];
        for (t, tr) in self.transitions.iter().enumerate() {
            transitions[pos[np + t] - np] = tr
                .guard
                .as_deref()
                .map(json_string)
                .unwrap_or_else(|| "null".into());
        }

        let mut arcs: Vec<(usize, usize, u8, &[f64])> = self
            .arcs
            .iter()
            .map(|a| {
                (
                    node(a.source),
                    node(a.target),
                    a.inhibit as u8,
                    &a.weight[..],
                )
            })
            .collect();
        arcs.sort_by(|a, b| {
            (a.0, a.1, a.2)
                .cmp(&(b.0, b.1, b.2))
                .then_with(|| cmp_vec(a.3, b.3))
        });
        let arcs: Vec<String> = arcs
            .iter()
            .map(|a| format!("[{},{},{},{}]", a.0, a.1, a.2, num_vec(a.3)))
            .collect();

        let mut refs: Vec<(usize, usize, usize)> = self
            .guard_refs
            .iter()
            .map(|&(t, k, p)| (pos[np + t], k, pos[p]))
            .collect();
        refs.sort_unstable();
        let refs: Vec<String> = refs
            .iter()
            .map(|r| format!("[{},{},{}]", r.0, r.1, r.2))
            .collect();

        let mut classes: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for (t, tr) in self.transitions.iter().enumerate() {
            classes.entry(tr.role).or_default().push(pos[np + t]);
        }
        let mut roles: Vec<Vec<usize>> = classes.into_values().collect();
        for c in roles.iter_mut() {
            c.sort_unstable();
        }
        roles.sort();
        let roles: Vec<String> = roles
            .iter()
            .map(|c| {
                format!(
                    "[{}]",
                    c.iter()
                        .map(|t| t.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                )
            })
            .collect();

        format!(
            "{{\"arcs\":[{}],\"guardRefs\":[{}],\"places\":[{}],\"roles\":[{}],\"transitions\":[{}],\"v\":{}}}",
            arcs.join(","),
            refs.join(","),
            places.join(","),
            roles.join(","),
            transitions.join(","),
            SHAPE_VERSION
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base58_matches_known_values() {
        assert_eq!(base58(&[0, 0, 1]), "112");
        assert_eq!(base58(b"hello world"), "StV1DL6CwTryKyV");
    }

    #[test]
    fn numbers_are_shortest_decimal_without_exponent() {
        assert_eq!(num(2.0), "2");
        assert_eq!(num(-0.0), "0");
        assert_eq!(num(0.25), "0.25");
        assert_eq!(num(1e-7), "0.0000001");
        assert_eq!(num(1e21), "1000000000000000000000");
    }

    #[test]
    fn strings_escape_only_what_canonical_json_escapes() {
        assert_eq!(
            json_string("a\"b\\c\n\u{1}<>&\u{2028}"),
            "\"a\\\"b\\\\c\\n\\u0001<>&\u{2028}\""
        );
    }
}
