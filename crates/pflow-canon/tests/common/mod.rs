//! Shared test helpers: a seeded RNG, random nets as Shape A documents, and
//! renaming/reordering a document without changing the net.
#![allow(dead_code)]

use serde_json::{json, Map, Value};

/// SplitMix64: small, seeded, the same on every platform.
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    pub fn chance(&mut self, num: usize, den: usize) -> bool {
        self.below(den) < num
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
    pub fn perm(&mut self, n: usize) -> Vec<usize> {
        let mut p: Vec<usize> = (0..n).collect();
        self.shuffle(&mut p);
        p
    }
}

/// A guard as tokens, so it can be rendered under any place names.
#[derive(Clone, Debug)]
pub enum Tok {
    Text(String),
    Place(usize),
}

#[derive(Clone, Debug)]
pub struct Arc {
    pub place: usize,
    pub transition: usize,
    pub out: bool,
    pub inhibit: bool,
    pub weight: Vec<u64>,
}

/// A net in index form, independent of any naming.
#[derive(Clone, Debug)]
pub struct Spec {
    pub initial: Vec<Vec<u64>>,
    pub capacity: Vec<Vec<u64>>,
    pub role: Vec<usize>,
    pub guard: Vec<Option<Vec<Tok>>>,
    pub arcs: Vec<Arc>,
    /// Arcs between two places (`true`) or two transitions (`false`): not
    /// fired along, but in the document, so shape too.
    pub odd: Vec<(bool, usize, usize)>,
}

impl Spec {
    pub fn np(&self) -> usize {
        self.initial.len()
    }
    pub fn nt(&self) -> usize {
        self.role.len()
    }

    /// A random net: `np` places, `nt` transitions, about `density` arcs per
    /// pair in percent, `colors` colours.
    pub fn random(
        rng: &mut Rng,
        np: usize,
        nt: usize,
        density: usize,
        colors: usize,
        guards: bool,
    ) -> Spec {
        let vec = |rng: &mut Rng, max: u64| -> Vec<u64> {
            (0..colors).map(|_| rng.next_u64() % (max + 1)).collect()
        };
        let initial = (0..np).map(|_| vec(rng, 2)).collect();
        let capacity = (0..np)
            .map(|_| {
                if rng.chance(1, 3) {
                    vec(rng, 3)
                } else {
                    vec![]
                }
            })
            .collect();
        let nroles = 1 + rng.below(3);
        let role = (0..nt).map(|_| rng.below(nroles)).collect();
        let guard = (0..nt)
            .map(|_| {
                if guards && np > 0 && rng.chance(1, 3) {
                    let mut toks = vec![
                        Tok::Place(rng.below(np)),
                        Tok::Text(" > 1 && ".into()),
                        Tok::Place(rng.below(np)),
                    ];
                    if rng.chance(1, 2) {
                        toks.push(Tok::Text(" < amount + '$x'".into()));
                    }
                    Some(toks)
                } else {
                    None
                }
            })
            .collect();
        let mut arcs = Vec::new();
        for p in 0..np {
            for t in 0..nt {
                for out in [false, true] {
                    if rng.below(100) < density {
                        let inhibit = rng.chance(1, 8);
                        let mut weight = vec(rng, 2);
                        if weight.iter().all(|&w| w == 0) {
                            weight = vec![1];
                        }
                        arcs.push(Arc {
                            place: p,
                            transition: t,
                            out,
                            inhibit,
                            weight,
                        });
                        if rng.chance(1, 20) {
                            // a parallel arc
                            arcs.push(arcs.last().unwrap().clone());
                        }
                    }
                }
            }
        }
        let mut odd = Vec::new();
        if rng.chance(1, 4) {
            for _ in 0..1 + rng.below(3) {
                if np > 0 && rng.chance(1, 2) {
                    odd.push((true, rng.below(np), rng.below(np)));
                } else if nt > 0 {
                    odd.push((false, rng.below(nt), rng.below(nt)));
                }
            }
        }
        Spec {
            initial,
            capacity,
            role,
            guard,
            arcs,
            odd,
        }
    }

    /// `k` disjoint copies of `self`: a net with many automorphisms.
    pub fn copies(&self, k: usize) -> Spec {
        let (np, nt) = (self.np(), self.nt());
        let mut s = Spec {
            initial: vec![],
            capacity: vec![],
            role: vec![],
            guard: vec![],
            arcs: vec![],
            odd: vec![],
        };
        for c in 0..k {
            s.initial.extend(self.initial.iter().cloned());
            s.capacity.extend(self.capacity.iter().cloned());
            s.role.extend(self.role.iter().cloned());
            s.guard.extend(self.guard.iter().map(|g| {
                g.as_ref().map(|toks| {
                    toks.iter()
                        .map(|t| match t {
                            Tok::Place(p) => Tok::Place(p + c * np),
                            x => x.clone(),
                        })
                        .collect()
                })
            }));
            s.arcs.extend(self.arcs.iter().map(|a| Arc {
                place: a.place + c * np,
                transition: a.transition + c * nt,
                ..a.clone()
            }));
            let off = |pl: bool| if pl { c * np } else { c * nt };
            s.odd.extend(
                self.odd
                    .iter()
                    .map(|&(pl, a, b)| (pl, a + off(pl), b + off(pl))),
            );
        }
        s
    }

