//! The shape of a net: what `shape_cid` hashes, with every name dropped.
//!
//! A [`ShapeNet`] numbers its places and transitions `0..` in whatever order
//! they were read; that numbering is a *presentation* and carries no meaning.
//! Only the canonical labelling (`search`) fixes an order, and only the
//! canonical form (`encode`) is hashed.

use std::collections::HashMap;

use serde_json::Value;

use crate::{Error, Result};

/// A place: its initial marking and its capacity, one entry per colour.
///
/// Both vectors are normalised: a missing entry, a `null` and `0` read the
/// same (no tokens; unbounded capacity, as every pflow engine reads it), so
/// trailing zeros are dropped and `-0` is `0`. `[2, 0, 0]` and `[2]` are one
/// marking.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapePlace {
    pub initial: Vec<f64>,
    pub capacity: Vec<f64>,
}

/// A transition: the class of its role, and its guard as a template.
///
/// `role` is a class index: two transitions have the same role or they do
/// not, and the role's *name* is not part of the shape (it is a name, like a
/// place id). `guard` is the guard text with every place it names replaced by
/// `${k}`, `k` the order of first mention (see [`ShapeNet::guard_refs`]), and
/// every literal `$` doubled, so the template plus the references give back
/// the guard up to renaming places.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeTransition {
    pub role: usize,
    pub guard: Option<String>,
}

/// Which way an arc between a place and a transition runs (for
/// [`ShapeNet::add_arc`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArcDir {
    /// place → transition: an input (pre) arc.
    PlaceToTransition,
    /// transition → place: an output (post) arc.
    TransitionToPlace,
}

/// A node of the net.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Node {
    Place(usize),
    Transition(usize),
}

/// An arc. Its ends are usually a place and a transition, but Shape A does
/// not forbid an arc between two places or two transitions, and stored nets
/// have them; such an arc is shape too (no engine fires along it, but it is
/// in the document, and two documents that differ in it are different
/// drawings of different nets). Parallel arcs are kept: the arcs of a net
/// are a multiset.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeArc {
    pub source: Node,
    pub target: Node,
    /// `inhibitTransition` in Shape A.
    pub inhibit: bool,
    /// Normalised as [`ShapePlace`]'s vectors are.
    pub weight: Vec<f64>,
}

/// A net with its names dropped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShapeNet {
    pub places: Vec<ShapePlace>,
    pub transitions: Vec<ShapeTransition>,
    pub arcs: Vec<ShapeArc>,
    /// `(transition, k, place)`: the guard of `transition` names `place` as
    /// its `k`-th distinct place.
    pub guard_refs: Vec<(usize, usize, usize)>,
}

/// Drop trailing zeros and turn `-0` into `0`.
pub(crate) fn normalize(mut v: Vec<f64>) -> Vec<f64> {
    for x in v.iter_mut() {
        if *x == 0.0 {
            *x = 0.0;
        }
    }
    while v.last() == Some(&0.0) {
        v.pop();
    }
    v
}

