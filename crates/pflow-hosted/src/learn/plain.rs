//! An engine's answer in plain words: `in_plain_words` on `verify`,
//! `reachability` and `invariants`, and the names a `vocabulary` gives a net's
//! parts.
//!
//! The sentences are data, vendored: `plain-answers.json` has one for every
//! property kind and every status, and pflow.xyz fills the same table on its
//! pages (`public/petri-plain.js`) and in its tools (`internal/plain`, which
//! this follows function for function). `plain-cases.json`, vendored too, holds
//! the three to each other. A sentence belongs in the table, never here.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{Map, Value};

/// How many of a thing one sentence lists before it says how many more.
const MOST_STEPS: usize = 12;
const MOST_THINGS: usize = 8;
const MOST_TOTALS: usize = 3;

type Texts = BTreeMap<String, String>;

#[derive(Deserialize)]
struct Joiners {
    amount: String,
    times: String,
    total: String,
    and: String,
    list: String,
    totals: String,
    steps: String,
    step: String,
    ops: Texts,
}

/// `plain-answers.json`, as far as the tools use it.
#[derive(Deserialize)]
pub(crate) struct Table {
    version: u32,
    lead: Texts,
    questions: BTreeMap<String, BTreeMap<String, Texts>>,
    kinds: BTreeMap<String, Texts>,
    why: Texts,
    how: Texts,
    situations: Texts,
    words: Joiners,
    /// Said once beside the sentences: what they are about.
    pub model_note: String,
}