    /// The Shape A document, under names chosen by `rng`, arcs in a random
    /// order, and vectors written in one of the equivalent ways.
    pub fn doc(&self, rng: &mut Rng) -> Value {
        let salt = rng.next_u64();
        let pname: Vec<String> = (0..self.np())
            .map(|i| {
                format!(
                    "P{}_{:x}",
                    rng.below(1000),
                    salt.wrapping_add(i as u64 * 7919)
                )
            })
            .collect();
        let tname: Vec<String> = (0..self.nt())
            .map(|i| {
                format!(
                    "T{}_{:x}",
                    rng.below(1000),
                    salt.wrapping_add(i as u64 * 104729)
                )
            })
            .collect();
        let roles = 1 + self.role.iter().copied().max().unwrap_or(0);
        let rperm = rng.perm(roles.max(1));
        let rname: Vec<String> = (0..roles)
            .map(|r| {
                if rperm[r] == 0 {
                    "default".into()
                } else {
                    format!("role{}_{}", rperm[r], salt % 97)
                }
            })
            .collect();

        let mut places = Map::new();
        for (p, name) in pname.iter().enumerate() {
            let mut o = Map::new();
            o.insert("@type".into(), json!("Place"));
            o.insert("initial".into(), vec_json(rng, &self.initial[p], false));
            o.insert("capacity".into(), vec_json(rng, &self.capacity[p], true));
            o.insert("x".into(), json!(rng.below(800)));
            o.insert("y".into(), json!(rng.below(600)));
            o.insert("label".into(), json!(format!("Place {}", rng.below(100))));
            places.insert(name.clone(), Value::Object(o));
        }
        let mut transitions = Map::new();
        for t in 0..self.nt() {
            let mut o = Map::new();
            o.insert("@type".into(), json!("Transition"));
            if rname[self.role[t]] != "default" || rng.chance(1, 2) {
                o.insert("role".into(), json!(rname[self.role[t]]));
            }
            if let Some(g) = &self.guard[t] {
                let text: String = g
                    .iter()
                    .map(|tok| match tok {
                        Tok::Place(p) => pname[*p].clone(),
                        Tok::Text(s) => s.clone(),
                    })
                    .collect();
                o.insert("guard".into(), json!(text));
            }
            o.insert("x".into(), json!(rng.below(800)));
            o.insert("y".into(), json!(rng.below(600)));
            transitions.insert(tname[t].clone(), Value::Object(o));
        }
        let mut order: Vec<usize> = (0..self.arcs.len()).collect();
        rng.shuffle(&mut order);
        let mut arcs: Vec<Value> = order
            .iter()
            .map(|&i| {
                let a = &self.arcs[i];
                let (src, tgt) = if a.out {
                    (&tname[a.transition], &pname[a.place])
                } else {
                    (&pname[a.place], &tname[a.transition])
                };
                let mut o = Map::new();
                o.insert("@type".into(), json!("Arrow"));
                o.insert("source".into(), json!(src));
                o.insert("target".into(), json!(tgt));
                if a.weight == [1] && rng.chance(1, 2) {
                    // absent weight reads as [1]
                } else {
                    o.insert("weight".into(), vec_json(rng, &a.weight, false));
                }
                if a.inhibit || rng.chance(1, 2) {
                    o.insert("inhibitTransition".into(), json!(a.inhibit));
                }
                Value::Object(o)
            })
            .collect();
        for &(pl, a, b) in &self.odd {
            let names = if pl { &pname } else { &tname };
            let at = rng.below(arcs.len() + 1);
            arcs.insert(
                at,
                json!({"source": names[a], "target": names[b], "inhibitTransition": pl}),
            );
        }
        json!({
            "@context": "https://pflow.xyz/schema",
            "@type": "PetriNet",
            "token": ["https://pflow.xyz/tokens/black"],
            "places": places,
            "transitions": transitions,
            "arcs": arcs,
        })
    }
}

/// One of the equivalent ways to write a vector: padded with zeros (or, for
/// a capacity, nulls), or not.
fn vec_json(rng: &mut Rng, v: &[u64], capacity: bool) -> Value {
    let mut out: Vec<Value> = v
        .iter()
        .map(|&x| {
            if capacity && x == 0 && rng.chance(1, 2) {
                Value::Null
            } else {
                json!(x)
            }
        })
        .collect();
    for _ in 0..rng.below(3) {
        out.push(if capacity && rng.chance(1, 2) {
            Value::Null
        } else {
            json!(0)
        });
    }
    Value::Array(out)
}

pub fn shape_cid(doc: &Value) -> String {
    pflow_canon::canonicalize(doc)
        .expect("has a shape")
        .shape_cid
}
