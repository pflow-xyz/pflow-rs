//! Where a few answers put a person: pflow-xyz's placement table
//! (`public/placement.json`) and the sum over its weights, the same one as
//! `public/petri-place.js` and `internal/tutorial/place.go`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::bundle::text::quote;

#[derive(Deserialize)]
pub struct Answer {
    pub id: String,
    pub text: String,
    because: Option<String>,
    level: Option<String>,
    toolchain: Option<String>,
    #[serde(default)]
    assistant: bool,
    #[serde(default)]
    weights: BTreeMap<String, i64>,
}

#[derive(Deserialize)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub default: String,
    pub answers: Vec<Answer>,
}

impl Question {
    fn answer(&self, id: &str) -> Option<&Answer> {
        self.answers.iter().find(|a| a.id == id)
    }
}

#[derive(Deserialize)]
struct Persona {
    name: String,
    entry: String,
    path: String,
    words: String,
    /// The depth it opens at when the person named none.
    level: Option<String>,
    example: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize)]
pub struct Table {
    version: i64,
    pub questions: Vec<Question>,
    tie: String,
    personas: BTreeMap<String, Persona>,
    pub paths: BTreeMap<String, String>,
    levels: BTreeMap<String, String>,
}

/// Where some answers put a person.
#[derive(Debug, Default)]
pub struct Placement {
    pub answers: BTreeMap<String, String>,
    pub given: Vec<String>,
    pub persona: String,
    pub name: String,
    pub entry: String,
    pub start: Vec<String>,
    pub path: String,
    pub path_title: String,
    pub depth: String,
    pub words: String,
    pub toolchain: String,
    pub example: String,
    pub note: String,
    pub reasons: Vec<String>,
}

impl Placement {
    pub fn view(&self) -> Value {
        let mut v = json!({
            "answers": self.answers, "given": self.given, "persona": self.persona, "name": self.name,
            "entry": self.entry, "start": self.start, "path": self.path, "path_title": self.path_title,
            "depth": self.depth, "words": self.words, "reasons": self.reasons,
        });
        for (k, s) in [
            ("toolchain", &self.toolchain),
            ("example", &self.example),
            ("note", &self.note),
        ] {
            if !s.is_empty() {
                v[k] = json!(s);
            }
        }
        v
    }
}

/// The vendored table, read once.
pub fn table() -> Result<&'static Table, String> {
    static TABLE: OnceLock<Result<Table, String>> = OnceLock::new();
    TABLE
        .get_or_init(|| parse(include_str!("../../vendor/pflow-xyz/placement.json")))
        .as_ref()
        .map_err(Clone::clone)
}

fn parse(raw: &str) -> Result<Table, String> {
    let t: Table = serde_json::from_str(raw).map_err(|e| format!("placement.json: {e}"))?;
    let tie = t.personas.get(&t.tie).is_some_and(|p| !p.path.is_empty());
    if t.version != 1 || t.questions.is_empty() || !tie {
        return Err("placement.json: not a version 1 table".into());
    }
    Ok(t)
}

fn ids<'a>(list: impl Iterator<Item = &'a String>) -> String {
    list.map(String::as_str).collect::<Vec<_>>().join(", ")
}

impl Table {
    /// Answers as a pflow.xyz link carries them: "goal:workflow,depth:built",
    /// with or without "#place=".
    pub fn parse_fragment(&self, s: &str) -> Result<BTreeMap<String, String>, String> {
        let s = s.trim();
        let s = s.strip_prefix('#').unwrap_or(s);
        let s = s.strip_prefix("place=").unwrap_or(s);
        let mut out = BTreeMap::new();
        if s.is_empty() {
            return Ok(out);
        }
        for pair in s.split(',') {
            let Some((q, a)) = pair.split_once(':') else {
                let short: String = pair.chars().take(60).collect();
                return Err(format!(
                    "answers: {} is not question:answer; a link's fragment reads goal:workflow,depth:built",
                    quote(&short)
                ));
            };
            out.insert(q.trim().to_string(), a.trim().to_string());
        }
        Ok(out)
    }