impl ShapeNet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a place; returns its index.
    pub fn add_place(&mut self, initial: Vec<f64>, capacity: Vec<f64>) -> usize {
        self.places.push(ShapePlace {
            initial: normalize(initial),
            capacity: normalize(capacity),
        });
        self.places.len() - 1
    }

    /// Adds a transition with a role class and an optional guard template;
    /// returns its index. (A guard template given here is taken as already
    /// templated: no place names are looked for in it.)
    pub fn add_transition(&mut self, role: usize, guard: Option<String>) -> usize {
        self.transitions.push(ShapeTransition { role, guard });
        self.transitions.len() - 1
    }

    /// Adds an arc between a place and a transition.
    pub fn add_arc(
        &mut self,
        place: usize,
        transition: usize,
        dir: ArcDir,
        inhibit: bool,
        weight: Vec<f64>,
    ) {
        let (p, t) = (Node::Place(place), Node::Transition(transition));
        let (source, target) = match dir {
            ArcDir::PlaceToTransition => (p, t),
            ArcDir::TransitionToPlace => (t, p),
        };
        self.add_arc_between(source, target, inhibit, weight);
    }

    /// Adds an arc between any two nodes.
    pub fn add_arc_between(&mut self, source: Node, target: Node, inhibit: bool, weight: Vec<f64>) {
        self.arcs.push(ShapeArc {
            source,
            target,
            inhibit,
            weight: normalize(weight),
        });
    }

    /// Reads a Shape A document: the pflow.xyz editor's JSON-LD, the
    /// document `cid` seals.
    ///
    /// Read, as the engines read it (pflow-core `json.rs`, go-pflow
    /// `parser.FromJSON`): `places` and `transitions` are objects keyed by
    /// id, `arcs` an array of `{source, target, weight, inhibitTransition}`;
    /// a vector is an array (each `null` or non-number entry `0`), a bare
    /// number or decimal string (one entry), or absent/`null` (no entries);
    /// an arc's absent or `null` weight is `[1]`; a transition's absent role
    /// is `"default"`.
    ///
    /// Left out: every id, `label`, `x`, `y`, `offset`, `rate`, the `token`
    /// colour names, `@id`, `name`, `description`, `parents` and any other
    /// key. Refused: a composition or plan (`@type` `PetriNetBundle` or
    /// `SearchPlan`), an id that is both a place and a transition, an arc
    /// whose `source` or `target` names no node, and a non-string `role` or
    /// `guard` or non-boolean `inhibitTransition`.
    pub fn from_shape_a(doc: &Value) -> Result<ShapeNet> {
        let obj = doc
            .as_object()
            .ok_or_else(|| Error("a net document is a JSON object".into()))?;
        match obj.get("@type").and_then(Value::as_str) {
            Some("PetriNetBundle") => {
                return Err(Error(
                    "a composition (PetriNetBundle) has no shape: shape_cid is defined for a net"
                        .into(),
                ))
            }
            Some("SearchPlan") => {
                return Err(Error(
                    "a plan (SearchPlan) has no shape: shape_cid is defined for a net".into(),
                ))
            }
            _ => {}
        }
        let places = section(obj, "places")?;
        let transitions = section(obj, "transitions")?;

        let mut net = ShapeNet::new();
        let mut place_ix: HashMap<&str, usize> = HashMap::new();
        for (id, p) in places {
            let p = p
                .as_object()
                .ok_or_else(|| Error(format!("place {id:?} is not an object")))?;
            let ix = net.add_place(
                read_vec(p.get("initial"), &[]),
                read_vec(p.get("capacity"), &[]),
            );
            place_ix.insert(id.as_str(), ix);
        }

        let mut role_ix: HashMap<String, usize> = HashMap::new();
        let mut trans_ix: HashMap<&str, usize> = HashMap::new();
        let mut guards: Vec<(usize, String)> = Vec::new();
        for (id, t) in transitions {
            if place_ix.contains_key(id.as_str()) {
                return Err(Error(format!("{id:?} is both a place and a transition")));
            }
            let t = t
                .as_object()
                .ok_or_else(|| Error(format!("transition {id:?} is not an object")))?;
            let role = match t.get("role") {
                None | Some(Value::Null) => "default".to_string(),
                Some(Value::String(s)) => s.clone(),
                Some(_) => return Err(Error(format!("transition {id:?}: role is not a string"))),
            };
            let next = role_ix.len();
            let role = *role_ix.entry(role).or_insert(next);
            let guard = match t.get("guard") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if s.trim().is_empty() => None,
                Some(Value::String(s)) => Some(s.trim().to_string()),
                Some(_) => return Err(Error(format!("transition {id:?}: guard is not a string"))),
            };
            let ix = net.add_transition(role, None);
            if let Some(g) = guard {
                guards.push((ix, g));
            }
            trans_ix.insert(id.as_str(), ix);
        }
        for (t, text) in guards {
            let (template, refs) = guard_template(&text, &place_ix);
            net.transitions[t].guard = Some(template);
            for (k, p) in refs.into_iter().enumerate() {
                net.guard_refs.push((t, k, p));
            }
        }

        let arcs = match obj.get("arcs") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(a)) => &a[..],
            Some(_) => return Err(Error("arcs is not an array".into())),
        };
        for (i, a) in arcs.iter().enumerate() {
            let a = a
                .as_object()
                .ok_or_else(|| Error(format!("arc {i} is not an object")))?;
            let end = |k: &str| -> Result<&str> {
                a.get(k)
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error(format!("arc {i}: {k} is not a string")))
            };
            let (src, tgt) = (end("source")?, end("target")?);
            let node = |id: &str| -> Result<Node> {
                match (place_ix.get(id), trans_ix.get(id)) {
                    (Some(&p), _) => Ok(Node::Place(p)),
                    (_, Some(&t)) => Ok(Node::Transition(t)),
                    _ => Err(Error(format!(
                        "arc {i}: {id:?} is not a place or a transition"
                    ))),
                }
            };
            let (source, target) = (node(src)?, node(tgt)?);
            let inhibit = match a.get("inhibitTransition") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => {
                    return Err(Error(format!(
                        "arc {i}: inhibitTransition is not a boolean"
                    )))
                }
            };
            let weight = read_vec(a.get("weight"), &[1.0]);
            net.add_arc_between(source, target, inhibit, weight);
        }
        Ok(net)
    }
}