pub(crate) fn table() -> Result<&'static Table, String> {
    static TABLE: OnceLock<Result<Table, String>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            let raw = include_str!("../../vendor/pflow-xyz/plain-answers.json");
            let t: Table = serde_json::from_str(raw).map_err(|e| format!("plain answers: {e}"))?;
            if t.version == 1 {
                Ok(t)
            } else {
                Err("plain answers: not a version 1 table".into())
            }
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// `{name}` for each slot that is given; any other stays as it is.
fn fill(text: &str, slots: &[(&str, &str)]) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let found = slots.iter().find_map(|(k, v)| {
            let after = rest[1..].strip_prefix(k)?.strip_prefix('}')?;
            Some((*v, after))
        });
        match found {
            Some((v, after)) => {
                out.push_str(v);
                rest = after;
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// A number with its thousands grouped.
fn num(n: f64) -> String {
    if n != n.trunc() || n.abs() >= (1u64 << 53) as f64 {
        return format!("{n}");
    }
    let digits = (n.abs() as u64).to_string();
    let mut out = String::new();
    if n < 0.0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// An id read as words: `in_section_outro` is "in section outro".
pub(crate) fn id_words(id: &str) -> String {
    let mut out = String::new();
    let mut last = ' ';
    for c in id.chars() {
        if c == '_' {
            if last != '_' {
                out.push(' ');
            }
        } else {
            if c.is_ascii_uppercase() && (last.is_ascii_lowercase() || last.is_ascii_digit()) {
                out.push(' ');
            }
            out.push(c);
        }
        last = c;
    }
    match out.trim() {
        "" => id.to_string(),
        words => words.to_string(),
    }
}

// ---- the model's own words ----

/// Other names for elements of a net, by id: the shape `bundle_net`'s `members`
/// has. A term "group/word" is said as its word.
#[derive(Debug, Default)]
pub(crate) struct Vocabulary {
    places: HashMap<String, Vec<String>>,
    transitions: HashMap<String, Vec<String>>,
}

/// Reads a caller's map. Each value is a term or a list of terms; other fields
/// are ignored, so a `members` object can be given whole.
pub(crate) fn read_vocabulary(v: &Value) -> Result<Vocabulary, String> {
    let m = v
        .as_object()
        .ok_or("an object {places: {id: term}, transitions: {id: term}}")?;
    let read = |field: &str| -> Result<HashMap<String, Vec<String>>, String> {
        let els = match m.get(field) {
            None | Some(Value::Null) => return Ok(HashMap::new()),
            Some(els) => els.as_object().ok_or_else(|| {
                format!("{field}: an object from an id to a term or a list of terms")
            })?,
        };
        let terms = |(id, t): (&String, &Value)| {
            let list = t.as_array().map_or(std::slice::from_ref(t), Vec::as_slice);
            list.iter()
                .map(|x| x.as_str().map(String::from))
                .collect::<Option<Vec<_>>>()
                .map(|l| (id.clone(), l))
                .ok_or_else(|| format!("{field}.{id}: a term or a list of terms"))
        };
        els.iter().map(terms).collect()
    };
    Ok(Vocabulary {
        places: read("places")?,
        transitions: read("transitions")?,
    })
}

/// An amount as nets and markings write it: a number, or one per colour.
type Counts = Vec<f64>;

fn counts(v: &Value) -> Counts {
    let one = |x: &Value| x.as_f64().unwrap_or(0.0);
    match v {
        Value::Array(l) => l.iter().map(one).collect(),
        x => vec![one(x)],
    }
}

fn sum(c: &[f64]) -> f64 {
    c.iter().sum()
}

type Marking = BTreeMap<String, Counts>;

fn marking(v: &Value) -> Marking {
    let entry = |(id, n): (&String, &Value)| (id.clone(), counts(n));
    v.as_object()
        .map(|m| m.iter().map(entry).collect())
        .unwrap_or_default()
}

/// A vocabulary entry as its short and its full name.
fn vocab_term(entry: Option<&Vec<String>>, and: &str) -> Option<(String, String)> {
    let say = |s: &str| {
        if s.contains(char::is_whitespace) {
            s.to_string()
        } else {
            id_words(s)
        }
    };
    let (mut terms, mut fulls) = (vec![], vec![]);
    for e in entry?.iter().map(|e| e.trim()).filter(|e| !e.is_empty()) {
        match e.split_once('/') {
            Some((group, word)) if !group.is_empty() && !word.is_empty() => {
                let word = say(word.trim());
                fulls.push(format!("{} {word}", say(group)));
                terms.push(word);
            }
            _ => {
                terms.push(say(e));
                fulls.push(say(e));
            }
        }
    }
    (!terms.is_empty()).then(|| (terms.join(and), fulls.join(and)))
}

/// A name for each element, by id: the vocabulary's, else the label, else the
/// id read as words; two with one name are told apart.
fn names(
    els: &Map<String, Value>,
    vocab: &HashMap<String, Vec<String>>,
    and: &str,
) -> HashMap<String, String> {
    let mut base = vec![];
    let mut count: HashMap<String, usize> = HashMap::new();
    for (id, e) in els {
        let (name, full) = vocab_term(vocab.get(id), and).unwrap_or_else(|| {
            let name = match e["label"].as_str().map(str::trim) {
                Some(label) if !label.is_empty() => label.to_string(),
                _ => id_words(id),
            };
            (name.clone(), name)
        });
        *count.entry(name.clone()).or_default() += 1;
        base.push((id, name, full));
    }
    let mut second: HashMap<String, usize> = HashMap::new();
    let said: Vec<(&String, String)> = base
        .into_iter()
        .map(|(id, name, full)| {
            let name = if count[&name] > 1 { full } else { name };
            *second.entry(name.clone()).or_default() += 1;
            (id, name)
        })
        .collect();
    said.into_iter()
        .map(|(id, name)| {
            let own = if second[&name] > 1 {
                format!("{name} ({id})")
            } else {
                name
            };
            (id.clone(), own)
        })
        .collect()
}

fn quote(s: &str) -> String {
    if s.contains([',', ';', ':', '+', '=']) {
        format!("\"{s}\"")
    } else {
        s.to_string()
    }
}

/// The names of one net's parts.
pub(crate) struct Words {
    t: &'static Table,
    start: HashMap<String, Counts>,
    /// By id.
    pub places: HashMap<String, String>,
    pub steps: HashMap<String, String>,
    /// The colours as the net writes them, with their short names.
    colors: Vec<(String, String)>,
    /// An on/off model never holds two of anything at the start and moves
    /// things one at a time, so "exactly 1 here" and "this is so" are the same
    /// claim, and a place is said by its name alone.
    on_off: bool,
}

impl Words {
    pub fn new(
        t: &'static Table,
        net: &Map<String, Value>,
        vocab: &Vocabulary,
    ) -> Result<Words, String> {
        let empty = Map::new();
        let els = |key: &str| match net.get(key) {
            None | Some(Value::Null) => Ok(&empty),
            Some(Value::Object(m)) if m.values().all(|e| e.is_object() || e.is_null()) => Ok(m),
            Some(_) => Err(format!("{key}: an object from an id to an element")),
        };
        let (places, steps) = (els("places")?, els("transitions")?);
        let start: HashMap<String, Counts> = places
            .iter()
            .map(|(id, p)| (id.clone(), p.get("initial").map(counts).unwrap_or_default()))
            .collect();
        let many = |a: &Value| {
            let w = a.get("weight").filter(|w| !w.is_null());
            w.is_some_and(|w| counts(w).iter().any(|n| *n > 1.0))
        };
        let list = |key: &str| net.get(key).and_then(Value::as_array).into_iter().flatten();
        let on_off =
            !start.values().any(|c| c.len() > 1 || sum(c) > 1.0) && !list("arcs").any(many);
        let colors = list("token")
            .map(|c| {
                let id = c.as_str().map_or_else(|| c.to_string(), String::from);
                let short = id.rsplit('/').next().unwrap_or("").to_string();
                (id, short)
            })
            .collect();
        Ok(Words {
            t,
            start,
            places: names(places, &vocab.places, &t.words.and),
            steps: names(steps, &vocab.transitions, &t.words.and),
            colors,
            on_off,
        })
    }

    /// A place and, in "CoffeeBeans.brown", its colour. The engine writes the
    /// colour as the net does: "CoffeeBeans.https://pflow.xyz/tokens/brown".
    fn split<'a>(&'a self, id: &'a str) -> Option<(&'a str, &'a str)> {
        if self.places.contains_key(id) {
            return Some((id, ""));
        }
        for (color, short) in &self.colors {
            let place = id.strip_suffix(color.as_str());
            if let Some(p) = place.and_then(|p| p.strip_suffix('.')) {
                if self.places.contains_key(p) {
                    return Some((p, short));
                }
            }
        }
        let (p, color) = id.rsplit_once('.')?;
        self.places.contains_key(p).then_some((p, color))
    }

    fn knows_place(&self, id: &str) -> bool {
        self.split(id).is_some()
    }

    fn knows_step(&self, id: &str) -> bool {
        self.steps.contains_key(id)
    }

    fn place(&self, id: &str) -> String {
        match self.split(id) {
            None => quote(id),
            Some((p, "")) => quote(&self.places[p]),
            Some((p, color)) => quote(&format!("{} ({color})", self.places[p])),
        }
    }

    fn step(&self, id: &str) -> String {
        self.steps.get(id).cloned().unwrap_or_else(|| id_words(id))
    }

    fn step_quoted(&self, id: &str) -> String {
        quote(&self.step(id))
    }

    fn amount(&self, id: &str, c: &[f64], bare: bool) -> String {
        if bare && c == [1.0] {
            return self.place(id);
        }
        let each: Vec<String> = c.iter().map(|n| num(*n)).collect();
        let slots = [("name", &*self.place(id)), ("n", &*each.join("/"))];
        fill(&self.t.words.amount, &slots)
    }

    fn situation(&self, target: &Marking) -> String {
        let bare = self.on_off && target.len() == 1;
        let each: Vec<String> = target
            .iter()
            .map(|(id, c)| self.amount(id, c, bare))
            .collect();
        each.join(&self.t.words.and)
    }

    fn held(&self, marking: &Marking) -> Vec<String> {
        marking
            .iter()
            .filter(|(_, c)| sum(c) != 0.0)
            .map(|(id, c)| self.amount(id, c, self.on_off))
            .collect()
    }

    /// Whether a marking is the one the net starts in.
    fn is_start(&self, marking: &Marking) -> bool {
        let at = |c: &[f64], i: usize| c.get(i).copied().unwrap_or(0.0);
        let same = |(id, c): (&String, &Counts)| match self.split(id) {
            None => false,
            Some((p, "")) => {
                let start = &self.start[p];
                (0..c.len().max(start.len())).all(|i| at(c, i) == at(start, i))
            }
            Some((p, color)) => self
                .colors
                .iter()
                .position(|(_, short)| short == color)
                .is_some_and(|i| at(&self.start[p], i) == sum(c)),
        };
        !marking.is_empty() && marking.iter().all(same)
    }

    /// "alice + bob == total" with the model's words in it.
    fn rule(&self, expr: &str) -> String {
        let word = |p: &str| {
            let quoted = p.len() > 1 && p.starts_with('"');
            let id = if quoted { &p[1..p.len() - 1] } else { p };
            if self.knows_place(id) {
                self.place(id)
            } else if p.bytes().all(|b| b.is_ascii_digit()) {
                num(p.parse().unwrap_or(0.0))
            } else {
                self.t
                    .words
                    .ops
                    .get(p)
                    .cloned()
                    .unwrap_or_else(|| p.to_string())
            }
        };
        let parts: Vec<String> = rule_parts(expr).into_iter().map(word).collect();
        parts.join(" ")
    }

    /// `{a: 1, b: 2} = 5` as words.
    fn total(&self, l: &Law) -> String {
        let mut text = String::new();
        for (id, &c) in l.coefficients.iter().filter(|(_, c)| **c != 0.0) {
            let mut one = self.place(id);
            if c.abs() != 1.0 {
                one = fill(&self.t.words.times, &[("n", &num(c.abs())), ("name", &one)]);
            }
            text += match (text.is_empty(), c < 0.0) {
                (false, true) => " - ",
                (false, false) => " + ",
                (true, true) => "- ",
                (true, false) => "",
            };
            text += &one;
        }
        fill(&self.t.words.total, &[("sum", &text), ("n", &num(l.value))])
    }
}

/// An expression's tokens: a quoted name, an id, a number, an operator, or any
/// one other character.
fn rule_parts(expr: &str) -> Vec<&str> {
    let run = |s: &str, ok: fn(char) -> bool| s.find(|c| !ok(c)).unwrap_or(s.len());
    let (mut out, mut rest) = (vec![], expr);
    while let Some(c) = rest.chars().next() {
        let n = if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
            rest = &rest[1..];
            continue;
        } else if let Some(end) = rest[1..].find('"').filter(|_| c == '"') {
            end + 2
        } else if c.is_ascii_alphabetic() || c == '_' {
            run(rest, |c| {
                c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '~')
            })
        } else if c.is_ascii_digit() {
            run(rest, |c| c.is_ascii_digit())
        } else if ["==", "!=", "<=", ">="].iter().any(|o| rest.starts_with(o)) {
            2
        } else {
            c.len_utf8()
        };
        out.push(&rest[..n]);
        rest = &rest[n..];
    }
    out
}

