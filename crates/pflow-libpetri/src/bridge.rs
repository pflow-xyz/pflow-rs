//! pflow.xyz net document <-> libpetri net, without loss.
//!
//! A pflow net (the editor's JSON-LD, "Shape A") says more than a libpetri net
//! does, and the other way round. The bridge splits a document in two:
//!
//! * the **structure** goes into a real libpetri [`PetriNet`] (plus the initial
//!   marking, which libpetri keeps outside the net): places, transitions, input
//!   arcs with their counts, inhibitor and read arcs, outputs;
//! * everything libpetri has no slot for goes into a [`Residue`]: the
//!   document's own keys, each element's presentation (coordinates, labels,
//!   roles, rates), the order of the arcs (an `@list` in the document, so it is
//!   part of the CID), the lexical form of each number, and, from the libpetri
//!   side, the timing and priority of each transition.
//!
//! [`to_pflow`] rebuilds the document from the libpetri net *and* the residue.
//! The residue holds no weights, markings or connectivity: those are read back
//! from the libpetri net, so a composed or edited libpetri net comes back as a
//! different pflow net, not as the one it started from. A net that was not
//! changed comes back as the same JSON value, hence the same CID and the same
//! `shape_cid` (tests/roundtrip.rs).
//!
//! What a libpetri net cannot say is **refused, naming it**, never dropped
//! (see [`Options`] for the two refusals that can be turned into a flagged
//! approximation).
//!
//! Colours: libpetri's places are typed by Rust types; pflow's colours are the
//! entries of a place's vectors. The bridge reads a coloured net the way the
//! engines do, *unfolded*: one libpetri place per (place, colour) pair, named
//! `id` for a one-colour net and `id@k` (k = colour index) otherwise.

use std::collections::{BTreeMap, BTreeSet};

use libpetri_core::arc::{inhibitor, read};
use libpetri_core::input::{exactly, one, In};
use libpetri_core::output::{and_places, out_place, Out};
use libpetri_core::petri_net::PetriNet;
use libpetri_core::place::{Place, PlaceRef};
use libpetri_core::timing::{self, Timing};
use libpetri_core::transition::Transition;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Number, Value};

/// The context of every net document.
pub const CONTEXT: &str = "https://pflow.xyz/schema";

/// A libpetri transition's timing, as the bridge stores it. Milliseconds, as in
/// libpetri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimingSpec {
    Immediate,
    Deadline { by_ms: u64 },
    Delayed { after_ms: u64 },
    Window { earliest_ms: u64, latest_ms: u64 },
    Exact { at_ms: u64 },
}

impl From<Timing> for TimingSpec {
    fn from(t: Timing) -> Self {
        match t {
            Timing::Immediate => TimingSpec::Immediate,
            Timing::Deadline { by_ms } => TimingSpec::Deadline { by_ms },
            Timing::Delayed { after_ms } => TimingSpec::Delayed { after_ms },
            Timing::Window {
                earliest_ms,
                latest_ms,
            } => TimingSpec::Window {
                earliest_ms,
                latest_ms,
            },
            Timing::Exact { at_ms } => TimingSpec::Exact { at_ms },
        }
    }
}

impl TimingSpec {
    pub fn to_timing(self) -> Timing {
        match self {
            TimingSpec::Immediate => timing::immediate(),
            TimingSpec::Deadline { by_ms } => timing::deadline(by_ms),
            TimingSpec::Delayed { after_ms } => timing::delayed(after_ms),
            TimingSpec::Window {
                earliest_ms,
                latest_ms,
            } => timing::window(earliest_ms, latest_ms),
            TimingSpec::Exact { at_ms } => timing::exact(at_ms),
        }
    }

    /// Whether the spec is one libpetri's builders accept (they panic otherwise).
    pub fn check(self) -> Result<(), String> {
        std::panic::catch_unwind(|| self.to_timing())
            .map(|_| ())
            .map_err(|_| format!("timing {self:?} is outside libpetri's bounds"))
    }
}

/// How one arc of the document maps to the libpetri net.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ArcResidue {
    pub source: String,
    pub target: String,
    pub inhibit: bool,
    /// The colours the arc touches (indices into the document's `token` list).
    pub colours: Vec<usize>,
    /// The arc object as the document had it (all keys, including `weight`).
    pub form: Map<String, Value>,
}