pub(crate) fn section<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Result<Vec<(&'a String, &'a Value)>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Object(m)) => Ok(m.iter().collect()),
        Some(_) => Err(Error(format!("{key} is not an object keyed by id"))),
    }
}

/// A per-colour vector, read as pflow-core's `FloatVec` reads it. `absent`
/// is what an absent or `null` value means.
fn read_vec(v: Option<&Value>, absent: &[f64]) -> Vec<f64> {
    match v {
        None | Some(Value::Null) => absent.to_vec(),
        Some(Value::Array(items)) => items.iter().map(|x| number(x).unwrap_or(0.0)).collect(),
        Some(x @ (Value::Number(_) | Value::String(_))) => {
            number(x).map(|f| vec![f]).unwrap_or_default()
        }
        Some(_) => Vec::new(),
    }
}

/// A finite number, from a JSON number or a decimal string
/// (`[+-]?(digits[.digits?]|.digits)([eE][+-]?digits)?`, nothing else).
pub(crate) fn number(v: &Value) -> Option<f64> {
    let f = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if is_decimal(s) => s.parse::<f64>().ok()?,
        _ => return None,
    };
    f.is_finite().then_some(f)
}

fn is_decimal(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let f = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        frac_digits = i - f;
    }
    if int_digits == 0 && frac_digits == 0 {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let e = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e {
            return false;
        }
    }
    i == b.len()
}

/// The guard's template and the places it names, in order of first mention.
///
/// An identifier is `[A-Za-z_][A-Za-z0-9_]*` outside a string literal
/// (`'…'` or `"…"`, backslash escapes); one that is a place id is written
/// `${k}`. Every other character is copied, a `$` as `$$`. String literals
/// are copied (their `$` doubled too) and never searched for place ids.
pub(crate) fn guard_template(text: &str, places: &HashMap<&str, usize>) -> (String, Vec<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut refs: Vec<usize> = Vec::new();
    let mut i = 0;
    let push = |out: &mut String, c: char| {
        if c == '$' {
            out.push_str("$$");
        } else {
            out.push(c);
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' || c == '"' {
            push(&mut out, c);
            i += 1;
            while i < chars.len() {
                let d = chars[i];
                push(&mut out, d);
                i += 1;
                if d == '\\' && i < chars.len() {
                    push(&mut out, chars[i]);
                    i += 1;
                } else if d == c {
                    break;
                }
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let s = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let ident: String = chars[s..i].iter().collect();
            match places.get(ident.as_str()) {
                Some(&p) => {
                    let k = match refs.iter().position(|&q| q == p) {
                        Some(k) => k,
                        None => {
                            refs.push(p);
                            refs.len() - 1
                        }
                    };
                    out.push_str(&format!("${{{k}}}"));
                }
                None => out.push_str(&ident),
            }
        } else {
            push(&mut out, c);
            i += 1;
        }
    }
    (out, refs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_grammar() {
        for ok in ["1", "-1", "+2.5", ".5", "5.", "1e3", "1E-3", "0.0"] {
            assert!(is_decimal(ok), "{ok}");
        }
        for bad in ["", ".", "e3", "1e", "0x10", " 1", "inf", "NaN", "1_000"] {
            assert!(!is_decimal(bad), "{bad}");
        }
    }

    #[test]
    fn guard_templates_name_places_by_first_mention() {
        let places: HashMap<&str, usize> = [("a", 0), ("b", 1)].into_iter().collect();
        let (t, refs) = guard_template("b > a && b < 3 && x == '$a' && c$", &places);
        assert_eq!(t, "${0} > ${1} && ${0} < 3 && x == '$$a' && c$$");
        assert_eq!(refs, vec![1, 0]);
    }
}
