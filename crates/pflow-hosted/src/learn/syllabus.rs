//! The syllabus as a Petri net and a learner's progress as a marking of it:
//! pflow-xyz `internal/tutorial/syllabus.go`. Which lesson can come next is
//! the engine's enabled set, never a list somebody keeps.
//!
//! ```text
//! place knows.<lesson>, shaky.<lesson>, reached.<level>   capacity 1
//! learn.<lesson>.hit | .miss      a prediction that matched the engine, or did not
//! learn.<lesson>.taught           a lesson with no net: nothing checks what is said
//! review.<lesson>                 clears shaky after a variant is predicted right
//! reach.<level>                   fires when the level's lessons are known
//! ```
//!
//! A prerequisite is a read arc (needed, not used up) and an inhibitor from
//! `knows.<lesson>` lets a lesson happen once.

use std::collections::BTreeMap;

use pflow_metamodel::Model;
use pflow_reachability::Analyzer;
use serde_json::{json, Map, Value};

use super::ontology::{Catalog, Lesson, Level, Path};
use crate::bundle::text::quote;
use crate::net::{expand, model_of, petri_net};

/// One learning path as a net.
pub struct Syllabus {
    pub path: Path,
    /// By position.
    pub lessons: Vec<Lesson>,
    /// The levels this path's lessons count toward.
    pub levels: Vec<Level>,
    /// Of the net with nothing learned.
    pub cid: String,
    doc: Value,
}

/// A marking of the syllabus: the places that hold a token.
pub type Marking = BTreeMap<String, i64>;

/// What a learner carries from call to call: lesson ids, nothing about the
/// person.
#[derive(Debug, Default, PartialEq)]
pub struct Progress {
    pub learned: Vec<String>,
    pub shaky: Vec<String>,
}

/// The lessons the engine enables, and what each other one lacks.
pub struct Next<'a> {
    pub open: Vec<&'a Lesson>,
    pub review: Vec<&'a Lesson>,
    pub blocked: BTreeMap<String, Vec<String>>,
}

fn has(m: &Marking, place: String) -> bool {
    m.get(&place).copied().unwrap_or(0) > 0
}

fn transitions_of(l: &Lesson) -> Vec<String> {
    if l.free() {
        vec![format!("learn.{}.taught", l.id)]
    } else {
        vec![
            format!("learn.{}.hit", l.id),
            format!("learn.{}.miss", l.id),
        ]
    }
}

impl Syllabus {
    pub fn new(cat: &Catalog, path: &str) -> Result<Self, String> {
        let here = cat
            .paths
            .iter()
            .find(|p| p.id == path)
            .ok_or_else(|| format!("the ontology has no path {}", quote(path)))?;
        let lessons: Vec<Lesson> = cat
            .lessons
            .iter()
            .filter(|l| l.paths.iter().any(|p| p == path))
            .cloned()
            .collect();
        for l in &lessons {
            for need in &l.needs {
                if !lessons.iter().any(|x| &x.id == need) {
                    return Err(format!(
                        "lesson {} needs {need}, which is not on path {path}",
                        l.id
                    ));
                }
            }
        }
        let levels = cat
            .levels
            .iter()
            .filter(|lv| lessons.iter().any(|l| l.levels.contains(&lv.id)))
            .cloned()
            .collect();
        let mut s = Syllabus {
            path: here.clone(),
            lessons,
            levels,
            cid: String::new(),
            doc: Value::Null,
        };
        s.doc = s.build();
        s.cid = seal(&s.doc)?;
        Ok(s)
    }

    /// The lessons a level asks for, in path order.
    pub fn lessons_of(&self, level: &str) -> Vec<&str> {
        self.lessons
            .iter()
            .filter(|l| l.levels.iter().any(|x| x == level))
            .map(|l| l.id.as_str())
            .collect()
    }

    pub fn lesson(&self, id: &str) -> Option<&Lesson> {
        self.lessons.iter().find(|l| l.id == id)
    }