// ---- one verdict ----

/// How the thing found comes about.
#[derive(Default)]
struct How {
    intro: String,
    steps: Vec<String>,
    more: usize,
}

/// One answer in plain words, in the order it is said.
#[derive(Default)]
pub(crate) struct Answer {
    lead: String,
    say: String,
    why: String,
    how: Option<How>,
    left: String,
}

/// What an answer is told with.
pub(crate) struct Ask<'a> {
    pub words: &'a Words,
    /// How many situations the search saw.
    pub states: i64,
    /// The question (pflow.xyz's `goals.json` id) it answers, or "".
    pub goal: &'a str,
}

/// A total that never changes: how many times each place counts, and what they
/// come to.
pub(crate) struct Law {
    coefficients: BTreeMap<String, f64>,
    value: f64,
}

impl Law {
    pub fn read(v: &Value) -> Law {
        let coefficient = |(id, c): (&String, &Value)| (id.clone(), c.as_f64().unwrap_or(0.0));
        Law {
            coefficients: v["coefficients"]
                .as_object()
                .map(|m| m.iter().map(coefficient).collect())
                .unwrap_or_default(),
            value: v["value"].as_f64().unwrap_or(0.0),
        }
    }
}

/// What a search of the situations found.
pub(crate) struct Search {
    pub states: i64,
    pub complete: bool,
    /// Something grows without limit.
    pub endless: bool,
    /// Situations in which no step can happen.
    pub stops: i64,
    /// Steps no run takes.
    pub never: Vec<String>,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)))
        .map(Iterator::collect)
        .unwrap_or_default()
}

