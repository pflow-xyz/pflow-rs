//! Composition through libpetri.
//!
//! Each part is a pflow net, bridged ([`crate::bridge`]) and wrapped as a
//! libpetri `SubnetDef`; the composite is built with libpetri's own operators:
//!
//! | pflow link | libpetri operator |
//! |---|---|
//! | token link, data link (place fusion) | `FusionSet` (MOD-060/061), applied by `PetriNetBuilder::build` |
//! | event link (transition fusion) | channel binding in `compose_with` (MOD-021), which merges the two transitions (arcs unioned, same-place inputs summed) |
//! | guard link (`> 0` read, `== 0` inhibitor) | an added libpetri read / inhibitor arc on the gated transition |
//! | every part | `SubnetDef::instantiate` (MOD-010): elements are namespaced `<part>/<element>` |
//!
//! libpetri's channel merge is binary: it merges the instance's transition into
//! one *caller* transition, and does not de-duplicate a transition added twice.
//! An event class of k transitions is therefore folded: the first k-1 are merged
//! one into the next in a scratch net (their parts withhold them), and the last
//! part's channel is bound to the result in the real composition.
//!
//! libpetri has no place capacity. Parts are read with their capacities
//! *deferred*; after composition (where fusion keeps the smallest bound) each
//! capacity becomes a complement place ([`crate::capacity`]), which is exact
//! except where a transition would need to put several tokens back at once.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use libpetri_core::arc::{inhibitor, read};
use libpetri_core::fusion::FusionSet;
use libpetri_core::interface::Interface;
use libpetri_core::petri_net::PetriNet;
use libpetri_core::place::{Place, PlaceRef};
use libpetri_core::subnet_def::SubnetDef;
use libpetri_core::transition::Transition;
use serde_json::{json, Value};

use crate::bridge::{
    colour_place_name, to_libpetri, to_pflow, Bridged, Options, Residue, TimingSpec,
    Unrepresentable,
};
use crate::capacity::encode_capacity;

/// `(part id, element id)`.
pub type Ref = (String, String);

#[derive(Debug, Clone)]
pub struct PartIn {
    pub id: String,
    pub doc: Value,
    /// libpetri timing for this part's transitions (by id), if any.
    pub timing: BTreeMap<String, TimingSpec>,
}

#[derive(Debug, Clone)]
pub enum Link {
    /// Token or data link: the two places are one place.
    Fuse { a: Ref, b: Ref },
    /// Event link: the two transitions fire as one.
    Event { a: Ref, b: Ref },
    /// Guard link: `transition` is enabled only while `place` has a token
    /// (`read`) or has none (`!read`).
    Guard {
        place: Ref,
        transition: Ref,
        read: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Composite {
    pub bridged: Bridged,
    /// The composite as a pflow net document.
    pub doc: Value,
    /// The libpetri operators the composition used.
    pub operators: Vec<String>,
    /// `<part>/<place id>` -> the composite's place (before colour unfolding).
    pub places: BTreeMap<String, String>,
    /// `<part>/<transition id>` -> the composite's transition.
    pub transitions: BTreeMap<String, String>,
}

struct Uf(BTreeMap<String, String>);
impl Uf {
    fn find(&mut self, x: &str) -> String {
        let p = self
            .0
            .entry(x.to_string())
            .or_insert_with(|| x.to_string())
            .clone();
        if p == x {
            return p;
        }
        let r = self.find(&p);
        self.0.insert(x.to_string(), r.clone());
        r
    }
    fn union(&mut self, a: &str, b: &str) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.0.insert(hi, lo);
        }
    }
}

fn key(r: &Ref) -> String {
    format!("{}/{}", r.0, r.1)
}

