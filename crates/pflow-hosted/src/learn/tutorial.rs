//! `tour`: hosted `pflow_tour`'s `tutorial` argument (pflow-xyz
//! `cmd/webserver/mcp_tutorial.go`), four ops that teach pflow as data.
//!
//! ```text
//! place    four questions, and with answers a starting point
//! menu     what can be learned next: the syllabus net's enabled set
//! lesson   one lesson's question, with no answer in it
//! predict  the learner's choice; only now does the engine run and the reveal come back
//! ```
//!
//! Progress is carried by the caller and nothing is stored. There is no
//! linked page offline, so page delivery is refused with what to do instead;
//! every answer comes back in the call.
//!
//! No answer is stored as an answer: a reader takes it from the engine's
//! result, and one the lesson's words were not written for is an error, not a
//! wrong story.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::ontology::{self, Lesson};
use super::place;
use super::syllabus::{Marking, Progress, Syllabus};
use super::{catalog, engines};
use crate::bundle::text::{json as go_json, quote};

/// The one path with lessons so far.
const PATH: &str = "A";
/// The most a person's own words may be (`maxTabNoteBytes`).
const MAX_NOTE_BYTES: usize = 1000;

// ---- the lessons' wording, vendored ----

#[derive(Deserialize)]
struct Say {
    outcome: String,
    model: String,
    math: String,
}

impl Say {
    fn at(&self, depth: &str) -> &str {
        match depth {
            "math" => &self.math,
            "model" => &self.model,
            _ => &self.outcome,
        }
    }
}

#[derive(Deserialize)]
struct Choice {
    id: String,
    text: String,
    /// What the engine's answer reads as when this choice is right.
    value: String,
}

impl Choice {
    fn view(&self) -> Value {
        json!({"id": self.id, "text": self.text})
    }
}

#[derive(Deserialize)]
struct ChangedNet {
    cid: String,
    net: Value,
}

#[derive(Deserialize)]
struct Question {
    text: String,
    reveal: Say,
    #[serde(default)]
    choices: Vec<Choice>,
    #[serde(default)]
    args: Map<String, Value>,
    /// A second call to compare with, when the question is about a change.
    base: Option<Map<String, Value>>,
    /// The answer the reveal's words were written for.
    #[serde(default)]
    expect: String,
    #[serde(default)]
    targets: Vec<String>,
    changed_net: Option<ChangedNet>,
}

#[derive(Deserialize)]
struct Told {
    id: String,
    #[serde(default)]
    tool: String,
    setup: Say,
    simplify: String,
    ask: Question,
    review: Option<Question>,
}

#[derive(Deserialize)]
struct Rung {
    id: String,
    #[serde(rename = "use")]
    uses: String,
}

#[derive(Deserialize)]
struct Taught {
    note: String,
    next_calls: Value,
}

#[derive(Deserialize)]
struct Words {
    lessons: Vec<Told>,
    word_rungs: Vec<Rung>,
    teacher_rules: Vec<String>,
    voice: String,
    place_note: String,
    engine_note: String,
    taught: Taught,
    ops: Vec<String>,
    deliver: Vec<String>,
    fields: Vec<String>,
    depths: Vec<String>,
}

pub(crate) struct State {
    pub syllabus: Syllabus,
    table: &'static place::Table,
    words: Words,
}