/// The ids between a head and a tail of the engine's own line, if it names
/// only ids the net has.
fn ids_after(
    text: &str,
    head: &str,
    sep: &str,
    tail: &str,
    known: impl Fn(&str) -> bool,
) -> Vec<String> {
    let list = text.strip_prefix(head).and_then(|t| t.strip_suffix(tail));
    let ids: Vec<&str> = list
        .into_iter()
        .flat_map(|l| l.split(sep))
        .filter(|id| !id.is_empty())
        .collect();
    if ids.iter().all(|id| known(id)) {
        ids.into_iter().map(String::from).collect()
    } else {
        vec![]
    }
}

impl Table {
    /// A sentence by its key; every key here is one the shared cases read.
    fn text<'a>(&'a self, from: &'a Texts, key: &str) -> &'a str {
        from.get(key).map_or("", String::as_str)
    }

    fn more(&self, n: usize) -> String {
        fill(self.text(&self.how, "more"), &[("n", &num(n as f64))])
    }

    fn listed(&self, items: &[String], most: usize, sep: &str) -> String {
        if items.len() <= most {
            return items.join(sep);
        }
        items[..most].join(sep) + sep + &self.more(items.len() - most)
    }

    fn things(&self, items: &[String]) -> String {
        self.listed(items, MOST_THINGS, &self.words.list)
    }