    /// The starting point for some answers; a question left out takes its
    /// default. An answer the table does not have is refused with those it has.
    pub fn place(&self, given: &BTreeMap<String, String>) -> Result<Placement, String> {
        for (id, a) in given {
            let Some(q) = self.questions.iter().find(|q| &q.id == id) else {
                return Err(format!(
                    "answers: no question {}; the questions are {}",
                    quote(id),
                    ids(self.questions.iter().map(|q| &q.id))
                ));
            };
            if q.answer(a).is_none() {
                return Err(format!(
                    "answers.{id}: no answer {}; the answers are {}",
                    quote(a),
                    ids(q.answers.iter().map(|a| &a.id))
                ));
            }
        }
        let level = |id: &str| self.levels.get(id).cloned().unwrap_or_default();
        let mut p = Placement {
            depth: "outcome".into(),
            start: vec![level("L0")],
            persona: self.tie.clone(),
            ..Default::default()
        };
        let mut asked_depth = false;
        let mut score: BTreeMap<&str, i64> = BTreeMap::new();
        for q in &self.questions {
            let said = given.get(&q.id).and_then(|a| q.answer(a));
            let Some(a) = said.or_else(|| q.answer(&q.default)) else {
                return Err(format!(
                    "placement.json: {} has no answer {}",
                    q.id,
                    quote(&q.default)
                ));
            };
            p.answers.insert(q.id.clone(), a.id.clone());
            if said.is_some() {
                p.given.push(q.id.clone());
                // A reason is something the person said, never a default.
                p.reasons
                    .extend(a.because.clone().filter(|b| !b.is_empty()));
            }
            for (persona, w) in &a.weights {
                *score.entry(persona).or_default() += w;
            }
            if let Some(l) = a.level.as_ref().filter(|l| !l.is_empty()) {
                p.depth = l.clone();
                asked_depth = said.is_some();
            }
            if let Some(t) = a.toolchain.as_ref().filter(|t| !t.is_empty()) {
                p.toolchain = t.clone();
            }
            if a.assistant && !level("L1").is_empty() {
                p.start.push(level("L1"));
            }
        }
        // The highest sum wins; a tie, or no weight at all, goes to the table's tie.
        let sum = |id: &String| score.get(id.as_str()).copied().unwrap_or(0);
        let best = self.personas.keys().map(sum).max().unwrap_or(0);
        let mut top = self
            .personas
            .keys()
            .filter(|id| best > 0 && sum(id) == best);
        if let (Some(one), None) = (top.next(), top.next()) {
            p.persona = one.clone();
        }
        let who = &self.personas[&p.persona];
        p.name = who.name.clone();
        p.entry = who.entry.clone();
        p.path = who.path.clone();
        p.path_title = self.paths.get(&who.path).cloned().unwrap_or_default();
        p.words = who.words.clone();
        p.example = who.example.clone().unwrap_or_default();
        p.note = who.note.clone().unwrap_or_default();
        if let Some(l) = who.level.as_ref().filter(|l| !asked_depth && !l.is_empty()) {
            p.depth = l.clone();
        }
        Ok(p)
    }

    /// The questions as op `place` lists them.
    pub fn questions_view(&self) -> Value {
        self.questions
            .iter()
            .map(|q| {
                let choices: Vec<Value> = q
                    .answers
                    .iter()
                    .map(|a| json!({"id": a.id, "text": a.text}))
                    .collect();
                let mut m = Map::new();
                m.insert("id".into(), json!(q.id));
                m.insert("text".into(), json!(q.text));
                m.insert("choices".into(), json!(choices));
                m.insert("default".into(), json!(q.default));
                Value::Object(m)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_that_is_not_version_1_is_refused() {
        let raw = include_str!("../../vendor/pflow-xyz/placement.json");
        assert!(parse(&raw.replace("\"version\": 1", "\"version\": 2")).is_err());
        assert!(parse("{}").is_err());
    }
}
