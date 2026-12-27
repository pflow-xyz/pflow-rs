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
use super::{catalog, engines, lean};
use crate::bundle::text::{json as go_json, quote};

/// The path a call is on when neither it nor its progress names one.
const PATH: &str = "A";
/// What a path is still waiting for. The server keeps this sentence in its Go
/// code (`tutorialPathNotes`) and not in the vendored wording, so it is held
/// here by the recorded answers alone.
const NOT_HERE_YET: &[(&str, &str)] = &[(
    "B",
    "Two more lessons belong on this path and are not here yet: making a contract's code from the model, and checking that the code conforms to it. They run on your own machine, so they wait for a package with a pinned version. Until then nothing on this path says anything about a contract's code, only about its model.",
)];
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

/// A second engine call made of the first one's result.
#[derive(Deserialize)]
struct Second {
    /// What the answer calls it.
    #[serde(rename = "as")]
    named: String,
    tool: String,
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
    /// A second call that replays what the first one found.
    second: Option<Second>,
    /// The answer the reveal's words were written for.
    #[serde(default)]
    expect: String,
    #[serde(default)]
    targets: Vec<String>,
    changed_net: Option<ChangedNet>,
    /// The composition `changed_net` is the flat net of.
    changed_bundle: Option<Value>,
}

#[derive(Deserialize)]
struct Told {
    id: String,
    /// None for the lesson nothing checks.
    tool: Option<String>,
    /// The composition, for a lesson whose tool reads one.
    bundle: Option<Value>,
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
    /// Every path with lessons, in the ontology's order.
    pub paths: Vec<Syllabus>,
    table: &'static place::Table,
    words: Words,
}

impl State {
    /// A path by its id, or its title with or without spaces.
    fn path(&self, name: &str) -> Option<&Syllabus> {
        let slug = |s: &str| s.to_lowercase().replace(' ', "-");
        let named = |s: &&Syllabus| s.path.id == name || slug(&s.path.label) == slug(name);
        self.paths.iter().find(named)
    }

    pub fn by_cid(&self, cid: &str) -> Option<&Syllabus> {
        self.paths.iter().find(|s| s.cid == cid)
    }

    /// `A (First verdict), B (Contracts), …`
    fn titles(&self) -> String {
        let title = |s: &Syllabus| format!("{} ({})", s.path.id, s.path.label);
        self.paths.iter().map(title).collect::<Vec<_>>().join(", ")
    }
}