/// What a libpetri net has no slot for.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Residue {
    /// Every top-level key of the document except `places`, `transitions`, `arcs`.
    pub header: Map<String, Value>,
    /// Place objects as the document had them (all keys).
    pub places: BTreeMap<String, Map<String, Value>>,
    /// Transition objects as the document had them (all keys).
    pub transitions: BTreeMap<String, Map<String, Value>>,
    /// The arcs in document order.
    pub arcs: Vec<ArcResidue>,
    /// How many colours the document had (1 when it declares none).
    pub colours: usize,
    /// Timing of transitions that are not `Immediate`. libpetri has it, pflow's
    /// document has no slot for it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub timing: BTreeMap<String, TimingSpec>,
    /// Priority of transitions that are not 0. Scheduling only: it does not
    /// change which transitions are enabled.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub priority: BTreeMap<String, i32>,
    /// Capacity per libpetri place, kept (not enforced by libpetri) when
    /// [`Options::defer_capacity`] let it through: the caller then owes an encoding
    /// that the capacity is encoded as a complement place ([`crate::capacity::encode_capacity`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capacities: BTreeMap<String, usize>,
    /// Complement places added by [`crate::capacity::encode_capacity`]:
    /// complement place -> the place whose capacity it encodes. They are
    /// libpetri-side only; [`to_pflow`] leaves them (and their arcs) out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub complements: BTreeMap<String, String>,
    /// Capacities and guards, kept when [`Options::lenient`] let them through.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approximations: Vec<String>,
}

/// A pflow net held as a libpetri net plus what libpetri cannot hold.
#[derive(Clone)]
pub struct Bridged {
    pub net: PetriNet,
    /// The initial marking, per libpetri place (zero counts left out).
    pub marking: BTreeMap<String, usize>,
    pub residue: Residue,
}

impl std::fmt::Debug for Bridged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridged")
            .field("places", &self.net.places().len())
            .field("transitions", &self.net.transitions().len())
            .field("marking", &self.marking)
            .finish()
    }
}

/// The bridge's options.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Let a place capacity and a transition guard through as an
    /// approximation: libpetri has neither, so analyses of the libpetri net
    /// cover *more* behaviour than the pflow net has. A `proven` safety
    /// verdict still holds for the pflow net; a `violated` one, and any
    /// liveness or deadlock verdict, may not. Off by default: they are refused.
    pub lenient: bool,
    /// Take a place capacity into the residue without refusing it and without
    /// calling the result an approximation. The caller must then prove the
    /// capacities redundant on the net it analyses.
    pub defer_capacity: bool,
    /// Timing to give transitions (by id) when reading a document. A pflow
    /// document has no timing, so without this every transition is immediate.
    pub timing: BTreeMap<String, TimingSpec>,
}

/// What the bridge refused: each entry names the element and the feature.
#[derive(Debug, Clone, PartialEq)]
pub struct Unrepresentable(pub Vec<String>);

impl std::fmt::Display for Unrepresentable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not representable: {}", self.0.join("; "))
    }
}
impl std::error::Error for Unrepresentable {}

pub fn colour_place_name(id: &str, colours: usize, k: usize) -> String {
    if colours <= 1 {
        id.to_string()
    } else {
        format!("{id}@{k}")
    }
}

fn nums(v: Option<&Value>) -> Vec<f64> {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| match x {
                Value::Number(n) => n.as_f64().unwrap_or(0.0),
                Value::String(s) => s.parse().unwrap_or(0.0),
                _ => 0.0,
            })
            .collect(),
        Some(Value::Number(n)) => vec![n.as_f64().unwrap_or(0.0)],
        Some(Value::String(s)) => s.parse().map(|x| vec![x]).unwrap_or_default(),
        _ => vec![],
    }
}

fn whole(x: f64) -> Option<usize> {
    (x >= 0.0 && x.fract() == 0.0 && x < 1e15).then_some(x as usize)
}

fn section<'a>(
    doc: &'a Map<String, Value>,
    key: &str,
) -> Result<Vec<(&'a String, &'a Map<String, Value>)>, String> {
    match doc.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Object(m)) => m
            .iter()
            .map(|(id, v)| match v {
                Value::Object(o) => Ok((id, o)),
                _ => Err(format!("{key} {id:?} is not an object")),
            })
            .collect(),
        Some(_) => Err(format!("{key}: an object keyed by id is required")),
    }
}