    fn how_of(&self, w: &Words, v: &Value, intro: &str) -> How {
        const HEAD: &str = "firing sequence: ";
        const ALREADY: &str = "firing sequence: (already satisfied at the initial marking)";
        let ce = &v["counterexample"];
        let mut trace = strings(&ce["trace"]);
        let mut start = !ce.is_null() && trace.is_empty() && w.is_start(&marking(&ce["marking"]));
        if v["status"] == "proved" {
            let evidence = v["evidence"].as_str().unwrap_or("");
            if evidence == ALREADY {
                // a search that stopped can say so of a later situation: look
                // at the start itself
                trace = vec![];
                start = w.is_start(&marking(&v["property"]["target"]));
            } else {
                trace = ids_after(evidence, HEAD, " → ", "", |id| w.knows_step(id));
                start = false;
            }
        }
        if !trace.is_empty() {
            return How {
                intro: intro.to_string(),
                steps: trace.iter().take(MOST_STEPS).map(|t| w.step(t)).collect(),
                more: trace.len().saturating_sub(MOST_STEPS),
            };
        }
        How {
            intro: self
                .text(&self.how, if start { "start" } else { "unsaid" })
                .to_string(),
            ..How::default()
        }
    }

    fn count_why(&self, key: &str, n: i64) -> String {
        match n {
            ..=0 => self.text(&self.why, &format!("{key}.uncounted")).into(),
            1 if key == "all" => self.text(&self.why, "all.one").into(),
            _ => fill(self.text(&self.why, key), &[("states", &num(n as f64))]),
        }
    }