fn panic_msg(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// Rebuilds `t` with an extra inhibitor or read arc.
fn with_gate(t: &Transition, place: &str, read_arc: bool) -> Transition {
    let pl = Place::<()>::new(place.to_string());
    let mut inh = t.inhibitors().to_vec();
    let mut rd = t.reads().to_vec();
    if read_arc {
        let r = read(&pl);
        if !rd.contains(&r) {
            rd.push(r);
        }
    } else {
        let i = inhibitor(&pl);
        if !inh.contains(&i) {
            inh.push(i);
        }
    }
    let mut b = Transition::builder(t.name_arc().clone())
        .timing(*t.timing())
        .priority(t.priority())
        .action(t.action().clone())
        .inputs(t.input_specs().to_vec())
        .inhibitors(inh)
        .reads(rd)
        .resets(t.resets().to_vec());
    if let Some(o) = t.output_spec() {
        b = b.output(o.clone());
    }
    b.build()
}

#[derive(Debug, Clone, Default)]
pub struct ComposeOptions {}

pub fn compose(
    name: &str,
    parts: &[PartIn],
    links: &[Link],
    _opts: &ComposeOptions,
) -> Result<Composite, Unrepresentable> {
    let mut why: Vec<String> = vec![];
    let mut parts: Vec<&PartIn> = parts.iter().collect();
    parts.sort_by(|a, b| a.id.cmp(&b.id));
    for w in parts.windows(2) {
        if w[0].id == w[1].id {
            why.push(format!("two parts are called {:?}", w[0].id));
        }
    }

    // 1. Bridge every part.
    let mut bridged: BTreeMap<String, Bridged> = BTreeMap::new();
    for p in &parts {
        if p.id.contains('/') || p.id.is_empty() {
            why.push(format!(
                "part id {:?} must be non-empty and contain no '/'",
                p.id
            ));
            continue;
        }
        match to_libpetri(
            &p.doc,
            &Options {
                lenient: false,
                defer_capacity: true,
                timing: p.timing.clone(),
            },
        ) {
            Ok(b) => {
                bridged.insert(p.id.clone(), b);
            }
            Err(e) => why.extend(e.0.into_iter().map(|m| format!("part {:?}: {m}", p.id))),
        }
    }
    if !why.is_empty() {
        return Err(Unrepresentable(why));
    }
    let colours = bridged
        .values()
        .next()
        .map(|b| b.residue.colours)
        .unwrap_or(1);
    if bridged.values().any(|b| b.residue.colours != colours) {
        return Err(Unrepresentable(vec![
            "parts declare different numbers of colours".into(),
        ]));
    }
    let places_of =
        |part: &str| -> BTreeSet<String> { bridged[part].residue.places.keys().cloned().collect() };
    let trans_of = |part: &str| -> BTreeSet<String> {
        bridged[part].residue.transitions.keys().cloned().collect()
    };
    let check_ref = |r: &Ref, is_place: bool, why: &mut Vec<String>| {
        if !bridged.contains_key(&r.0) {
            why.push(format!(
                "link names the part {:?}, which does not exist",
                r.0
            ));
        } else if is_place && !places_of(&r.0).contains(&r.1) {
            why.push(format!(
                "link names the place {}/{}, which does not exist",
                r.0, r.1
            ));
        } else if !is_place && !trans_of(&r.0).contains(&r.1) {
            why.push(format!(
                "link names the transition {}/{}, which does not exist",
                r.0, r.1
            ));
        }
    };

    // 2. Classes.
    let mut places = Uf(BTreeMap::new());
    let mut events = Uf(BTreeMap::new());
    let mut guards: Vec<(&Ref, &Ref, bool)> = vec![];
    for l in links {
        match l {
            Link::Fuse { a, b } => {
                check_ref(a, true, &mut why);
                check_ref(b, true, &mut why);
                places.union(&key(a), &key(b));
            }
            Link::Event { a, b } => {
                check_ref(a, false, &mut why);
                check_ref(b, false, &mut why);
                if a.0 == b.0 {
                    why.push(format!(
                        "event link joins two transitions of one part ({} and {})",
                        key(a),
                        key(b)
                    ));
                }
                events.union(&key(a), &key(b));
            }
            Link::Guard {
                place,
                transition,
                read,
            } => {
                check_ref(place, true, &mut why);
                check_ref(transition, false, &mut why);
                if colours > 1 {
                    why.push("guard links over a multi-colour net are ambiguous".into());
                }
                guards.push((place, transition, *read));
            }
        }
    }
    if !why.is_empty() {
        return Err(Unrepresentable(why));
    }
    let mut place_classes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for k in places.0.clone().keys() {
        let r = places.find(k);
        place_classes.entry(r).or_default().push(k.clone());
    }
    let mut event_classes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for k in events.0.clone().keys() {
        let r = events.find(k);
        event_classes.entry(r).or_default().push(k.clone());
    }
    for m in place_classes.values_mut().chain(event_classes.values_mut()) {
        m.sort();
        m.dedup();
    }
    for m in event_classes.values() {
        let parts_of: BTreeSet<&str> = m.iter().map(|k| k.split_once('/').unwrap().0).collect();
        if parts_of.len() != m.len() {
            why.push(format!(
                "event class {} has two transitions of one part",
                m.join(" ~ ")
            ));
        }
    }
    if !why.is_empty() {
        return Err(Unrepresentable(why));
    }

    // Each class folds: members[..k-1] are callers (their parts withhold them);
    // the last member's part binds its channel to the fold of the others.
    let split = |k: &str| -> Ref {
        let (p, t) = k.split_once('/').expect("key has a part");
        (p.to_string(), t.to_string())
    };
    let mut withheld: BTreeMap<String, BTreeSet<String>> = BTreeMap::new(); // part -> withheld transitions
    let mut binds: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new(); // binder part -> (its transition, class index)
    let mut channels: BTreeMap<String, BTreeSet<String>> = BTreeMap::new(); // part -> transitions that need a channel
    let mut alias: BTreeMap<String, String> = BTreeMap::new(); // "<part>/<t>" -> composite name
    let classes: Vec<Vec<String>> = event_classes.values().cloned().collect();
    for (ci, m) in classes.iter().enumerate() {
        let k = m.len();
        for caller in &m[..k - 1] {
            let r = split(caller);
            withheld.entry(r.0).or_default().insert(r.1);
        }
        // members 1..k-1 are folded into member 0 in scratch nets, which bind a channel each.
        for mid in &m[1..k - 1] {
            let r = split(mid);
            channels.entry(r.0.clone()).or_default().insert(r.1.clone());
            withheld.entry(r.0).or_default().insert(r.1);
        }
        let b = split(&m[k - 1]);
        channels.entry(b.0.clone()).or_default().insert(b.1.clone());
        binds.entry(b.0).or_default().push((b.1, ci));
        for x in &m[1..] {
            alias.insert(x.clone(), m[0].clone());
        }
    }

    // 3. Instantiate and compose.
    let mut operators: BTreeSet<String> = BTreeSet::new();
    let build = catch_unwind(AssertUnwindSafe(
        || -> Result<(PetriNet, BTreeMap<String, String>), String> {
            // A full instance of a part, with channels declared for `ts`.
            let full_instance = |part: &str, ts: &BTreeSet<String>| {
                let net = &bridged[part].net;
                let mut iface = Interface::builder();
                for t in ts {
                    iface = iface.sync_channel(
                        t.clone(),
                        net.transitions()
                            .iter()
                            .find(|x| x.name() == t)
                            .expect("transition exists"),
                    );
                }
                SubnetDef::from_net(net.clone(), iface.build()).instantiate_unit(part.to_string())
            };
            let renamed_obj = |part: &str, t: &str| -> Result<Transition, String> {
                let inst = full_instance(part, &BTreeSet::new());
                let renamed = format!("{part}/{t}");
                inst.renamed_body()
                    .transitions()
                    .iter()
                    .find(|x| x.name() == renamed)
                    .cloned()
                    .ok_or_else(|| {
                        format!("transition {renamed} not found in the renamed instance")
                    })
            };

            // The caller object of each class: member 0, with members 1..k-1 merged into it.
            let mut class_obj: Vec<Transition> = vec![];
            for m in &classes {
                let k = m.len();
                let m0 = split(&m[0]);
                let mut obj = renamed_obj(&m0.0, &m0.1)?;
                for mid in &m[1..k - 1] {
                    let (part, t) = split(mid);
                    let ts: BTreeSet<String> = [t.clone()].into_iter().collect();
                    let inst = full_instance(&part, &ts);
                    let scratch = PetriNet::builder("scratch".to_string())
                        .compose_with(&inst, |bb| {
                            bb.bind_channel(t.clone(), &obj);
                        })
                        .build();
                    obj = scratch
                        .transitions()
                        .iter()
                        .find(|x| x.name() == obj.name())
                        .cloned()
                        .ok_or("merged transition missing")?;
                    operators.insert("compose_with + bind_channel".into());
                }
                class_obj.push(obj);
            }

            let mut host = PetriNet::builder(name.to_string());
            for (part, b) in &bridged {
                let w = withheld.get(part);
                let mut nb = PetriNet::builder(b.net.name().to_string());
                for p in b.net.places() {
                    nb = nb.place(p.clone());
                }
                for t in b.net.transitions() {
                    let held = w.map_or(false, |w| w.contains(t.name()));
                    // A folded middle member is withheld too (its arcs are in the fold).
                    if !held {
                        nb = nb.transition(t.clone());
                    }
                }
                let reduced = nb.build();
                let mut iface = Interface::builder();
                let bs = binds.get(part).cloned().unwrap_or_default();
                for (t, _) in &bs {
                    iface = iface.sync_channel(
                        t.clone(),
                        reduced
                            .transitions()
                            .iter()
                            .find(|x| x.name() == t)
                            .expect("binder transition kept"),
                    );
                }
                let def = SubnetDef::from_net(reduced, iface.build());
                operators.insert("SubnetDef::instantiate".into());
                let inst = def.instantiate_unit(part.clone());
                if bs.is_empty() {
                    host = host.compose_with(&inst, |_| {});
                } else {
                    operators.insert("compose_with + bind_channel".into());
                    host = host.compose_with(&inst, |bb| {
                        for (t, ci) in &bs {
                            bb.bind_channel(t.clone(), &class_obj[*ci]);
                        }
                    });
                }
            }

            // Fusion sets, one per class, one set per colour.
            let mut canon: BTreeMap<String, String> = BTreeMap::new(); // "<part>/<place>" -> composite place id (colour 0 spelling)
            let mut sets = vec![];
            for (i, members) in place_classes
                .iter()
                .filter(|(_, m)| m.len() > 1)
                .map(|(_, m)| m)
                .enumerate()
            {
                for k in 0..colours.max(1) {
                    let mut fb = FusionSet::builder(format!("fuse{i}@{k}"));
                    for m in members {
                        let (part, pid) = split(m);
                        fb = fb.member(&Place::<()>::new(format!(
                            "{part}/{}",
                            colour_place_name(&pid, colours, k)
                        )));
                    }
                    sets.push(fb.build());
                }
                operators.insert("FusionSet".into());
            }
            host = host.fuse(sets.clone());
            let net = host.build();
            for set in &sets {
                for m in set.members() {
                    canon.insert(m.name().to_string(), set.canonical().name().to_string());
                }
            }
            Ok((net, canon))
        },
    ));
    let (mut net, canon) = match build {
        Ok(Ok(x)) => x,
        Ok(Err(e)) => return Err(Unrepresentable(vec![e])),
        Err(e) => {
            return Err(Unrepresentable(vec![format!(
                "libpetri refused the composition: {}",
                panic_msg(e)
            )]))
        }
    };

    // 4. Guard links: an added arc on the gated transition.
    let place_name = |r: &Ref| -> String {
        let raw = format!("{}/{}", r.0, colour_place_name(&r.1, colours, 0));
        canon.get(&raw).cloned().unwrap_or(raw)
    };
    let mut gate: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for (place, trans, rd) in &guards {
        let tk = key(trans);
        let tname = alias.get(&tk).cloned().unwrap_or(tk);
        gate.entry(tname)
            .or_default()
            .push((place_name(place), *rd));
        operators.insert(if *rd {
            "read arc".into()
        } else {
            "inhibitor arc".into()
        });
    }
    if !gate.is_empty() {
        let r = catch_unwind(AssertUnwindSafe(|| {
            net.map_transitions(|t| {
                let mut cur = t.clone();
                if let Some(gs) = gate.get(t.name()) {
                    for (p, rd) in gs {
                        cur = with_gate(&cur, p, *rd);
                    }
                }
                cur
            })
        }));
        net = r.map_err(|e| {
            Unrepresentable(vec![format!(
                "libpetri refused a guard arc: {}",
                panic_msg(e)
            )])
        })?;
    }

    // 5. Marking: initial markings sum on a fused place (as pflow's flatten does).
    let mut marking: BTreeMap<String, usize> = BTreeMap::new();
    for (part, b) in &bridged {
        for (p, n) in &b.marking {
            let raw = format!("{part}/{p}");
            *marking
                .entry(canon.get(&raw).cloned().unwrap_or(raw))
                .or_default() += n;
        }
    }

    // 5b. Capacities: pflow's fusion keeps the smallest non-zero bound. libpetri
    // has none, so each becomes a complement place (crate::capacity).
    let mut caps: BTreeMap<String, usize> = BTreeMap::new();
    for (part, b) in &bridged {
        for (p, c) in &b.residue.capacities {
            let raw = format!("{part}/{p}");
            let n = canon.get(&raw).cloned().unwrap_or(raw);
            let e = caps.entry(n).or_insert(*c);
            *e = (*e).min(*c);
        }
    }
    if !caps.is_empty() {
        operators.insert("capacity as complement places".into());
    }

    // 6. The residue of the composite: the first part's header, the transitions'
    // timing and priority as libpetri holds them after the merge.
    let first = bridged.values().next().expect("at least one part");
    let mut residue = Residue {
        colours,
        header: first.residue.header.clone(),
        capacities: caps,
        ..Default::default()
    };
    residue.header.insert("name".into(), json!(name));
    for t in net.transitions() {
        let ts = TimingSpec::from(*t.timing());
        if ts != TimingSpec::Immediate {
            residue.timing.insert(t.name().to_string(), ts);
        }
        if t.priority() != 0 {
            residue.priority.insert(t.name().to_string(), t.priority());
        }
    }
    let br = encode_capacity(&Bridged {
        net,
        marking,
        residue,
    })?;
    let doc = to_pflow(&br)?;

    let mut pmap = BTreeMap::new();
    for (part, b) in &bridged {
        for id in b.residue.places.keys() {
            let raw = format!("{part}/{}", colour_place_name(id, colours, 0));
            let c = canon.get(&raw).cloned().unwrap_or(raw);
            let c = if colours > 1 {
                c.rsplit_once('@').map(|x| x.0.to_string()).unwrap_or(c)
            } else {
                c
            };
            pmap.insert(format!("{part}/{id}"), c);
        }
    }
    let mut tmap = BTreeMap::new();
    for (part, b) in &bridged {
        for id in b.residue.transitions.keys() {
            let k = format!("{part}/{id}");
            tmap.insert(k.clone(), alias.get(&k).cloned().unwrap_or(k));
        }
    }
    Ok(Composite {
        bridged: br,
        doc,
        operators: operators.into_iter().collect(),
        places: pmap,
        transitions: tmap,
    })
}

#[allow(unused)]
fn _unused(_: PlaceRef) {}