pub(crate) fn state() -> Result<&'static State, String> {
    static STATE: OnceLock<Result<State, String>> = OnceLock::new();
    STATE
        .get_or_init(|| {
            let raw = include_str!("../../vendor/pflow-xyz/tutorial_lessons.json");
            let cat = ontology::load()?;
            let taught = |p: &&ontology::Path| cat.lessons.iter().any(|l| l.paths.contains(&p.id));
            Ok(State {
                paths: cat
                    .paths
                    .iter()
                    .filter(taught)
                    .map(|p| Syllabus::new(cat, &p.id))
                    .collect::<Result<_, _>>()?,
                table: place::table()?,
                words: serde_json::from_str(raw)
                    .map_err(|e| format!("tutorial_lessons.json: {e}"))?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

// ---- reading an answer from the engine's result ----

type Facts = BTreeMap<String, String>;
/// What a reader makes of a result: the value a choice is matched with, and
/// the facts its words are filled in with.
type Read = Result<(String, Facts), String>;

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

/// Every place of a marking, by its id.
fn counts(marking: &Value) -> Facts {
    let entry = |(id, n): (&String, &Value)| (id.clone(), number(n));
    marking
        .as_object()
        .map(|m| m.iter().map(entry).collect())
        .unwrap_or_default()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// The one element of a list, or how many there are of `what`.
fn only<'a>(list: &'a Value, what: &str) -> Result<&'a Value, String> {
    match list.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        [one] => Ok(one),
        other => Err(format!("{} {what}", other.len())),
    }
}

/// Is the plain total of every place one of the invariants found?
fn read_total(result: &Value) -> Read {
    let list = result["p_invariants"]
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or("no invariant")?;
    let mut facts = Facts::new();
    for inv in list {
        facts.insert("equation".into(), text(&inv["equation"]));
        let plain = inv["coefficients"]
            .as_object()
            .is_some_and(|c| c.len() == 3 && c.values().all(|v| v.as_f64() == Some(1.0)));
        if plain {
            facts.insert("value".into(), number(&inv["value"]));
            return Ok(("fixed".into(), facts));
        }
    }
    Ok(("changes".into(), facts))
}

/// Can the net get stuck, by the reachability search?
fn read_stuck(result: &Value) -> Read {
    let mut facts = Facts::from([("states".into(), number(&result["states"]))]);
    match result["deadlock_free"].as_bool() {
        Some(true) => Ok(("no".into(), facts)),
        Some(false) => {
            let trace = names(&result["witness"]["trace"]).join(", then ");
            facts.insert("trace".into(), trace);
            Ok(("yes".into(), facts))
        }
        None => Err("the search stopped before an answer".into()),
    }
}

/// Can the one property be broken? "no" when it is proved.
fn read_holds(result: &Value) -> Read {
    let v = only(&result["verdicts"], "verdicts")?;
    let ce = &v["counterexample"];
    let mut facts = counts(&ce["marking"]);
    facts.insert("evidence".into(), text(&v["evidence"]));
    match v["status"].as_str() {
        Some("proved") => Ok(("no".into(), facts)),
        Some("refuted") => {
            let trace = names(&ce["trace"]);
            facts.insert("steps".into(), trace.len().to_string());
            facts.insert("trace".into(), trace.join(", then "));
            Ok(("yes".into(), facts))
        }
        _ => Err(format!("the verdict is {}", go_json(&v["status"]))),
    }
}

/// The verdict as the engine words it.
fn read_verdict(result: &Value) -> Read {
    let v = only(&result["verdicts"], "verdicts")?;
    let facts = Facts::from([
        ("states".into(), number(&result["state_count"])),
        ("method".into(), text(&v["method"])),
        ("evidence".into(), text(&v["evidence"])),
    ]);
    Ok((text(&v["status"]), facts))
}

/// Compares the largest sampled value of `infected` in the two runs.
fn read_peak(result: &Value, base: &Value) -> Read {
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
    Ok(moved(peak(base)?, peak(result)?, 0.05))
}

/// Up, down or the same, with both numbers to one decimal.
fn moved(before: f64, after: f64, least: f64) -> (String, Facts) {
    let facts = Facts::from([
        ("before".into(), format!("{before:.1}")),
        ("after".into(), format!("{after:.1}")),
    ]);
    let value = if after - before > least {
        "up"
    } else if before - after > least {
        "down"
    } else {
        "same"
    };
    (value.into(), facts)
}

/// Do two orders of the same steps end in the same marking?
fn read_same_end(result: &Value, other: &Value) -> Read {
    if result["fired"] != true || other["fired"] != true {
        return Err("an order of steps did not run".into());
    }
    let same = result["marking"] == other["marking"];
    let value = if same { "same" } else { "different" };
    Ok((value.into(), counts(&result["marking"])))
}

/// How many are in one place of the marking a script on a composition ends in.
fn read_parts(result: &Value, place: &str) -> Read {
    let facts = counts(&result["final_marking"]);
    match facts.get(place) {
        Some(n) if result["completed"] == true => Ok((n.clone(), facts)),
        _ => Err("the script did not run to its end".into()),
    }
}

/// The two schemas an `E_SCHEMA_MISMATCH` message quotes: `"a" vs "b"`.
fn schemas_differ(message: &str) -> Option<(&str, &str)> {
    let (before, after) = message.split_once("\" vs \"")?;
    let from = before.rsplit('"').next()?;
    let (to, _) = after.split_once('"')?;
    Some((from, to))
}

/// The verdict on joining to one port, among all the candidates.
fn read_join(result: &Value, subnet: &str, port: &str) -> Read {
    let missing = || format!("no verdict on joining to {subnet}:{port}");
    let candidates = result["candidates"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let c = candidates
        .iter()
        .find(|c| c["ref"]["subnet"] == subnet && c["ref"]["port"] == port)
        .ok_or_else(missing)?;
    let mut facts = Facts::from([
        ("legal".into(), number(&result["lit"])),
        ("asked".into(), candidates.len().to_string()),
    ]);
    if c["ok"] == true {
        return Ok(("ok".into(), facts));
    }
    let error = &c["tried"][0]["verdict"]["errors"][0];
    let code = error["code"].as_str().ok_or_else(missing)?.to_string();
    facts.insert("code".into(), code.clone());
    if let Some((from, to)) = schemas_differ(error["message"].as_str().unwrap_or("")) {
        facts.insert("from".into(), from.into());
        facts.insert("to".into(), to.into());
    }
    Ok((code, facts))
}

/// Compares one place at the end of two scenarios.
fn read_what_if(result: &Value, place: &str) -> Read {
    let table = &result["table"];
    let at = names(&table["columns"]).iter().position(|c| *c == place);
    match (at, table["rows"].as_array().map(Vec::as_slice)) {
        (Some(at), Some([before, after])) => {
            let value = |row: &Value| row[at].as_f64().unwrap_or(0.0);
            Ok(moved(value(before), value(after), 0.5))
        }
        _ => Err(format!("no two scenarios for {place}")),
    }
}

/// The steps of a counterexample, as the arguments that fire them again.
fn replay(result: &Value) -> Result<Map<String, Value>, String> {
    let v = &result["verdicts"][0];
    let trace = &v["counterexample"]["trace"];
    if v["status"] != "refuted" || names(trace).is_empty() {
        return Err(format!(
            "the verdict is {}, with no steps to replay",
            text(&v["status"])
        ));
    }
    Ok(Map::from_iter([("sequence".into(), trace.clone())]))
}

/// The facts of a counterexample that does replay.
fn replay_facts(result: &Value, replayed: &Value) -> Result<Facts, String> {
    let (_, facts) = read_holds(result)?;
    if replayed["fired"] != true {
        return Err("the counterexample does not replay".into());
    }
    Ok(facts)
}

/// Are two seeded runs the same run?
fn read_same_run(result: &Value, other: &Value) -> Read {
    let mean = |run: &Value| {
        let f = run["metrics"]["mean"]["bikes_done"].as_f64().unwrap_or(0.0);
        format!("{f:.2}")
    };
    if result["series"].is_null() {
        return Err("the run has no series".into());
    }
    let same = result["series"] == other["series"];
    let facts = Facts::from([
        ("first".into(), mean(result)),
        ("second".into(), mean(other)),
    ]);
    Ok(((if same { "same" } else { "different" }).into(), facts))
}

/// What this server can truly say about a Lean file: that Lean did not read it
/// here, and, when it is the same to the byte as one Lean did accept, where
/// that one is.
fn lean_said(result: &Value) -> Result<Facts, String> {
    // Lean never runs here, so the other states of a check cannot occur.
    if result["checked"] != "skipped" {
        return Err(format!(
            "the Lean check says {}",
            go_json(&result["checked"])
        ));
    }
    let mut said =
        "Lean did not read this file on this server, so nothing in it counts as proved here."
            .to_string();
    if let Some(kept) = lean::kept_certificate(result["lean_source"].as_str().unwrap_or("")) {
        said += &format!(" A copy that Lean did accept, the same to the byte, is kept at https://pflow.xyz/{kept}.");
    }
    Ok(Facts::from([("lean".into(), said)]))
}

/// How much of the state space a proof lists.
fn read_listed(result: &Value) -> Read {
    let mut facts = lean_said(result)?;
    let p = only(&result["properties"], "properties")?;
    let certificate = text(&p["certificate"]);
    facts.insert("certificate".into(), certificate.clone());
    facts.insert("statement".into(), text(&p["statement"]));
    match certificate.as_str() {
        "p-invariant" => Ok(("none".into(), facts)),
        "exhaustive" => Ok(("all".into(), facts)),
        _ => Err(format!("the certificate is {}", quote(&certificate))),
    }
}

/// What the file claims about the property, once Lean accepts it.
fn read_claim(result: &Value) -> Read {
    let mut facts = lean_said(result)?;
    let p = only(&result["properties"], "properties")?;
    facts.insert("steps".into(), names(&p["trace"]).join(", then "));
    facts.extend(counts(&p["marking"]));
    let status = match p["status"].as_str() {
        Some("unchecked") => text(&p["if_lean_passes"]),
        _ => text(&p["status"]),
    };
    Ok((status, facts))
}

/// Which of some one-or-none places hold their token.
fn read_held(result: &Value, places: &[&str]) -> Read {
    if result["fired"] != true {
        return Err("the sequence did not run".into());
    }
    let mut facts = counts(&result["marking"]);
    let mut held = vec![];
    for p in places {
        match facts.get(*p).map(String::as_str) {
            Some("0") => {}
            Some("1") => held.push(*p),
            n => return Err(format!("{p} holds {}", quote(n.unwrap_or("")))),
        }
    }
    facts.insert("enabled".into(), names(&result["enabled"]).join(", "));
    facts.insert("held".into(), held.join(" and "));
    Ok((held.join("+"), facts))
}

/// Can a step ever happen?
fn read_heard(result: &Value, step: &str) -> Read {
    if result["complete"] != true {
        return Err("the search stopped before an answer".into());
    }
    let dead = names(&result["dead_transitions"]);
    let facts = Facts::from([
        ("states".into(), number(&result["states"])),
        ("dead".into(), dead.join(" and ")),
    ]);
    let value = if dead.contains(&step) {
        "never"
    } else {
        "heard"
    };
    Ok((value.into(), facts))
}

/// Where the song is: the places a bar of it can be in.
const SONG: &[&str] = &[
    "ready",
    "bar0",
    "bar2",
    "bar4",
    "bar6",
    "bar7",
    "bar9",
    "before_arrangement_close",
    "before_section_outro",
    "in_section_outro",
];

/// What the engine's result says about a lesson's question; `second` is the
/// result of its other call, when it makes one. The lesson ids here and in the
/// vendored wording are held to each other by the tests.
fn read(lesson: &str, review: bool, result: &Value, second: &Value) -> Read {
    let enabled = |sep: &str| names(&result["enabled"]).join(sep);
    match lesson {
        "tokens" => match &result["marking"]["credit"] {
            credit if result["fired"] == true && !credit.is_null() => {
                let count = number(credit);
                Ok((count.clone(), Facts::from([("count".into(), count)])))
            }
            _ => Err("the sequence did not fire".into()),
        },
        "enabled" => {
            let facts = Facts::from([("enabled".into(), enabled(", "))]);
            Ok((enabled("+"), facts))
        }
        "weights" | "guard" => {
            let mut facts = counts(&result["marking"]);
            facts.insert("enabled".into(), enabled(", "));
            Ok((result["fired"].to_string(), facts))
        }
        "conserved" => read_total(result),
        "stuck" | "song-loop" => read_stuck(result),
        "bounded" | "supply" | "song-turns" => read_holds(result),
        "rates" => read_peak(result, second),
        "classroom" => read_same_end(result, second),
        "failure" if review => {
            let (n, facts) = read_parts(result, "payment/customer")?;
            Ok(((if n == "0" { "no" } else { "yes" }).into(), facts))
        }
        "compose" | "failure" => read_parts(result, "workers/available"),
        "legal-links" if review => read_join(result, "orders2", "in"),
        "legal-links" => read_join(result, "payment", "account:customer"),
        "what-if" => read_what_if(result, "bikes_done"),
        "verdicts" => read_verdict(result),
        "counterexample" if review => {
            let mut facts = replay_facts(result, second)?;
            let eating = number(&second["marking"]["a_eating"]);
            let value = if eating == "1" { "yes" } else { "no" };
            facts.insert("eating".into(), eating);
            Ok((value.into(), facts))
        }
        "counterexample" => {
            let facts = replay_facts(result, second)?;
            let stuck = names(&second["enabled"]).is_empty();
            Ok(((if stuck { "nothing" } else { "something" }).into(), facts))
        }
        "reproduce" => read_same_run(result, second),
        "lean" if review => read_claim(result),
        "lean" => read_listed(result),
        "song-position" => read_held(result, SONG),
        "song-parts" => read_held(result, &["A_kick", "A_bass", "B_bass"]),
        "song-unheard" => read_heard(result, "to_section_outro"),
        other => Err(format!("no reader for lesson {other}")),
    }
}

fn run_engine(tool: &str, args: &Value) -> Result<Value, String> {
    match tool {
        "pflow_fire" => engines::fire(args),
        "pflow_reachability" => engines::reachability(args),
        "pflow_simulate" => engines::simulate(args),
        "pflow_ssa" => engines::ssa(args),
        "pflow_lean" => lean::run(args),
        "pflow_info" => crate::info::run(args),
        "pflow_invariants" => crate::invariants::run(args),
        "pflow_verify" => engines::verify(args),
        "pflow_what_if" => crate::what_if::run(args),
        "pflow_bundle_run" => crate::bundle::call("bundle_run", args),
        "pflow_bundle_candidates" => crate::bundle::call("bundle_candidates", args),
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
    let label = &l.teaches.label;
    let name = if *label == label.to_uppercase() {
        label.clone() // an abbreviation, such as SSA
    } else {
        label.to_lowercase()
    };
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
    /// Of the path this call is on.
    syllabus: &'static Syllabus,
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
        syllabus: st.path(PATH).ok_or("no lessons on the first path")?,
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
        _ => c.envelope(&at, object(json!({"paths": c.paths()}))),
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

    /// Settles which path a call is on: the one it names, else the one its
    /// progress was made on, else the first.
    fn check_path(&mut self) -> Result<(), String> {
        let st = self.st;
        if self.given("path").is_some() {
            let path = self.text("path");
            self.syllabus = st
                .path(path)
                .ok_or_else(|| match st.table.paths.get(path) {
                    Some(title) => format!(
                        "tutorial.path: path {path} ({title}) has no lessons here yet; the paths that do are {}",
                        st.titles()
                    ),
                    None => format!(
                        "tutorial.path: no path {}; the paths are {}",
                        quote(&path.chars().take(40).collect::<String>()),
                        st.titles()
                    ),
                })?;
        } else if let Some(s) = self
            .given("progress")
            .and_then(|p| p["syllabus"].as_str())
            .and_then(|cid| st.by_cid(cid))
        {
            self.syllabus = s;
        }
        Ok(())
    }

    /// The marking the caller carries. A lesson is the same lesson on every
    /// path it is on, so progress made on another path counts for the lessons
    /// the two share.
    fn progress(&self) -> Result<Marking, String> {
        let s = self.syllabus;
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
            let from = match m.get("syllabus").filter(|c| !c.is_null()) {
                None => s,
                Some(cid) => cid
                    .as_str()
                    .and_then(|c| self.st.by_cid(c))
                    .ok_or_else(|| {
                        let said: String = cid
                            .as_str()
                            .map_or_else(|| go_json(cid), String::from)
                            .chars()
                            .take(80)
                            .collect();
                        format!("tutorial.progress: this server does not run syllabus {said}; for path {} ({}) the current one is {}. Lesson ids carry over: send the same learned and shaky lists with that syllabus", s.path.id, s.path.label, s.cid)
                    })?,
            };
            for (key, into) in [("learned", &mut p.learned), ("shaky", &mut p.shaky)] {
                if let Some(list) = m.get(key).filter(|l| !l.is_null()) {
                    *into = engines::string_list(Some(list), &format!("tutorial.progress.{key}"))?;
                }
            }
            if from.cid != s.cid {
                from.at(&p).map_err(|e| format!("tutorial.{e}"))?;
                p = s.shared(&p);
            }
        }
        s.at(&p).map_err(|e| format!("tutorial.{e}"))
    }

    /// Every path a learner can take, for the calls that choose one.
    fn paths(&self) -> Value {
        let row = |s: &Syllabus| {
            let minutes: i64 = s.lessons.iter().map(|l| l.minutes).sum();
            let mut row = json!({
                "path": s.path.id, "title": s.path.label, "about": s.path.description,
                "lessons": s.lessons.len(), "minutes": minutes,
            });
            not_here_yet(s, &mut row);
            row
        };
        self.st.paths.iter().map(row).collect::<Vec<_>>().into()
    }

    /// What every op returns: where the learner stands, by the engine, and the
    /// teacher's packet; `more` is the op's own part.
    fn envelope(&self, m: &Marking, more: Map<String, Value>) -> Result<Value, String> {
        let s = self.syllabus;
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
        let mut standing = json!({
            "path": s.path.id, "path_title": s.path.label,
            "syllabus": s.cid, "seal": pflow_tokenmodel::SEAL_VERSION,
            "progress": {"syllabus": s.cid, "learned": p.learned, "shaky": p.shaky},
            "progress_cid": s.state_cid(m)?,
            "enabled": next.open.iter().map(entry).collect::<Vec<_>>(),
            "review": next.review.iter().map(entry).collect::<Vec<_>>(),
            "blocked": blocked, "levels": levels, "stop_here_if": stop,
        });
        not_here_yet(s, &mut standing);
        let mut out = more;
        out.insert("tutorial".into(), standing);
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
        let st = self.st;
        let table = st.table;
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
        let mut more = object(json!({"placement": p.view(), "paths": self.paths()}));
        // The answers choose the path, unless this call names one itself.
        let mut at = at.clone();
        if self.given("path").is_none() {
            match st.path(&p.path) {
                Some(s) => self.syllabus = s,
                None => {
                    let here = &self.syllabus.path;
                    more.insert("path_note".into(), json!(format!(
                        "Path {} ({}) has no lessons here yet. Path {} ({}) is where these answers start; the paths with lessons are {}.",
                        p.path, p.path_title, here.id, here.label, st.titles()
                    )));
                }
            }
            at = self.progress()?;
        }
        // Someone who starts past Explore is offered its lessons as challenges:
        // one prediction each, no lesson first.
        let first = self.syllabus.lessons_of("L0");
        if p.entry != "L0" && !first.is_empty() {
            more.insert("offered_challenges".into(), json!(first));
        }
        self.envelope(&at, more)
    }

    /// The lesson a call names, if the syllabus lets it happen now, and
    /// whether it is a review.
    fn pick(&self, at: &Marking) -> Result<(&'static Lesson, &'static Told, bool), String> {
        let s = self.syllabus;
        let id = self.text("lesson");
        let told = self.st.words.lessons.iter().find(|t| t.id == id);
        let (Some(l), Some(told)) = (s.lesson(id), told) else {
            let elsewhere = self.st.paths.iter().find(|o| o.lesson(id).is_some());
            if let (Some(other), Some(_)) = (elsewhere, told) {
                let (here, there) = (&s.path, &other.path);
                return Err(format!("tutorial.lesson: {id} is not on path {} ({}), it is on path {} ({}): give path {} with it", here.id, here.label, there.id, there.label, quote(&there.id)));
            }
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

    /// What a question is about: the lesson's catalog net, with the one change
    /// a review makes, and the composition it is the flat net of.
    fn model(l: &Lesson, told: &'static Told, q: &'static Question) -> Result<Model, String> {
        let (net, cid) = match &q.changed_net {
            Some(c) => (c.net.clone(), c.cid.clone()),
            None => (
                catalog::net_by_cid(&l.cid).ok_or_else(|| {
                    format!("the catalog has no net {} for lesson {}", l.cid, l.id)
                })?,
                l.cid.clone(),
            ),
        };
        let bundle = q.changed_bundle.as_ref().or(told.bundle.as_ref());
        Ok(Model { net, cid, bundle })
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
        let m = Self::model(l, told, q)?;
        out["net"] = json!({"cid": m.cid, "net": m.net});
        if m.cid == l.cid {
            // A catalog net opens by its CID; a changed one is only in this answer.
            out["net"]["open"] = json!(format!("https://pflow.xyz/?cid={}", m.cid));
        }
        if let Some(b) = m.bundle {
            out["bundle"] = b.clone(); // the parts and the links; net is what they flatten to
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
        review: bool,
    ) -> Result<(&'static Choice, Facts, Value), String> {
        let m = Self::model(l, told, q)?;
        let ask = |tool: &str, extra: &Map<String, Value>| -> Result<Value, String> {
            let mut args = extra.clone();
            match m.bundle {
                Some(b) => args.insert("bundle".into(), b.clone()),
                None => args.insert("net".into(), m.net.clone()),
            };
            let args = Value::Object(args);
            let result = run_engine(tool, &args)?;
            Ok(json!({"tool": tool, "args": args, "result": result}))
        };
        let tool = told.tool.as_deref().unwrap_or("");
        let mut engine = ask(tool, &q.args)?;
        engine["engine_version"] = json!(concat!("pflow-rs ", env!("CARGO_PKG_VERSION")));
        if tool == "pflow_simulate" {
            engine["note"] = json!(self.st.words.engine_note);
        }
        let failed = |e: String| format!("lesson {}: {e}", l.id);
        let second = if let Some(b) = &q.base {
            Some(("compared_with", ask(tool, b)?))
        } else if let Some(s) = &q.second {
            let steps = replay(&engine["result"]).map_err(failed)?;
            Some((s.named.as_str(), ask(&s.tool, &steps)?))
        } else {
            None
        };
        let result = second.as_ref().map_or(&Value::Null, |(_, e)| &e["result"]);
        let (value, facts) = read(&l.id, review, &engine["result"], result).map_err(failed)?;
        if let Some((named, call)) = second {
            engine[named] = call;
        }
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
        let (right, facts, engine) = self.answer(l, told, q, review)?;
        let hit = right.id == guess.id;
        let outcome = if hit { "hit" } else { "miss" };
        let s = self.syllabus;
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
                format!("A miss is not a mark against anyone. \"{}\" is now offered for review: op lesson on {} asks another question about the same system.", l.label, l.id)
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
        let (after, fired) = self.syllabus.fire(at, &format!("learn.{}.taught", l.id))?;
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

struct Model {
    net: Value,
    /// Of `net`.
    cid: String,
    bundle: Option<&'static Value>,
}

fn not_here_yet(s: &Syllabus, row: &mut Value) {
    if let Some((_, note)) = NOT_HERE_YET.iter().find(|(id, _)| *id == s.path.id) {
        row["not_here_yet"] = json!(note);
    }
}

/// The reveal as a tour, always in the answer: there is no page here to push it to.
fn tour(title: &str, steps: Value) -> Value {
    json!({"title": title, "steps": steps, "delivered": "inline"})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ontology says which lessons there are and on which paths, the
    /// vendored wording what each asks, and [`read`] how its answer is read.
    #[test]
    fn the_lessons_the_wording_and_the_readers_are_one_list() {
        let st = state().unwrap();
        let mut told: Vec<&str> = st.words.lessons.iter().map(|t| t.id.as_str()).collect();
        let listed = &ontology::load().unwrap().lessons;
        let mut ids: Vec<&str> = listed.iter().map(|l| l.id.as_str()).collect();
        told.sort_unstable();
        ids.sort_unstable();
        assert_eq!(told, ids);
        assert_eq!(told.len(), 24);
        for t in &st.words.lessons {
            let l = listed.iter().find(|l| l.id == t.id).unwrap();
            assert!(
                st.paths.iter().any(|s| s.lesson(&l.id).is_some()),
                "{}",
                l.id
            );
            assert_eq!(l.free(), t.tool.is_none(), "{}", l.id);
            assert_eq!(l.free(), t.review.is_none(), "{}", l.id);
            for review in [false, true] {
                if !l.free() {
                    let e = read(&l.id, review, &json!({}), &json!({}))
                        .err()
                        .unwrap_or_default();
                    assert!(!e.contains("no reader"), "{e}");
                }
            }
        }
    }

    /// An answer the words were not written for is an error, not a story.
    #[test]
    fn a_result_the_lesson_was_not_written_for_is_refused() {
        let none = Value::Null;
        for (lesson, result, second) in [
            ("tokens", json!({"fired": false}), &none),
            ("stuck", json!({"deadlock_free": "unknown"}), &none),
            (
                "bounded",
                json!({"verdicts": [{"status": "unknown"}]}),
                &none,
            ),
            ("rates", json!({"truncated": true}), &json!({})),
            (
                "classroom",
                json!({"fired": true}),
                &json!({"fired": false}),
            ),
            (
                "compose",
                json!({"completed": false, "final_marking": {"workers/available": 1}}),
                &none,
            ),
            ("legal-links", json!({"candidates": []}), &none),
            (
                "what-if",
                json!({"table": {"columns": ["bikes_done"], "rows": [[1]]}}),
                &none,
            ),
            (
                "counterexample",
                json!({"verdicts": [{"status": "refuted"}]}),
                &json!({"fired": false}),
            ),
            ("reproduce", json!({}), &json!({})),
            ("lean", json!({"checked": "fail"}), &none),
            (
                "song-position",
                json!({"fired": true, "marking": {"ready": 2}}),
                &none,
            ),
            ("song-unheard", json!({"complete": false}), &none),
        ] {
            assert!(read(lesson, false, &result, second).is_err(), "{lesson}");
        }
        assert!(replay(&json!({"verdicts": [{"status": "proved"}]})).is_err());
    }
}