    /// Every lesson id, in path order.
    pub fn ids(&self) -> String {
        self.lessons
            .iter()
            .map(|l| l.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn build(&self) -> Value {
        let (mut places, mut transitions, mut arcs) = (Map::new(), Map::new(), vec![]);
        let place = |places: &mut Map<String, Value>, id: String, x: i64, y: i64| {
            places.insert(
                id,
                json!({"@type": "Place", "initial": [0], "capacity": [1], "x": x, "y": y}),
            );
        };
        let transition = |ts: &mut Map<String, Value>, id: &str, x: i64, y: i64| {
            ts.insert(
                id.to_string(),
                json!({"@type": "Transition", "x": x, "y": y}),
            );
        };
        let mut arc = |source: &str, target: &str, inhibit: bool| {
            arcs.push(json!({"@type": "Arrow", "source": source, "target": target, "weight": [1], "inhibitTransition": inhibit}));
        };
        const ROW: i64 = 150;
        for (i, l) in self.lessons.iter().enumerate() {
            let y = 80 + i as i64 * ROW;
            let (knows, shaky) = (format!("knows.{}", l.id), format!("shaky.{}", l.id));
            place(&mut places, knows.clone(), 420, y);
            for (j, t) in transitions_of(l).iter().enumerate() {
                transition(&mut transitions, t, 220, y + j as i64 * 60);
                arc(&knows, t, true);
                arc(t, &knows, false);
                for need in &l.needs {
                    // An inhibitor drawn out of a transition is the editor's
                    // read arc: it needs the token and moves nothing.
                    arc(t, &format!("knows.{need}"), true);
                }
                if t.ends_with(".miss") {
                    arc(t, &shaky, false);
                }
            }
            if !l.free() {
                place(&mut places, shaky.clone(), 420, y + 60);
                let review = format!("review.{}", l.id);
                transition(&mut transitions, &review, 580, y + 60);
                arc(&shaky, &review, false);
            }
        }
        for (i, lv) in self.levels.iter().enumerate() {
            let y = 80 + i as i64 * ROW;
            let (reach, reached) = (format!("reach.{}", lv.id), format!("reached.{}", lv.id));
            transition(&mut transitions, &reach, 760, y);
            place(&mut places, reached.clone(), 920, y);
            arc(&reached, &reach, true);
            arc(&reach, &reached, false);
            for id in self.lessons_of(&lv.id) {
                arc(&reach, &format!("knows.{id}"), true);
            }
        }
        json!({
            "@context": "https://pflow.xyz/schema", "@type": "PetriNet", "@version": "1.1",
            "name": format!("Syllabus: {}", self.path.label), "token": ["https://pflow.xyz/tokens/black"],
            "places": places, "transitions": transitions, "arcs": arcs,
        })
    }

    /// The syllabus with its initial marking set to `m`, as a pflow.xyz net.
    pub fn net(&self, m: &Marking) -> Value {
        let mut doc = self.doc.clone();
        if let Some(places) = doc["places"].as_object_mut() {
            for (id, p) in places {
                p["initial"] = json!([m.get(id).copied().unwrap_or(0)]);
            }
        }
        doc
    }

    /// The content ID of a marking: the same lessons give the same CID in
    /// whatever order they were learned, so two people can compare one string.
    pub fn state_cid(&self, m: &Marking) -> Result<String, String> {
        seal(&self.net(m))
    }

    fn model(&self, m: &Marking) -> Model {
        let doc = self.net(m);
        let empty = Map::new();
        model_of(&expand(&petri_net(doc.as_object().unwrap_or(&empty))).0)
    }

    /// The marking a learner's progress names. Progress the syllabus could not
    /// have reached is refused with what is missing.
    pub fn at(&self, p: &Progress) -> Result<Marking, String> {
        let mut m = Marking::new();
        for id in &p.learned {
            if self.lesson(id).is_none() {
                return Err(format!(
                    "progress.learned: no lesson {}; the lessons are {}",
                    quote(id),
                    self.ids()
                ));
            }
            m.insert(format!("knows.{id}"), 1);
        }
        for id in &p.learned {
            let miss = self
                .lesson(id)
                .map(|l| self.missing(l, &m))
                .unwrap_or_default();
            if !miss.is_empty() {
                return Err(format!(
                    "progress.learned has {id} without {}, which it builds on: add what is missing, or leave {id} out",
                    miss.join(", ")
                ));
            }
        }
        for id in &p.shaky {
            let Some(l) = self.lesson(id) else {
                return Err(format!(
                    "progress.shaky: no lesson {}; the lessons are {}",
                    quote(id),
                    self.ids()
                ));
            };
            if l.free() || !has(&m, format!("knows.{id}")) {
                return Err(format!("progress.shaky: {id} is only shaky once it is in learned and its prediction was checked: leave it out of shaky"));
            }
            m.insert(format!("shaky.{id}"), 1);
        }
        Ok(self.settle(m)?.0)
    }

    /// The marking as the lists a learner carries, in path order.
    pub fn progress(&self, m: &Marking) -> Progress {
        let held = |kind: &str| {
            self.lessons
                .iter()
                .filter(|l| has(m, format!("{kind}.{}", l.id)))
                .map(|l| l.id.clone())
                .collect()
        };
        Progress {
            learned: held("knows"),
            shaky: held("shaky"),
        }
    }

    /// The part of some progress that is about lessons on this path: what a
    /// learner brings along from another one. A lesson's prerequisites are on
    /// every path the lesson is on ([`Syllabus::new`] refuses a path without
    /// them), so what is left is progress this path could have reached.
    pub fn shared(&self, p: &Progress) -> Progress {
        let keep = |ids: &[String]| {
            ids.iter()
                .filter(|id| self.lesson(id).is_some())
                .cloned()
                .collect()
        };
        Progress {
            learned: keep(&p.learned),
            shaky: keep(&p.shaky),
        }
    }

    fn missing(&self, l: &Lesson, m: &Marking) -> Vec<String> {
        l.needs
            .iter()
            .filter(|n| !has(m, format!("knows.{n}")))
            .cloned()
            .collect()
    }

    /// Every transition the engine says can fire at `m`, sorted.
    pub fn enabled(&self, m: &Marking) -> Vec<String> {
        let model = self.model(m);
        let an = Analyzer::new(&model);
        model
            .transitions
            .iter()
            .filter(|t| an.can_fire(std::slice::from_ref(&t.id)).0)
            .map(|t| t.id.clone())
            .collect()
    }

    /// Fires every `reach.<level>` the engine enables: a level is in hand as
    /// soon as its lessons are.
    fn settle(&self, mut m: Marking) -> Result<(Marking, Vec<String>), String> {
        let mut fired = vec![];
        for _ in 0..=self.levels.len() {
            let Some(next) = self
                .enabled(&m)
                .into_iter()
                .find(|t| t.starts_with("reach."))
            else {
                return Ok((m, fired));
            };
            m = self.fire_one(&m, &next)?;
            fired.push(next);
        }
        Err("the syllabus keeps reaching levels".into())
    }

    fn fire_one(&self, m: &Marking, t: &str) -> Result<Marking, String> {
        let model = self.model(m);
        let (ok, after) = Analyzer::new(&model).can_fire(&[t.to_string()]);
        if !ok {
            return Err(format!("{t} is not enabled"));
        }
        Ok(after.into_iter().filter(|(_, n)| *n > 0).collect())
    }

    /// Fires one transition and then any level it completes: the new marking
    /// and everything that fired, in order.
    pub fn fire(&self, m: &Marking, t: &str) -> Result<(Marking, Vec<String>), String> {
        let (after, reached) = self.settle(self.fire_one(m, t)?)?;
        Ok((
            after,
            std::iter::once(t.to_string()).chain(reached).collect(),
        ))
    }

    pub fn next(&self, m: &Marking) -> Next<'_> {
        let enabled = self.enabled(m);
        let mut n = Next {
            open: vec![],
            review: vec![],
            blocked: BTreeMap::new(),
        };
        for l in &self.lessons {
            if enabled.contains(&format!("review.{}", l.id)) {
                n.review.push(l);
            } else if enabled.contains(&transitions_of(l)[0]) {
                n.open.push(l);
            } else if !has(m, format!("knows.{}", l.id)) {
                n.blocked.insert(l.id.clone(), self.missing(l, m));
            }
        }
        n
    }
}

fn seal(doc: &Value) -> Result<String, String> {
    crate::cid::seal(doc.as_object().ok_or("the syllabus is not an object")?)
}