pub(crate) fn state() -> Result<&'static State, String> {
    static STATE: OnceLock<Result<State, String>> = OnceLock::new();
    STATE
        .get_or_init(|| {
            let raw = include_str!("../../vendor/pflow-xyz/tutorial_lessons.json");
            Ok(State {
                syllabus: Syllabus::new(ontology::load()?, PATH)?,
                table: place::table()?,
                words: serde_json::from_str(raw)
                    .map_err(|e| format!("tutorial_lessons.json: {e}"))?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

// ---- reading an answer from the engine's result ----

type Facts = BTreeMap<&'static str, String>;

fn number(v: &Value) -> String {
    match v {
        Value::Number(n) => crate::bundle::text::number(n),
        _ => "?".into(),
    }
}

fn names(v: &Value) -> Vec<&str> {
    v.as_array()
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// What the engine's result says about a lesson's question: the value a choice
/// is matched with, and the numbers its words are filled in with. The lesson
/// ids here and in the vendored wording are held to each other by the tests.
fn read(lesson: &str, result: &Value, base: &Value) -> Result<(String, Facts), String> {
    let marking = &result["marking"];
    let enabled = |sep: &str| names(&result["enabled"]).join(sep);
    Ok(match lesson {
        "tokens" => {
            if result["fired"] != true || marking["credit"].is_null() {
                return Err("the sequence did not fire".into());
            }
            let count = number(&marking["credit"]);
            (count.clone(), Facts::from([("count", count)]))
        }
        "enabled" => (enabled("+"), Facts::from([("enabled", enabled(", "))])),
        "weights" => (
            result["fired"].to_string(),
            Facts::from([
                ("beans", number(&marking["beans"])),
                ("cups", number(&marking["cups"])),
                ("enabled", enabled(", ")),
            ]),
        ),
        "conserved" => {
            // Is the plain total of every place one of the invariants found?
            let list = result["p_invariants"]
                .as_array()
                .filter(|l| !l.is_empty())
                .ok_or("no invariant")?;
            let mut facts = Facts::new();
            for inv in list {
                facts.insert(
                    "equation",
                    inv["equation"].as_str().unwrap_or("").to_string(),
                );
                let plain = inv["coefficients"]
                    .as_object()
                    .is_some_and(|c| c.len() == 3 && c.values().all(|v| v.as_f64() == Some(1.0)));
                if plain {
                    facts.insert("value", number(&inv["value"]));
                    return Ok(("fixed".into(), facts));
                }
            }
            ("changes".into(), facts)
        }
        "stuck" => {
            let mut facts = Facts::from([("states", number(&result["states"]))]);
            match result["deadlock_free"].as_bool() {
                Some(true) => ("no".into(), facts),
                Some(false) => {
                    facts.insert("trace", names(&result["witness"]["trace"]).join(", then "));
                    ("yes".into(), facts)
                }
                None => return Err("the search stopped before an answer".into()),
            }
        }
        "bounded" => {
            let verdicts = result["verdicts"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let [v] = verdicts else {
                return Err(format!("{} verdicts", verdicts.len()));
            };
            let mut facts =
                Facts::from([("evidence", v["evidence"].as_str().unwrap_or("").to_string())]);
            match v["status"].as_str() {
                Some("proved") => ("no".into(), facts),
                Some("refuted") => {
                    let ce = &v["counterexample"];
                    facts.insert("items", number(&ce["marking"]["items"]));
                    facts.insert("steps", names(&ce["trace"]).len().to_string());
                    ("yes".into(), facts)
                }
                _ => return Err(format!("the verdict is {}", go_json(&v["status"]))),
            }
        }
        "rates" => {
            // the largest sampled value of `infected` in the two runs
            let peak = |run: &Value| -> Result<f64, String> {
                let list = run["series"]["infected"]
                    .as_array()
                    .filter(|l| !l.is_empty());
                match list {
                    Some(l) if run["truncated"] == false => Ok(l
                        .iter()
                        .map(|v| v.as_f64().unwrap_or(0.0))
                        .fold(f64::NEG_INFINITY, f64::max)),
                    _ => Err("the run did not finish".into()),
                }
            };
            let (after, before) = (peak(result)?, peak(base)?);
            let facts = Facts::from([
                ("before", format!("{before:.1}")),
                ("after", format!("{after:.1}")),
            ]);
            let value = if after - before > 0.05 {
                "up"
            } else if before - after > 0.05 {
                "down"
            } else {
                "same"
            };
            (value.into(), facts)
        }
        other => return Err(format!("no reader for lesson {other}")),
    })
}

fn run_engine(tool: &str, args: &Value) -> Result<Value, String> {
    match tool {
        "pflow_fire" => engines::fire(args),
        "pflow_reachability" => engines::reachability(args),
        "pflow_simulate" => engines::simulate(args),
        "pflow_info" => crate::info::run(args),
        "pflow_invariants" => crate::invariants::run(args),
        "pflow_verify" => crate::verify::run(args),
        other => Err(format!("no engine for {other}")),
    }
}

fn fill(text: &str, facts: &Facts) -> String {
    facts.iter().fold(text.to_string(), |t, (k, v)| {
        t.replace(&format!("{{{k}}}"), v)
    })
}

/// Names the idea in passing, which is the next rung's term. Its definition is
/// written with formulas, so it is quoted only at the math depth.
fn word_for(l: &Lesson, depth: &str) -> String {
    let name = l.teaches.label.to_lowercase();
    match depth {
        "math" => {
            let def = &l.teaches.definition;
            let first = def.split_once(". ").map_or(def.as_str(), |(a, _)| a);
            format!(
                "{}: {}.",
                l.teaches.label,
                first.strip_suffix('.').unwrap_or(first)
            )
        }
        "model" => format!("The word for it is {name}."),
        _ => format!("People who work with these models call it: {name}."),
    }
}

// ---- the call ----

fn one_of(
    field: &str,
    v: Option<&Value>,
    allowed: &[String],
    fallback: &str,
) -> Result<String, String> {
    match v {
        None | Some(Value::Null) => Ok(fallback.to_string()),
        Some(v) => match v.as_str().filter(|s| allowed.iter().any(|a| a == s)) {
            Some(s) => Ok(s.to_string()),
            None => Err(format!("{field}: one of {}", allowed.join(", "))),
        },
    }
}

struct Call<'a> {
    st: &'static State,
    input: &'a Map<String, Value>,
    depth: String,
    words: String,
}

/// Hosted `pflow_tour` with its `tutorial` argument.
pub(crate) fn run(args: &Value) -> Result<Value, String> {
    let empty = Map::new();
    let args = args.as_object().unwrap_or(&empty);
    if let Some(k) = args.keys().find(|k| *k != "tutorial") {
        return Err(format!("pflow_tour: {k}: tutorial goes alone. steps and action drive a linked page's own tour; the tutorial's page is tutorial.tab"));
    }
    let Some(Value::Object(input)) = args.get("tutorial") else {
        return Err(r#"tutorial: an object such as {"op":"menu"}; op is one of place, menu, lesson, predict"#.into());
    };
    let st = state()?;
    let w = &st.words;
    if let Some(k) = input.keys().find(|k| !w.fields.contains(k)) {
        return Err(format!(
            "tutorial: no field {} (it takes {})",
            quote(k),
            w.fields.join(", ")
        ));
    }
    let op = one_of("tutorial.op", input.get("op"), &w.ops, "menu")?;
    let deliver = one_of("tutorial.deliver", input.get("deliver"), &w.deliver, "auto")?;
    let depth = one_of("tutorial.depth", input.get("depth"), &w.depths, "outcome")?;
    let rungs: Vec<String> = w.word_rungs.iter().map(|r| r.id.clone()).collect();
    let words = one_of("tutorial.words", input.get("words"), &rungs, "plain")?;
    let mut c = Call {
        st,
        input,
        depth,
        words,
    };
    c.check_path()?;
    if deliver == "page" {
        if op != "lesson" && op != "predict" {
            return Err(format!(
                "tutorial.deliver: {op} returns data only; page delivery is for lesson and predict"
            ));
        }
        // Refused before the engine runs, as the hosted server refuses a
        // caller with no page.
        return Err(format!("tutorial.deliver: page delivery needs a pflow.xyz page linked to the server, and this one runs offline with none. Leave deliver out and {op} answers with the same words and steps as data. To see it on a page, call pflow_tour at https://pflow.xyz/mcp, signed in, with the same tutorial argument"));
    }
    let at = c.progress()?;
    match op.as_str() {
        "place" => c.place(&at),
        "lesson" => c.lesson(&at),
        "predict" => c.predict(&at),
        _ => c.envelope(&at, Map::new()),
    }
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

impl Call<'_> {
    fn text(&self, key: &str) -> &str {
        self.input.get(key).and_then(Value::as_str).unwrap_or("")
    }

    fn given(&self, key: &str) -> Option<&Value> {
        self.input.get(key).filter(|v| !v.is_null())
    }

    fn check_path(&self) -> Result<(), String> {
        if self.given("path").is_none() {
            return Ok(());
        }
        let path = self.text("path");
        let here = &self.st.syllabus.path;
        let slug = |s: &str| s.to_lowercase().replace(' ', "-");
        if path == here.id || slug(path) == slug(&here.label) {
            return Ok(());
        }
        let runs = format!(
            "path {} ({}) is the one that runs: leave path out to take it",
            here.id, here.label
        );
        Err(match self.st.table.paths.get(path) {
            Some(title) => {
                format!("tutorial.path: path {path} ({title}) has no lessons here yet; {runs}")
            }
            None => format!("tutorial.path: no path {}; {runs}", quote(path)),
        })
    }

    /// The marking the caller carries.
    fn progress(&self) -> Result<Marking, String> {
        let s = &self.st.syllabus;
        let mut p = Progress::default();
        if let Some(v) = self.given("progress") {
            let m = v.as_object().ok_or("tutorial.progress: the progress object an earlier answer returned, or leave it out to start")?;
            if let Some(k) = m
                .keys()
                .find(|k| !matches!(k.as_str(), "syllabus" | "learned" | "shaky"))
            {
                return Err(format!(
                    "tutorial.progress: no field {} (it takes syllabus, learned, shaky)",
                    quote(k)
                ));
            }
            if let Some(cid) = m
                .get("syllabus")
                .filter(|c| !c.is_null() && c.as_str() != Some(&s.cid))
            {
                let said: String = cid
                    .as_str()
                    .map_or_else(|| go_json(cid), String::from)
                    .chars()
                    .take(80)
                    .collect();
                return Err(format!("tutorial.progress: this server does not run syllabus {said}; the current one is {}. Lesson ids carry over: send the same learned and shaky lists with that syllabus", s.cid));
            }
            for (key, into) in [("learned", &mut p.learned), ("shaky", &mut p.shaky)] {
                if let Some(list) = m.get(key).filter(|l| !l.is_null()) {
                    *into = engines::string_list(Some(list), &format!("tutorial.progress.{key}"))?;
                }
            }
        }
        s.at(&p).map_err(|e| format!("tutorial.{e}"))
    }

    /// What every op returns: where the learner stands, by the engine, and the
    /// teacher's packet; `more` is the op's own part.
    fn envelope(&self, m: &Marking, more: Map<String, Value>) -> Result<Value, String> {
        let s = &self.st.syllabus;
        let next = s.next(m);
        let entry = |l: &&Lesson| {
            json!({
                "lesson": l.id, "title": l.label, "teaches": l.teaches.iri, "payoff": l.payoff,
                "kind": if l.free() { "free" } else { "choice" }, "minutes": l.minutes,
            })
        };
        let blocked: Vec<Value> = s
            .lessons
            .iter()
            .filter_map(|l| {
                Some(json!({"lesson": l.id, "title": l.label, "needs": next.blocked.get(&l.id)?}))
            })
            .collect();
        let held = |place: String| m.get(&place).copied().unwrap_or(0) > 0;
        let mut stop =
            "Stopping is always fine: nothing is stored and nothing is graded.".to_string();
        let mut levels = vec![];
        for lv in &s.levels {
            let reached = held(format!("reached.{}", lv.id));
            let mut row = json!({"level": lv.id, "name": lv.label, "means": lv.definition, "reached": reached});
            if reached {
                stop = format!("{} ({}) is reached, so this is a good place to stop. Keeping progress is enough to carry on another day.", lv.label, lv.id);
            } else {
                let needs: Vec<&str> = s
                    .lessons_of(&lv.id)
                    .into_iter()
                    .filter(|id| !held(format!("knows.{id}")))
                    .collect();
                row["needs"] = json!(needs);
            }
            levels.push(row);
        }
        let p = s.progress(m);
        let mut out = more;
        out.insert(
            "tutorial".into(),
            json!({
                "path": s.path.id, "path_title": s.path.label,
                "syllabus": s.cid, "seal": pflow_tokenmodel::SEAL_VERSION,
                "progress": {"syllabus": s.cid, "learned": p.learned, "shaky": p.shaky},
                "progress_cid": s.state_cid(m)?,
                "enabled": next.open.iter().map(entry).collect::<Vec<_>>(),
                "review": next.review.iter().map(entry).collect::<Vec<_>>(),
                "blocked": blocked, "levels": levels, "stop_here_if": stop,
            }),
        );
        out.insert("teacher".into(), self.teacher());
        Ok(Value::Object(out))
    }

    fn teacher(&self) -> Value {
        let w = &self.st.words;
        let i = w
            .word_rungs
            .iter()
            .position(|r| r.id == self.words)
            .unwrap_or(0);
        let mut t = json!({
            "voice": w.voice, "words": self.words, "words_use": w.word_rungs[i].uses,
            "depth": self.depth, "rules": w.teacher_rules,
        });
        if let Some(next) = w.word_rungs.get(i + 1) {
            t["next_rung"] = json!(next.uses);
        }
        t
    }

    fn place(&mut self, at: &Marking) -> Result<Value, String> {
        let table = self.st.table;
        let given = match self.given("answers") {
            None => {
                return self.envelope(at, object(json!({
                    "questions": table.questions_view(), "note": self.st.words.place_note,
                })))
            }
            Some(Value::String(s)) => table.parse_fragment(s).map_err(|e| format!("tutorial.{e}"))?,
            Some(Value::Object(m)) => m
                .iter()
                .map(|(k, a)| match a.as_str() {
                    Some(a) => Ok((k.clone(), a.to_string())),
                    None => Err(format!("tutorial.answers.{k}: the id of one of the answers, as text")),
                })
                .collect::<Result<_, _>>()?,
            Some(_) => {
                return Err(r#"tutorial.answers: an object such as {"goal":"workflow"}, or a link's fragment as text"#.into())
            }
        };
        let p = table.place(&given).map_err(|e| format!("tutorial.{e}"))?;
        // What the person asked for, unless this call names another depth or rung.
        if self.given("depth").is_none() {
            self.depth = p.depth.clone();
        }
        if self.given("words").is_none() {
            self.words = p.words.clone();
        }
        let mut more = object(json!({"placement": p.view()}));
        let s = &self.st.syllabus;
        // Someone who starts past Explore is offered its lessons as challenges:
        // one prediction each, no lesson first.
        if p.entry != "L0" {
            more.insert("offered_challenges".into(), json!(s.lessons_of("L0")));
        }
        if p.path != s.path.id {
            more.insert("path_note".into(), json!(format!(
                "Path {} ({}) has no lessons here yet. Path {} ({}) is the one that runs, and it is where these answers start.",
                p.path, p.path_title, s.path.id, s.path.label
            )));
        }
        self.envelope(at, more)
    }

    /// The lesson a call names, if the syllabus lets it happen now, and
    /// whether it is a review.
    fn pick(&self, at: &Marking) -> Result<(&'static Lesson, &'static Told, bool), String> {
        let s = &self.st.syllabus;
        let id = self.text("lesson");
        let told = self.st.words.lessons.iter().find(|t| t.id == id);
        let (Some(l), Some(told)) = (s.lesson(id), told) else {
            return Err(format!(
                "tutorial.lesson: no lesson {}; the lessons are {}",
                quote(id),
                s.ids()
            ));
        };
        let next = s.next(at);
        if next.open.iter().any(|x| x.id == id) {
            return Ok((l, told, false));
        }
        if next.review.iter().any(|x| x.id == id) {
            return Ok((l, told, true));
        }
        if let Some(needs) = next.blocked.get(id).filter(|n| !n.is_empty()) {
            return Err(format!("tutorial.lesson: {id} builds on {}. Someone who knows those already can skip ahead: predict on each is a challenge, one question with no lesson first", needs.join(", ")));
        }
        let open: Vec<&str> = next.open.iter().map(|l| l.id.as_str()).collect();
        Err(if open.is_empty() {
            format!("tutorial.lesson: {id} is done, and so is every other lesson; op menu shows the whole path, and progress left out starts it again")
        } else {
            format!(
                "tutorial.lesson: {id} is done; the lessons that can come next are {}",
                open.join(", ")
            )
        })
    }

    fn question(told: &'static Told, review: bool) -> &'static Question {
        told.review.as_ref().filter(|_| review).unwrap_or(&told.ask)
    }

    /// The net a question is about, and its CID: the lesson's catalog net, with
    /// the one change a review makes.
    fn net_of(l: &Lesson, q: &Question) -> Result<(Value, String), String> {
        match &q.changed_net {
            Some(c) => Ok((c.net.clone(), c.cid.clone())),
            None => catalog::net_by_cid(&l.cid)
                .map(|net| (net, l.cid.clone()))
                .ok_or_else(|| format!("the catalog has no net {} for lesson {}", l.cid, l.id)),
        }
    }

    /// A lesson as a learner meets it: everything but the answer.
    fn lesson_out(&self, l: &Lesson, told: &'static Told, review: bool) -> Result<Value, String> {
        let q = Self::question(told, review);
        let mut out = json!({
            "lesson": l.id, "title": l.label, "payoff": l.payoff, "review": review,
            "teaches": {"iri": l.teaches.iri, "label": l.teaches.label},
            "book_chapter": l.chapter,
            "setup": [told.setup.at(&self.depth)],
            "simplifications": [told.simplify],
        });
        if l.free() {
            out["question"] = json!({"id": l.id, "kind": "free", "text": q.text});
            return Ok(out);
        }
        let id = if review {
            format!("{}.review", l.id)
        } else {
            l.id.clone()
        };
        let choices: Vec<Value> = q.choices.iter().map(Choice::view).collect();
        out["question"] = json!({"id": id, "kind": "choice", "text": q.text, "choices": choices});
        let (net, cid) = Self::net_of(l, q)?;
        out["net"] = json!({"cid": cid, "net": net});
        if cid == l.cid {
            // A catalog net opens by its CID; a changed one is only in this answer.
            out["net"]["open"] = json!(format!("https://pflow.xyz/?cid={cid}"));
        }
        Ok(out)
    }

    fn lesson(&self, at: &Marking) -> Result<Value, String> {
        let (l, told, review) = self.pick(at)?;
        self.envelope(
            at,
            object(json!({"lesson": self.lesson_out(l, told, review)?})),
        )
    }

    /// Runs the lesson's engine call and reads the answer from its result.
    fn answer(
        &self,
        l: &Lesson,
        told: &'static Told,
        q: &'static Question,
    ) -> Result<(&'static Choice, Facts, Value), String> {
        let (net, _) = Self::net_of(l, q)?;
        let ask = |extra: &Map<String, Value>| -> Result<(Value, Value), String> {
            let mut args = extra.clone();
            args.insert("net".into(), net.clone());
            let args = Value::Object(args);
            let result = run_engine(&told.tool, &args)?;
            Ok((args, result))
        };
        let (args, result) = ask(&q.args)?;
        let mut engine = json!({
            "tool": told.tool, "args": args, "result": result,
            "engine_version": concat!("pflow-rs ", env!("CARGO_PKG_VERSION")),
        });
        if told.tool == "pflow_simulate" {
            engine["note"] = json!(self.st.words.engine_note);
        }
        let mut base = Value::Null;
        if let Some(b) = &q.base {
            let (args, result) = ask(b)?;
            engine["compared_with"] = json!({"args": args, "result": result});
            base = result;
        }
        let (value, facts) =
            read(&l.id, &result, &base).map_err(|e| format!("lesson {}: {e}", l.id))?;
        match q.choices.iter().find(|c| c.value == value && value == q.expect) {
            Some(right) => Ok((right, facts, engine)),
            None => Err(format!("lesson {}: the engine answers {}, which this lesson was not written for; the other lessons are not affected", l.id, quote(&value))),
        }
    }

    fn predict(&self, at: &Marking) -> Result<Value, String> {
        let (l, told, review) = self.pick(at)?;
        let q = Self::question(told, review);
        let said = self.text("prediction").trim();
        if l.free() {
            if said.is_empty() || said.len() > MAX_NOTE_BYTES {
                return Err(format!(
                    "tutorial.prediction: the person's own words, up to {MAX_NOTE_BYTES} bytes: {}",
                    q.text
                ));
            }
            return self.taught(at, l, told, q);
        }
        let Some(guess) = q
            .choices
            .iter()
            .find(|c| c.id.to_lowercase() == said.to_lowercase())
        else {
            let ids: Vec<&str> = q.choices.iter().map(|c| c.id.as_str()).collect();
            return Err(format!(
                "tutorial.prediction: one of {}, the choices of this question: {}",
                ids.join(", "),
                q.text
            ));
        };
        let (right, facts, engine) = self.answer(l, told, q)?;
        let hit = right.id == guess.id;
        let outcome = if hit { "hit" } else { "miss" };
        let s = &self.st.syllabus;
        let (after, fired) = match (review, hit) {
            (false, _) => s.fire(at, &format!("learn.{}.{outcome}", l.id))?,
            (true, true) => s.fire(at, &format!("review.{}", l.id))?,
            (true, false) => (at.clone(), vec![]),
        };
        let opening = if hit {
            format!("The guess was: {}. The engine agrees.", guess.text)
        } else {
            format!(
                "The guess was: {}. The engine says: {}. That gap is the interesting part.",
                guess.text, right.text
            )
        };
        let mut reveal = json!({"say": fill(q.reveal.at(&self.depth), &facts)});
        if self.depth != "outcome" {
            // at the outcome level a page has no canvas to point at
            reveal["type"] = json!("highlight");
            reveal["targets"] = json!(q.targets);
        }
        let steps = json!([{"say": opening}, reveal, {"say": word_for(l, &self.depth)}]);
        let mut more = object(json!({
            "lesson": self.lesson_out(l, told, review)?, "engine": engine, "outcome": outcome, "fired": fired,
            "prediction": guess.view(), "answer": right.view(), "tour": tour(&l.label, steps),
        }));
        if !hit {
            more.insert("note".into(), json!(if review {
                format!("\"{}\" stays open for review, and can be tried again at any time.", l.label)
            } else {
                format!("A miss is not a mark against anyone. \"{}\" is now offered for review: op lesson on {} asks about the same system with one change.", l.label, l.id)
            }));
        }
        self.envelope(&after, more)
    }

    /// Records a lesson nothing can check: the person's own system.
    fn taught(
        &self,
        at: &Marking,
        l: &Lesson,
        told: &'static Told,
        q: &Question,
    ) -> Result<Value, String> {
        let (after, fired) = self
            .st
            .syllabus
            .fire(at, &format!("learn.{}.taught", l.id))?;
        let t = &self.st.words.taught;
        self.envelope(
            &after,
            object(json!({
                "lesson": self.lesson_out(l, told, false)?, "outcome": "taught", "fired": fired,
                "note": t.note, "next_calls": t.next_calls,
                "tour": tour(&l.label, json!([{"say": q.reveal.at(&self.depth)}])),
            })),
        )
    }
}

/// The reveal as a tour, always in the answer: there is no page here to push it to.
fn tour(title: &str, steps: Value) -> Value {
    json!({"title": title, "steps": steps, "delivered": "inline"})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ontology says which lessons there are and in what order, the
    /// vendored wording what each asks, and [`read`] how its answer is read.
    #[test]
    fn the_lessons_the_wording_and_the_readers_are_one_list() {
        let st = state().unwrap();
        let told: Vec<&str> = st.words.lessons.iter().map(|t| t.id.as_str()).collect();
        let listed: Vec<&str> = st.syllabus.lessons.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(told, listed);
        for (l, t) in st.syllabus.lessons.iter().zip(&st.words.lessons) {
            assert_eq!(l.free(), t.tool.is_empty(), "{}", l.id);
            assert_eq!(l.free(), t.review.is_none(), "{}", l.id);
            if !l.free() {
                let e = read(&l.id, &json!({}), &json!({}))
                    .err()
                    .unwrap_or_default();
                assert!(!e.contains("no reader"), "{e}");
            }
        }
    }

    /// An answer the words were not written for is an error, not a story.
    #[test]
    fn a_result_the_lesson_was_not_written_for_is_refused() {
        assert!(read("tokens", &json!({"fired": false}), &Value::Null).is_err());
        assert!(read("stuck", &json!({"deadlock_free": "unknown"}), &Value::Null).is_err());
        assert!(read(
            "bounded",
            &json!({"verdicts": [{"status": "unknown"}]}),
            &Value::Null
        )
        .is_err());
        assert!(read("rates", &json!({"truncated": true}), &json!({})).is_err());
    }
}