    fn lead_for(&self, goal: &str, kind: &str, status: &str) -> String {
        let lead = || {
            self.questions
                .get(goal)?
                .get(kind)?
                .get(status)
                .map(|key| self.text(&self.lead, key))
        };
        lead().unwrap_or("").to_string()
    }

    fn lead_unknown(&self, goal: &str) -> String {
        if self.questions.contains_key(goal) {
            self.text(&self.lead, "unknown").to_string()
        } else {
            String::new()
        }
    }

    /// One of the verifier's verdicts in plain words, or None when the table
    /// does not know its kind, its status or its shape: the engine's own line
    /// is then all there is.
    pub fn verdict(&self, v: &Value, ask: &Ask) -> Option<Answer> {
        let (w, p) = (ask.words, &v["property"]);
        let field = |key: &str| v[key].as_str().unwrap_or("");
        let (status, method, detail) = (field("status"), field("method"), field("detail"));
        let bound = p["bound"].as_f64().unwrap_or(0.0);
        let kind = match p["kind"].as_str().unwrap_or("") {
            "bounded" if bound > 0.0 => "bounded.limit",
            kind => kind,
        };
        let say = self.kinds.get(kind).filter(|_| kind != "totals")?;
        let said = say.get(status).filter(|s| !s.is_empty())?;
        let place = |id: &String| w.place(id);
        let all = |ids: &[String]| self.things(&ids.iter().map(place).collect::<Vec<_>>());
        let expr = p["expr"].as_str().unwrap_or("");
        let target = marking(&p["target"]);
        let places = strings(&p["places"]);
        // A question with nothing to ask about: the engine says so with no
        // method, and that can be said; anything else is not known here.
        let nothing_asked = match kind {
            "reachable" | "unreachable" => target.is_empty(),
            "invariant" => expr.trim().is_empty(),
            "mutual-exclusion" => places.is_empty(),
            _ => false,
        };
        if nothing_asked {
            return (status == "unknown" && method.is_empty()).then(|| Answer {
                lead: self.lead_unknown(ask.goal),
                say: self.text(&self.why, "unusable").into(),
                ..Answer::default()
            });
        }
        let mut variant = "";
        let mut intro = "steps";
        let mut left = String::new();
        let mut slots = vec![("bound", num(bound))];
        match kind {
            "reachable" | "unreachable" => slots.push(("situation", w.situation(&target))),
            "invariant" => {
                slots.push(("rule", w.rule(expr)));
                if status == "refuted" && method == "structural" {
                    variant = "never";
                }
            }
            "mutual-exclusion" => {
                slots = vec![("bound", num(bound.max(1.0))), ("things", all(&places))];
            }
            "conserves" if status == "proved" && detail == "net has no places" => variant = "empty",
            _ => {}
        }
        if status == "refuted" {
            let found = marking(&v["counterexample"]["marking"]);
            let steps = |head: &str| {
                let ids = ids_after(detail, head, ", ", "", |id| w.knows_step(id));
                let said: Vec<String> = ids.iter().map(|id| w.step_quoted(id)).collect();
                ("steps", said)
            };
            let things = |ids: Vec<String>| ("things", ids.iter().map(place).collect::<Vec<_>>());
            let named = match kind {
                "bounded" => {
                    intro = "grow";
                    Some(things(ids_after(
                        detail,
                        "place(s) ",
                        ", ",
                        " grow without bound",
                        |id| w.knows_place(id),
                    )))
                }
                "bounded.limit" => {
                    let above = |(_, c): &(&String, &Counts)| c.iter().any(|n| *n > bound);
                    Some(things(
                        found
                            .iter()
                            .filter(above)
                            .map(|(id, _)| id.clone())
                            .collect(),
                    ))
                }
                "live" => Some(steps("transition(s) can never fire: ")),
                "l4-live" => Some(steps("not L4-live: ")),
                "terminating" => {
                    intro = "loop";
                    None
                }
                "deadlock-free" => {
                    let held = w.held(&found);
                    if !held.is_empty() {
                        left = fill(
                            self.text(&self.how, "left"),
                            &[("left", &self.things(&held))],
                        );
                    }
                    None
                }
                _ => None,
            };
            match named {
                Some((_, ids)) if ids.is_empty() => variant = "unnamed",
                Some((slot, ids)) => slots.push((slot, self.things(&ids))),
                None => {}
            }
        }
        let text = say.get(&format!("{status}.{variant}")).unwrap_or(said);
        let slots: Vec<(&str, &str)> = slots.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let mut out = Answer {
            say: fill(text, &slots),
            left,
            ..Answer::default()
        };
        if status == "unknown" {
            out.lead = self.lead_unknown(ask.goal);
            out.why = if method.is_empty() {
                self.text(&self.why, "unusable").into() // the engine never searched
            } else {
                self.count_why("stopped", ask.states)
            };
            return Some(out);
        }
        out.lead = self.lead_for(ask.goal, kind, status);
        if variant == "empty" {
            return Some(out);
        }
        // Something the search came upon, which has steps that lead to it.
        let found = status
            == if kind == "reachable" {
                "proved"
            } else {
                "refuted"
            };
        if method == "structural" {
            out.why = self.text(&self.why, "structure").into();
        } else if (!found || kind == "live") && method == "exhaustive" {
            out.why = self.count_why("all", ask.states);
        }
        if found && kind != "live" && variant != "never" {
            out.how = Some(self.how_of(w, v, self.text(&self.how, intro)));
        }
        Some(out)
    }