/// Reads a pflow net document into a libpetri net.
pub fn to_libpetri(doc: &Value, opts: &Options) -> Result<Bridged, Unrepresentable> {
    let mut why: Vec<String> = vec![];
    let mut approx: Vec<String> = vec![];
    let Some(obj) = doc.as_object() else {
        return Err(Unrepresentable(vec![
            "a net document is a JSON object".into()
        ]));
    };
    match obj.get("@type").and_then(Value::as_str) {
        Some("PetriNetBundle") | Some("SearchPlan") => {
            return Err(Unrepresentable(vec![
                "a PetriNetBundle or SearchPlan is not a net: compose it with libpetri_compose"
                    .into(),
            ]))
        }
        _ => {}
    }
    let places = section(obj, "places").map_err(|e| Unrepresentable(vec![e]))?;
    let transitions = section(obj, "transitions").map_err(|e| Unrepresentable(vec![e]))?;
    let colours = match obj.get("token") {
        Some(Value::Array(a)) if !a.is_empty() => a.len(),
        _ => 1,
    };

    let ids: BTreeSet<&str> = places.iter().map(|(i, _)| i.as_str()).collect();
    for (id, _) in &transitions {
        if ids.contains(id.as_str()) {
            why.push(format!("{id:?} is both a place and a transition"));
        }
    }

    let mut residue = Residue {
        colours,
        ..Default::default()
    };
    for (k, v) in obj {
        if !matches!(k.as_str(), "places" | "transitions" | "arcs") {
            residue.header.insert(k.clone(), v.clone());
        }
    }

    // Places and the marking.
    let mut marking: BTreeMap<String, usize> = BTreeMap::new();
    let mut place_names: Vec<String> = vec![];
    for (id, p) in &places {
        residue.places.insert((*id).clone(), (*p).clone());
        let init = nums(p.get("initial"));
        let cap = nums(p.get("capacity"));
        for k in 0..colours {
            let name = colour_place_name(id, colours, k);
            place_names.push(name.clone());
            let n = init.get(k).copied().unwrap_or(0.0);
            match whole(n) {
                Some(0) => {}
                Some(n) => {
                    marking.insert(name.clone(), n);
                }
                None => why.push(format!(
                    "place {id:?} colour {k}: initial marking {n} is not a whole token count"
                )),
            }
            if let Some(&c) = cap.get(k) {
                if c != 0.0 && opts.defer_capacity {
                    match whole(c) {
                        Some(c) => {
                            residue.capacities.insert(name.clone(), c);
                        }
                        None => why.push(format!(
                            "place {id:?} colour {k}: capacity {c} is not a whole token count"
                        )),
                    }
                } else if c != 0.0 {
                    let msg = format!(
                        "place {id:?} colour {k} has capacity {c}; libpetri places are unbounded"
                    );
                    if opts.lenient {
                        approx.push(msg);
                    } else {
                        why.push(msg);
                    }
                }
            }
        }
        if init.len() > colours || cap.len() > colours {
            why.push(format!(
                "place {id:?} has a vector longer than the {colours} colour(s) declared"
            ));
        }
    }

    // Transitions: guards, roles are presentation.
    for (id, t) in &transitions {
        residue.transitions.insert((*id).clone(), (*t).clone());
        match t.get("guard") {
            None | Some(Value::Null) => {}
            Some(Value::String(s)) if s.trim().is_empty() => {}
            Some(Value::String(s)) => {
                let msg = format!(
                    "transition {id:?} has the guard {s:?}; libpetri guards are code, not data"
                );
                if opts.lenient {
                    approx.push(msg);
                } else {
                    why.push(msg);
                }
            }
            Some(_) => why.push(format!("transition {id:?}: guard is not a string")),
        }
    }

    // Arcs.
    #[derive(Default)]
    struct TArcs {
        inputs: Vec<(String, usize)>,
        outputs: Vec<String>,
        inhibitors: Vec<String>,
        reads: Vec<String>,
    }
    let mut per_t: BTreeMap<String, TArcs> = transitions
        .iter()
        .map(|(i, _)| ((*i).clone(), TArcs::default()))
        .collect();
    let tset: BTreeSet<&str> = transitions.iter().map(|(i, _)| i.as_str()).collect();
    let arcs: &[Value] = match obj.get("arcs") {
        None | Some(Value::Null) => &[],
        Some(Value::Array(a)) => a,
        Some(_) => {
            why.push("arcs is not an array".into());
            &[]
        }
    };
    let mut seen_arc: BTreeSet<(String, String, bool)> = BTreeSet::new();
    for (i, a) in arcs.iter().enumerate() {
        let Some(a) = a.as_object() else {
            why.push(format!("arc {i} is not an object"));
            continue;
        };
        let (Some(src), Some(tgt)) = (
            a.get("source").and_then(Value::as_str),
            a.get("target").and_then(Value::as_str),
        ) else {
            why.push(format!("arc {i}: source and target must be strings"));
            continue;
        };
        let inhibit = a
            .get("inhibitTransition")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !seen_arc.insert((src.to_string(), tgt.to_string(), inhibit)) {
            why.push(format!(
                "arc {src:?} -> {tgt:?} is listed twice; libpetri has one input arc per place"
            ));
            continue;
        }
        let (place, trans, place_to_t) = match (
            ids.contains(src),
            tset.contains(tgt),
            tset.contains(src),
            ids.contains(tgt),
        ) {
            (true, true, _, _) => (src, tgt, true),
            (_, _, true, true) => (tgt, src, false),
            _ => {
                why.push(format!(
                    "arc {i} {src:?} -> {tgt:?} does not join a place and a transition"
                ));
                continue;
            }
        };
        let mut w = nums(a.get("weight"));
        if w.is_empty() {
            if colours == 1 {
                w = vec![1.0];
            } else {
                why.push(format!(
                    "arc {src:?} -> {tgt:?} has no weight in a {colours}-colour net"
                ));
                continue;
            }
        }
        if w.len() > colours {
            why.push(format!(
                "arc {src:?} -> {tgt:?}: weight has more entries than the {colours} colour(s)"
            ));
            continue;
        }
        let used: Vec<usize> = (0..w.len()).filter(|&k| w[k] != 0.0).collect();
        if used.is_empty() {
            why.push(format!("arc {src:?} -> {tgt:?}: every weight is zero"));
            continue;
        }
        let mut counts = vec![];
        let mut ok = true;
        for &k in &used {
            match whole(w[k]) {
                Some(n) if n >= 1 => counts.push((k, n)),
                _ => {
                    why.push(format!("arc {src:?} -> {tgt:?} colour {k}: weight {} is not a positive whole number", w[k]));
                    ok = false;
                }
            }
        }
        if !ok {
            continue;
        }
        residue.arcs.push(ArcResidue {
            source: src.to_string(),
            target: tgt.to_string(),
            inhibit,
            colours: used.clone(),
            form: a.clone(),
        });
        let ta = per_t.get_mut(trans).expect("transition exists");
        match (place_to_t, inhibit) {
            (true, false) => {
                for (k, n) in counts {
                    ta.inputs.push((colour_place_name(place, colours, k), n));
                }
            }
            (false, false) => {
                for (k, n) in counts {
                    if n != 1 {
                        why.push(format!(
                            "arc {src:?} -> {tgt:?} colour {k}: output weight {n}; a libpetri output names a place, not a count (one token per place)"
                        ));
                    }
                    ta.outputs.push(colour_place_name(place, colours, k));
                }
            }
            (true, true) | (false, true) => {
                if counts.len() != 1 && colours > 1 {
                    why.push(format!("arc {src:?} -> {tgt:?}: an inhibitor or read arc over several colours is ambiguous"));
                    continue;
                }
                for (k, n) in counts {
                    if n != 1 {
                        why.push(format!(
                            "{} arc {src:?} -> {tgt:?}: threshold {n}; libpetri's tests are 'empty' and 'at least one'",
                            if place_to_t { "inhibitor" } else { "read" }
                        ));
                    }
                    let name = colour_place_name(place, colours, k);
                    if place_to_t {
                        ta.inhibitors.push(name);
                    } else {
                        ta.reads.push(name);
                    }
                }
            }
        }
    }

    // A read of a place the same transition consumes is refused by libpetri (EXEC-012).
    for (t, ta) in &per_t {
        for r in &ta.reads {
            if ta.inputs.iter().any(|(p, _)| p == r) {
                why.push(format!(
                    "transition {t:?} both consumes from and reads place {r:?} (libpetri EXEC-012)"
                ));
            }
        }
    }

    // Timing the caller gave.
    for (t, spec) in &opts.timing {
        if !tset.contains(t.as_str()) {
            why.push(format!("timing given for {t:?}, which is not a transition"));
        } else if let Err(e) = spec.check() {
            why.push(format!("transition {t:?}: {e}"));
        } else if *spec != TimingSpec::Immediate {
            residue.timing.insert(t.clone(), *spec);
        }
    }

    if !why.is_empty() {
        return Err(Unrepresentable(why));
    }
    residue.approximations = approx;

    // Build the libpetri net. Its builders panic on what they refuse; those
    // refusals are reported, not propagated.
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("net")
        .to_string();
    let built = std::panic::catch_unwind(|| {
        let mut b = PetriNet::builder(name);
        let pref = |n: &str| -> Place<()> { Place::<()>::new(n.to_string()) };
        for n in &place_names {
            b = b.place(PlaceRef::new(n.clone()));
        }
        for (tid, ta) in &per_t {
            let mut tb = Transition::builder(tid.clone());
            for (p, n) in &ta.inputs {
                let pl = pref(p);
                tb = tb.input(if *n == 1 { one(&pl) } else { exactly(*n, &pl) });
            }
            for p in &ta.inhibitors {
                tb = tb.inhibitor(inhibitor(&pref(p)));
            }
            for p in &ta.reads {
                tb = tb.read(read(&pref(p)));
            }
            match ta.outputs.len() {
                0 => {}
                1 => tb = tb.output(out_place(&pref(&ta.outputs[0]))),
                _ => {
                    let refs: Vec<PlaceRef> = ta
                        .outputs
                        .iter()
                        .map(|p| PlaceRef::new(p.clone()))
                        .collect();
                    let rr: Vec<&PlaceRef> = refs.iter().collect();
                    tb = tb.output(and_places(&rr));
                }
            }
            if let Some(spec) = opts.timing.get(tid) {
                tb = tb.timing(spec.to_timing());
            }
            // libpetri refuses a declared output with the default no-op action
            // (IO-015); `fork` moves the consumed token across. Structure only:
            // the bridge never runs the net.
            if !ta.outputs.is_empty() {
                tb = tb.action(libpetri_core::action::fork());
            }
            b = b.transition(tb.build());
        }
        b.build()
    })
    .map_err(|e| {
        Unrepresentable(vec![format!(
            "libpetri refused the net: {}",
            e.downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default()
        )])
    })?;

    Ok(Bridged {
        net: built,
        marking,
        residue,
    })
}

/// The places a libpetri output spec writes, when it is a plain AND of places
/// (nested ANDs are one AND).
pub(crate) fn out_places(o: &Out) -> Result<Vec<String>, String> {
    match o {
        Out::Place(p) => Ok(vec![p.name().to_string()]),
        Out::And(cs) => {
            let mut v = vec![];
            for c in cs {
                v.extend(out_places(c)?);
            }
            Ok(v)
        }
        Out::Xor(_) => Err("an XOR (choice) output".into()),
        Out::Timeout { .. } => Err("a timeout output branch".into()),
        Out::ForwardInput { .. } => Err("a forward-input output".into()),
    }
}

/// What a libpetri net must be to become a pflow net: refuses what pflow's
/// document cannot hold (choice outputs, resets, variable consumption, ν-net
/// matching, action timeouts). Timing and priority are *kept* in the residue.
fn check_libpetri(net: &PetriNet) -> Vec<String> {
    let mut why = vec![];
    for t in net.transitions() {
        let n = t.name();
        for i in t.input_specs() {
            match i {
                In::One { .. } | In::Exactly { .. } => {}
                In::All { place } => why.push(format!(
                    "transition {n:?}: input 'all' of {:?} (variable consumption)",
                    place.name()
                )),
                In::AtLeast { place, .. } => why.push(format!(
                    "transition {n:?}: input 'at least' of {:?} (variable consumption)",
                    place.name()
                )),
            }
        }
        if let Some(o) = t.output_spec() {
            if let Err(e) = out_places(o) {
                why.push(format!("transition {n:?}: {e}"));
            }
        }
        if !t.resets().is_empty() {
            why.push(format!(
                "transition {n:?}: reset arcs; pflow nets have none"
            ));
        }
        if t.match_spec().is_some() {
            why.push(format!(
                "transition {n:?}: a ν-net match spec (names as tokens)"
            ));
        }
        if t.has_action_timeout() {
            why.push(format!("transition {n:?}: an action timeout"));
        }
    }
    why
}