    // ---- totals that never change, and the situations a model can get into ----

    /// What `invariants` found.
    pub fn totals(&self, laws: &[Law], truncated: bool, ask: &Ask) -> Answer {
        let none = Texts::new();
        let kind = self.kinds.get("totals").unwrap_or(&none);
        if laws.is_empty() {
            return if truncated {
                Answer {
                    lead: self.lead_unknown(ask.goal),
                    say: self.text(kind, "unknown").into(),
                    why: self.text(&self.why, "stopped.uncounted").into(),
                    ..Answer::default()
                }
            } else {
                Answer {
                    say: self.text(kind, "none").into(),
                    ..Answer::default()
                }
            };
        }
        let said: Vec<String> = laws.iter().map(|l| ask.words.total(l)).collect();
        let key = if laws.len() > 1 {
            "proved.many"
        } else {
            "proved"
        };
        let mut why = self.text(&self.why, "structure").to_string();
        if truncated {
            why = format!("{why} {}", self.text(&self.why, "partlist"));
        }
        let totals = self.listed(&said, MOST_TOTALS, &self.words.totals);
        Answer {
            lead: self.lead_for(ask.goal, "totals", "proved"),
            say: fill(self.text(kind, key), &[("totals", &totals)]),
            why,
            ..Answer::default()
        }
    }

    /// A search of the situations.
    pub fn searched(&self, r: &Search, ask: &Ask) -> Answer {
        let one = r.states == 1;
        let states = num(r.states as f64);
        let say =
            |key: &str, slot: &str, v: &str| fill(self.text(&self.situations, key), &[(slot, v)]);
        let mut out = vec![match (r.endless, r.complete) {
            (true, _) => say("endless", "", ""),
            (_, false) => say("stopped", "states", &states),
            _ if one => say("all.one", "", ""),
            _ => say("all", "states", &states),
        }];
        if r.complete && !r.endless {
            out.push(match (r.stops, one) {
                (0, true) => say("goes_on.one", "", ""),
                (0, false) => say("goes_on", "", ""),
                (_, true) => say("stops.one", "", ""),
                (n, false) => say("stops", "n", &num(n as f64)),
            });
            if !r.never.is_empty() {
                let steps: Vec<String> =
                    r.never.iter().map(|id| ask.words.step_quoted(id)).collect();
                out.push(say("never", "steps", &self.things(&steps)));
            }
        }
        Answer {
            say: out.join(" "),
            ..Answer::default()
        }
    }