fn num(n: usize) -> Value {
    Value::Number(Number::from(n as u64))
}

/// A vector value for a weight / initial / capacity: the document's own form
/// when it still means the same, else a new array.
fn vec_value(old: Option<&Value>, new: &[usize]) -> Value {
    if let Some(old) = old {
        let mut o: Vec<usize> = nums(Some(old)).into_iter().map(|x| x as usize).collect();
        let mut n = new.to_vec();
        while o.last() == Some(&0) {
            o.pop();
        }
        while n.last() == Some(&0) {
            n.pop();
        }
        if o == n && matches!(old, Value::Array(_)) {
            return old.clone();
        }
    }
    let mut n = new.to_vec();
    if n.is_empty() {
        n.push(0);
    }
    Value::Array(n.into_iter().map(num).collect())
}

/// Writes a libpetri net (with the residue it came with, if any) as a pflow
/// net document. `residue` is `None` for a net that never was a pflow net: it
/// is laid out on a grid, one colour.
pub fn to_pflow(b: &Bridged) -> Result<Value, Unrepresentable> {
    let why = check_libpetri(&b.net);
    if !why.is_empty() {
        return Err(Unrepresentable(why));
    }
    let res = &b.residue;
    let colours = res.colours.max(1);

    // Places of the document: libpetri place names back to (id, colour).
    let mut place_ids: Vec<String> = vec![];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let split = |name: &str| -> (String, usize) {
        if colours > 1 {
            if let Some((id, k)) = name.rsplit_once('@') {
                if let Ok(k) = k.parse::<usize>() {
                    return (id.to_string(), k);
                }
            }
        }
        (name.to_string(), 0)
    };
    // Existing documents' places come first, in residue order (BTreeMap); new ones after.
    for id in res.places.keys() {
        if seen.insert(id.clone()) {
            place_ids.push(id.clone());
        }
    }
    let mut live_places: BTreeSet<String> = BTreeSet::new();
    for p in b.net.places() {
        if res.complements.contains_key(p.name()) {
            continue;
        }
        let (id, _) = split(p.name());
        live_places.insert(id.clone());
        if seen.insert(id.clone()) {
            place_ids.push(id);
        }
    }
    place_ids.retain(|id| live_places.contains(id));

    let mut places = Map::new();
    for (ix, id) in place_ids.iter().enumerate() {
        let old = res.places.get(id);
        let mut init = vec![0usize; colours];
        for (k, slot) in init.iter_mut().enumerate() {
            *slot = b
                .marking
                .get(&colour_place_name(id, colours, k))
                .copied()
                .unwrap_or(0);
        }
        let mut obj = old.cloned().unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("@type".into(), json!("Place"));
            m.insert("x".into(), json!(130 + 120 * (ix % 6) as i64));
            m.insert("y".into(), json!(80 + 120 * (ix / 6) as i64));
            m
        });
        obj.insert(
            "initial".into(),
            vec_value(old.and_then(|o| o.get("initial")), &init),
        );
        let mut cap = vec![0usize; colours];
        for (k, slot) in cap.iter_mut().enumerate() {
            *slot = res
                .capacities
                .get(&colour_place_name(id, colours, k))
                .copied()
                .unwrap_or(0);
        }
        let old_cap = old.and_then(|o| o.get("capacity"));
        if old_cap.is_some() || cap.iter().any(|c| *c != 0) {
            // A capacity the document had but libpetri does not hold (strict
            // and lenient reads): the document's own value stands.
            let kept = old_cap.filter(|_| res.capacities.is_empty() && cap.iter().all(|c| *c == 0));
            obj.insert(
                "capacity".into(),
                kept.cloned().unwrap_or_else(|| vec_value(old_cap, &cap)),
            );
        }
        places.insert(id.clone(), Value::Object(obj));
    }

    // Transitions: residue order is lost in a BTreeMap, which is fine: the
    // document's `transitions` is an object, and the CID does not read its order.
    let mut tids: Vec<String> = res.transitions.keys().cloned().collect();
    for t in b.net.transitions() {
        if !tids.iter().any(|x| x == t.name()) {
            tids.push(t.name().to_string());
        }
    }
    let live_t: BTreeSet<&str> = b.net.transitions().iter().map(|t| t.name()).collect();
    tids.retain(|t| live_t.contains(t.as_str()));
    let tr: BTreeMap<&str, &Transition> =
        b.net.transitions().iter().map(|t| (t.name(), t)).collect();

    let mut transitions = Map::new();
    for (ix, id) in tids.iter().enumerate() {
        let mut obj = res.transitions.get(id).cloned().unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("@type".into(), json!("Transition"));
            m.insert("role".into(), json!("default"));
            m.insert("x".into(), json!(130 + 120 * (ix % 6) as i64));
            m.insert("y".into(), json!(380 + 120 * (ix / 6) as i64));
            m
        });
        let _ = &mut obj;
        transitions.insert(id.clone(), Value::Object(obj));
    }

    // Arcs, from the libpetri structure. Key: (source, target, inhibit) -> colour -> weight.
    type Key = (String, String, bool);
    let mut found: BTreeMap<Key, BTreeMap<usize, usize>> = BTreeMap::new();
    let skip = |p: &str| res.complements.contains_key(p);
    for (tid, t) in &tr {
        for i in t.input_specs() {
            let (p, n) = match i {
                In::One { place } => (place.name().to_string(), 1),
                In::Exactly { place, count } => (place.name().to_string(), *count),
                _ => unreachable!("refused by check_libpetri"),
            };
            if skip(&p) {
                continue;
            }
            let (id, k) = split(&p);
            found
                .entry((id, tid.to_string(), false))
                .or_default()
                .insert(k, n);
        }
        if let Some(o) = t.output_spec() {
            for p in out_places(o).expect("checked") {
                if skip(&p) {
                    continue;
                }
                let (id, k) = split(&p);
                found
                    .entry((tid.to_string(), id, false))
                    .or_default()
                    .insert(k, 1);
            }
        }
        for i in t.inhibitors() {
            let (id, k) = split(i.place.name());
            found
                .entry((id, tid.to_string(), true))
                .or_default()
                .insert(k, 1);
        }
        for r in t.reads() {
            let (id, k) = split(r.place.name());
            found
                .entry((tid.to_string(), id, true))
                .or_default()
                .insert(k, 1);
        }
    }

    let mut arcs: Vec<Value> = vec![];
    let mut used: BTreeSet<Key> = BTreeSet::new();
    for a in &res.arcs {
        let key = (a.source.clone(), a.target.clone(), a.inhibit);
        let Some(ws) = found.get(&key) else { continue };
        used.insert(key);
        let mut w = vec![0usize; colours];
        for (k, n) in ws {
            w[*k] = *n;
        }
        let mut obj = a.form.clone();
        obj.insert("weight".into(), vec_value(a.form.get("weight"), &w));
        arcs.push(Value::Object(obj));
    }
    for (key, ws) in &found {
        if used.contains(key) {
            continue;
        }
        let mut w = vec![0usize; colours];
        for (k, n) in ws {
            w[*k] = *n;
        }
        arcs.push(json!({
            "@type": "Arrow",
            "inhibitTransition": key.2,
            "source": key.0,
            "target": key.1,
            "weight": Value::Array(w.into_iter().map(num).collect()),
        }));
    }

    let mut doc = res.header.clone();
    if !doc.contains_key("@context") {
        doc.insert("@context".into(), json!(CONTEXT));
    }
    doc.entry("@type").or_insert(json!("PetriNet"));
    doc.insert("arcs".into(), Value::Array(arcs));
    doc.insert("places".into(), Value::Object(places));
    doc.insert("transitions".into(), Value::Object(transitions));
    Ok(Value::Object(doc))
}

/// Wraps a libpetri net that never was a pflow net. Its timing and priority go
/// into the residue.
pub fn from_libpetri(
    net: PetriNet,
    marking: BTreeMap<String, usize>,
) -> Result<Bridged, Unrepresentable> {
    let why = check_libpetri(&net);
    if !why.is_empty() {
        return Err(Unrepresentable(why));
    }
    let mut residue = Residue {
        colours: 1,
        ..Default::default()
    };
    residue.header.insert("@context".into(), json!(CONTEXT));
    residue.header.insert("@type".into(), json!("PetriNet"));
    residue.header.insert("@version".into(), json!("1.1"));
    residue.header.insert("name".into(), json!(net.name()));
    residue
        .header
        .insert("token".into(), json!(["https://pflow.xyz/tokens/black"]));
    for t in net.transitions() {
        let ts = TimingSpec::from(*t.timing());
        if ts != TimingSpec::Immediate {
            residue.timing.insert(t.name().to_string(), ts);
        }
        if t.priority() != 0 {
            residue.priority.insert(t.name().to_string(), t.priority());
        }
    }
    Ok(Bridged {
        net,
        marking,
        residue,
    })
}