    /// An answer as one string.
    pub fn say(&self, a: &Answer) -> String {
        let how = a.how.as_ref().map_or(String::new(), |h| {
            let mut steps: Vec<String> = h
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let slots = [("i", &*(i + 1).to_string()), ("step", s.as_str())];
                    fill(&self.words.step, &slots)
                })
                .collect();
            if h.more > 0 {
                steps.push(self.more(h.more));
            }
            if steps.is_empty() {
                h.intro.clone()
            } else {
                format!("{} {}.", h.intro, steps.join(&self.words.steps))
            }
        });
        let parts = [&a.lead, &a.say, &a.why, &how, &a.left];
        let said: Vec<&str> = parts
            .into_iter()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .collect();
        said.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Where a file the cases name by its pflow-xyz path is vendored.
    fn vendored(path: &str) -> Value {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let name = path.rsplit('/').next().unwrap();
        let dir = if path.starts_with("public/catalog/nets/") {
            "vendor/pflow-xyz/nets"
        } else {
            "tests/fixtures/native/landing"
        };
        serde_json::from_str(&std::fs::read_to_string(here.join(dir).join(name)).unwrap()).unwrap()
    }

    /// The site, the hosted tools and this say the same thing: each reads the
    /// same file of cases.
    #[test]
    fn the_shared_cases_read_the_same() {
        let doc: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/native/plain-cases.json"))
                .unwrap();
        let t = table().unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() >= 68, "{}", cases.len());
        let mut bad = vec![];
        for c in cases {
            let net = match &doc["nets"][c["net"].as_str().unwrap()] {
                Value::String(path) => vendored(path),
                net => net.clone(),
            };
            let vocab = match &c["vocabulary"] {
                Value::Null => Vocabulary::default(),
                v => read_vocabulary(v).unwrap(),
            };
            let words = Words::new(t, net.as_object().unwrap(), &vocab).unwrap();
            let ask = Ask {
                words: &words,
                states: c["states"].as_i64().unwrap_or(0),
                goal: c["goal"].as_str().unwrap_or(""),
            };
            let got = if c["verdict"].is_object() {
                t.verdict(&c["verdict"], &ask)
            } else if let Some(laws) = c["totals"]["laws"].as_array() {
                let laws: Vec<Law> = laws.iter().map(Law::read).collect();
                Some(t.totals(&laws, c["totals"]["truncated"] == true, &ask))
            } else {
                let s = &c["search"];
                let search = Search {
                    states: s["states"].as_i64().unwrap(),
                    complete: s["complete"] == true,
                    endless: s["endless"] == true,
                    stops: s["stops"].as_i64().unwrap(),
                    never: strings(&s["never"]),
                };
                Some(t.searched(&search, &ask))
            };
            let got = got.map(|a| t.say(&a));
            if got.as_deref() != c["text"].as_str() {
                bad.push(format!("{}:\n got {got:?}\nwant {}", c["name"], c["text"]));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// A vocabulary that cannot be read is refused, naming the entry.
    #[test]
    fn a_vocabulary_is_read_or_refused() {
        use serde_json::json;
        let bad = |v: Value| read_vocabulary(&v).unwrap_err();
        assert_eq!(
            bad(json!("x")),
            "an object {places: {id: term}, transitions: {id: term}}"
        );
        assert_eq!(
            bad(json!({"places": []})),
            "places: an object from an id to a term or a list of terms"
        );
        assert_eq!(
            bad(json!({"transitions": {"go": [1]}})),
            "transitions.go: a term or a list of terms"
        );
        assert!(read_vocabulary(&json!({"places": null, "events": 3})).is_ok());
    }
}
