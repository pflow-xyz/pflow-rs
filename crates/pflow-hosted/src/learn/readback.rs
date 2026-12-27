//! A net said back in plain words: `read_back` on `info` and `edit` (pflow-xyz
//! `internal/notation/readback.go`, which this follows function for function).
//!
//! It is computed: the same net gives the same words, whatever order its JSON
//! is written in, and no language model is asked. It never judges: whether the
//! words are what was meant is for the person, or their own AI, to say.
//!
//! Everything is read from the engine's own net, unfolded by colour, which is
//! what its firing rule runs on. The words avoid the modelling vocabulary: a
//! place is a thing the model keeps count of, a transition is a step, and a
//! capacity is a limit.

use std::collections::{BTreeMap, HashMap, HashSet};

use pflow_core::colors::short_color_names;
use pflow_metamodel::{Marking, Model};
use pflow_reachability::Analyzer;
use serde_json::{json, Map, Value};

use crate::net::{expand, model_of, petri_net, served_weight_sum, tokens};

const NOTE: &str = "These words are the engine's output: code wrote them from the model, and no language model was asked. Comparing them with what was meant is the person's judgment, or their own AI's; the engine does not make that comparison.";
/// Bounds the search for what can happen.
const STATES: i64 = 2000;
/// The longest text, in bytes: a bigger net is said with more left out, and the
/// text says what.
const MAX_TEXT: usize = 4000;
/// The longest run a caller may give.
const MAX_SCENARIO: usize = 1000;
/// The longest run the engine picks.
const MOVES: i64 = 8;
/// Bounds the search by the work it is ([`Reader::state_cost`]), so that a very
/// large net is read back in seconds. It depends on the net alone, never on the
/// clock, so the answer does too.
const WORK: i64 = 40_000_000;
/// The most ids in one list of `can_happen`.
const IDS: usize = 50;

/// The choices a caller has.
#[derive(Default)]
pub(crate) struct Options {
    /// A run to replay instead of the one the engine picks.
    pub scenario: Option<Vec<String>>,
    /// Names to use instead of the net's own, by id.
    pub places: HashMap<String, String>,
    pub steps: HashMap<String, String>,
}

/// One arc of a step after unfolding: a place, a colour and a count.
struct Arc {
    node: String,
    place: String,
    colour: usize,
    n: f64,
}

#[derive(Default)]
struct Step {
    takes: Vec<Arc>,
    puts: Vec<Arc>,
    needs: Vec<Arc>,
    not: Vec<Arc>,
}

/// How a second arc on the same place is merged: what is taken and put adds up;
/// conditions are each checked alone, so of two only the stricter says
/// anything.
type Merge = fn(f64, f64) -> f64;

struct Reader {
    model: Model,
    start: Marking,
    arcs: usize,
    /// Short names; none when the net has one colour.
    colours: Option<Vec<String>>,
    /// An unfolded place's own place and colour.
    base: HashMap<String, (String, usize)>,
    by_id: BTreeMap<String, Step>,
    /// In the order the steps can first come up.
    steps: Vec<String>,
    /// In the order the steps mention them.
    places: Vec<String>,
    /// Places no step touches.
    unused: Vec<String>,
    place_label: BTreeMap<String, String>,
    step_label: BTreeMap<String, String>,
    count: HashMap<String, Vec<f64>>,
    limit: HashMap<String, Vec<f64>>,
    rate: HashMap<String, f64>,
    name: String,
    /// Arcs that do not join a place and a transition.
    strays: usize,
    /// An amount that is not a whole number ≥ 0.
    odd: bool,
}

/// Which steps some run reaches. `yes` and `never` are facts of the search;
/// `unknown` is every step the search had not seen happen when it stopped.
#[derive(Default)]
struct CanHappen {
    yes: Vec<String>,
    never: Vec<String>,
    unknown: Vec<String>,
    states: i64,
    complete: bool,
}

/// One run, replayed by the engine's firing rule.
struct Scenario {
    by_caller: bool,
    sequence: Vec<String>,
    failed_at: Option<usize>,
    marking: Marking,
}

/// A net's read-back, with the facts the words were made from.
pub(crate) fn read(doc: &Map<String, Value>, opt: &Options) -> Result<Value, String> {
    let mut r = Reader::new(doc);
    for (labels, names) in [
        (&mut r.place_label, &opt.places),
        (&mut r.step_label, &opt.steps),
    ] {
        for (id, label) in labels.iter_mut() {
            if let Some(name) = names.get(id).filter(|n| !n.is_empty()) {
                *label = name.clone();
            }
        }
    }
    let given = opt.scenario.as_deref();
    if let Some(t) = given
        .unwrap_or(&[])
        .iter()
        .find(|t| !r.by_id.contains_key(*t))
    {
        return Err(format!(
            "scenario: {} is not a transition; {}",
            crate::bundle::text::quote(t),
            super::engines::transition_list(r.by_id.keys())
        ));
    }
    if given.is_some_and(|s| s.len() > MAX_SCENARIO) {
        return Err(format!(
            "scenario: a scenario is at most {MAX_SCENARIO} steps"
        ));
    }
    let own = r.own_run();
    let mut can = r.can_happen(&own.sequence);
    let run = given.map_or(own, |s| r.replay(s));

    // The first size that fits. The last is cut at a line if it must be.
    let (mut text, mut left) = (String::new(), BTreeMap::new());
    for size in SIZES {
        let mut w = Writer::new(&r, size);
        text = w.text(&can, &run);
        left = w.left;
        if text.len() <= MAX_TEXT {
            break;
        }
    }
    if text.len() > MAX_TEXT {
        text = cut_lines(&text);
    }
    for (key, ids) in [
        ("can_happen.yes", &mut can.yes),
        ("can_happen.never", &mut can.never),
        ("can_happen.unknown", &mut can.unknown),
    ] {
        if ids.len() > IDS {
            left.insert(key, ids.len() - IDS);
            ids.truncate(IDS);
        }
    }
    let mut scenario = json!({
        "chosen_by": if run.by_caller { "caller" } else { "engine" },
        "sequence": run.sequence, "fired": run.failed_at.is_none(),
        "marking": run.marking.iter().collect::<BTreeMap<_, _>>(),
    });
    if let Some(at) = run.failed_at {
        scenario["failed_at"] = json!(at);
        scenario["failed_transition"] = json!(run.sequence[at]);
    }
    let mut out = json!({
        "text": text, "note": NOTE, "scenario": scenario,
        "can_happen": {
            "yes": can.yes, "never": can.never, "unknown": can.unknown,
            "states": can.states, "complete": can.complete,
        },
    });
    if !left.is_empty() {
        out["left_out"] = json!(left);
    }
    Ok(out)
}

fn cut_lines(s: &str) -> String {
    const END: &str = "The rest is left out here: the model is too large to say in a few lines.\n";
    let head = &s.as_bytes()[..MAX_TEXT - END.len()];
    let cut = head.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    format!("{}{END}", &s[..cut])
}

fn label_of(label: Option<&String>, id: &str) -> String {
    label
        .filter(|l| !l.trim().is_empty())
        .map_or_else(|| id.to_string(), Clone::clone)
}

impl Reader {
    fn new(doc: &Map<String, Value>) -> Reader {
        let net = petri_net(doc);
        let (exp, cm) = expand(&net);
        let model = model_of(&exp);
        let mut odd = false;
        let mut whole = |n: f64| {
            odd = odd || n < 0.0 || n != n.trunc();
            n
        };
        let colours = cm.as_ref().map(|cm| {
            let short = short_color_names(&net.token);
            let named = |(i, c): (usize, &String)| match short.get(i) {
                Some(s) if !s.is_empty() => s.clone(),
                _ => c.clone(),
            };
            cm.colors.iter().enumerate().map(named).collect::<Vec<_>>()
        });
        let width = colours.as_ref().map_or(1, Vec::len);
        let base: HashMap<String, (String, usize)> = exp
            .places
            .keys()
            .map(|n| {
                let of = cm.as_ref().and_then(|cm| cm.base.get(n));
                let own = of.map_or_else(|| (n.clone(), 0), |r| (r.place.clone(), r.color));
                (n.clone(), own)
            })
            .collect();
        let zero = |id: &String| (id.clone(), vec![0.0; width]);
        let mut count: HashMap<String, Vec<f64>> = net.places.keys().map(zero).collect();
        let mut limit = count.clone();
        for (n, p) in &exp.places {
            let (id, c) = &base[n];
            if let (Some(count), Some(limit)) = (count.get_mut(id), limit.get_mut(id)) {
                count[*c] = whole(p.token_count());
                limit[*c] = p.capacity.iter().map(|v| whole(*v)).sum();
            }
        }
        let joins = |a: &&pflow_core::Arc| {
            let (p, t) = (&net.places, &net.transitions);
            (p.contains_key(&a.source) && t.contains_key(&a.target))
                || (t.contains_key(&a.source) && p.contains_key(&a.target))
        };
        let mut by_id: BTreeMap<String, Step> = net
            .transitions
            .keys()
            .map(|id| (id.clone(), Step::default()))
            .collect();
        let mut touched = HashSet::new();
        for a in &exp.arcs {
            let n = whole(served_weight_sum(a));
            if n == 0.0 {
                continue; // the firing rule asks nothing and moves nothing
            }
            let mut add = |l: &mut Vec<Arc>, node: &String, merge: Merge| {
                let (place, colour) = base[node].clone();
                touched.insert(place.clone());
                match l.iter_mut().find(|a| a.node == *node) {
                    Some(a) => a.n = merge(a.n, n),
                    None => l.push(Arc {
                        node: node.clone(),
                        place,
                        colour,
                        n,
                    }),
                }
            };
            let sum: Merge = |a, b| a + b;
            if exp.places.contains_key(&a.source) {
                if let Some(s) = by_id.get_mut(&a.target) {
                    if a.inhibit_transition {
                        add(&mut s.not, &a.source, f64::min);
                    } else {
                        add(&mut s.takes, &a.source, sum);
                    }
                }
            }
            if exp.places.contains_key(&a.target) {
                if let Some(s) = by_id.get_mut(&a.source) {
                    if a.inhibit_transition {
                        add(&mut s.needs, &a.target, f64::max);
                    } else {
                        add(&mut s.puts, &a.target, sum);
                    }
                }
            }
        }
        for s in by_id.values_mut() {
            for l in [&mut s.takes, &mut s.puts, &mut s.needs, &mut s.not] {
                l.sort_by(|a, b| (&a.place, a.colour).cmp(&(&b.place, b.colour)));
            }
        }
        let rate = |(id, t): (&String, &Value)| {
            let r = t["rate"].as_f64().filter(|r| *r >= 0.0 && *r != 1.0)?;
            Some((id.clone(), r))
        };
        let mut unused: Vec<String> = net
            .places
            .keys()
            .filter(|id| !touched.contains(*id))
            .cloned()
            .collect();
        unused.sort();
        let mut r = Reader {
            start: exp
                .places
                .iter()
                .map(|(n, p)| (n.clone(), tokens(p)))
                .collect(),
            arcs: exp.arcs.len(),
            model,
            colours,
            base,
            by_id,
            steps: vec![],
            places: vec![],
            unused,
            place_label: net
                .places
                .iter()
                .map(|(id, p)| (id.clone(), label_of(p.label_text.as_ref(), id)))
                .collect(),
            step_label: net
                .transitions
                .iter()
                .map(|(id, t)| (id.clone(), label_of(t.label_text.as_ref(), id)))
                .collect(),
            count,
            limit,
            rate: doc
                .get("transitions")
                .and_then(Value::as_object)
                .map(|m| m.iter().filter_map(rate).collect())
                .unwrap_or_default(),
            name: doc
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            strays: net.arcs.iter().filter(|a| !joins(a)).count(),
            odd,
        };
        r.order();
        r
    }

    /// Puts the steps in the order they can first come up, counting only what
    /// must be there and not how much: a reading order, not a claim about runs.
    /// Steps that share a turn are in id order; a step whose needs nothing
    /// supplies is last. The places follow as the steps mention them.
    fn order(&mut self) {
        let mut ids: Vec<&String> = self.by_id.keys().collect();
        let mut have: HashSet<&String> = self
            .start
            .iter()
            .filter(|(_, n)| **n > 0)
            .map(|(p, _)| p)
            .collect();
        let mut steps = vec![];
        while !ids.is_empty() {
            let ready = |id: &&String| {
                let s = &self.by_id[*id];
                s.takes
                    .iter()
                    .chain(&s.needs)
                    .all(|a| have.contains(&a.node))
            };
            let (mut now, mut later): (Vec<_>, Vec<_>) = ids.into_iter().partition(ready);
            if now.is_empty() {
                now = std::mem::take(&mut later);
            }
            for id in now {
                have.extend(self.by_id[id].puts.iter().map(|a| &a.node));
                steps.push(id.clone());
            }
            ids = later;
        }
        let mut places: Vec<String> = vec![];
        let mut seen = HashSet::new();
        for id in &steps {
            let s = &self.by_id[id];
            for a in [&s.takes, &s.needs, &s.not, &s.puts].into_iter().flatten() {
                if seen.insert(&a.place) {
                    places.push(a.place.clone());
                }
            }
        }
        places.extend(self.unused.iter().cloned());
        self.steps = steps;
        self.places = places;
    }

    /// The work of adding one state to a search, in arc visits: the firing rule
    /// reads every arc for every step, and a state is hashed over every counted
    /// thing, which costs about as much as thirty of those each.
    fn state_cost(&self) -> i64 {
        (self.by_id.len() * self.arcs + 30 * self.start.len() + 1) as i64
    }

    fn at(&self, m: &Marking) -> Analyzer<'_> {
        Analyzer::new(&self.model).with_initial_marking(m.clone())
    }

    fn fire(&self, m: &Marking, t: &str) -> Option<Marking> {
        let (ok, next) = self.at(m).can_fire(&[t.to_string()]);
        ok.then_some(next)
    }

    fn enabled(&self, m: &Marking) -> HashSet<String> {
        let an = self.at(m);
        self.steps
            .iter()
            .filter(|t| an.can_fire(std::slice::from_ref(t)).0)
            .cloned()
            .collect()
    }

    /// A step enabled in a marking the search reached can happen, and so can the
    /// steps of the engine's own run; when the search was complete every other
    /// step never does, and when it was not, nothing is said about them.
    fn can_happen(&self, ran: &[String]) -> CanHappen {
        let mut seen = self.enabled(&self.start);
        seen.extend(ran.iter().cloned());
        let mut c = CanHappen::default();
        // Expanding one state can add a state for every step, whatever the
        // bound, so that much is kept back; a net too large for one expansion
        // is not searched.
        let max = STATES.min(WORK / self.state_cost() - self.by_id.len() as i64);
        if max > 1 {
            let r = self
                .at(&self.start)
                .with_max_states(max as usize)
                .build_graph();
            seen.extend(
                r.graph
                    .states
                    .values()
                    .flat_map(|s| s.enabled.iter().cloned()),
            );
            c.states = r.state_count as i64;
            c.complete = !r.truncated;
        } else {
            c.states = 1;
            c.complete = seen.is_empty();
        }
        for id in &self.steps {
            let list = if seen.contains(id) {
                &mut c.yes
            } else if c.complete {
                &mut c.never
            } else {
                &mut c.unknown
            };
            list.push(id.clone());
        }
        c
    }

    fn replay(&self, given: &[String]) -> Scenario {
        let mut m = self.start.clone();
        let mut failed_at = None;
        for (i, t) in given.iter().enumerate() {
            match self.fire(&m, t) {
                Some(next) => m = next,
                None => {
                    failed_at = Some(i);
                    break;
                }
            }
        }
        Scenario {
            by_caller: true,
            sequence: given.to_vec(),
            failed_at,
            marking: m,
        }
    }

    /// The run the engine picks: at each turn the enabled step used least so
    /// far, the earliest in reading order among those, until every step has
    /// been used, nothing can happen, or it is long enough.
    fn own_run(&self) -> Scenario {
        let mut m = self.start.clone();
        let mut sequence: Vec<String> = vec![];
        let mut used: HashMap<&String, usize> = HashMap::new();
        let most = MOVES.min(WORK / self.state_cost()).max(1) as usize;
        while sequence.len() < most && used.len() < self.steps.len() {
            let on = self.enabled(&m);
            let times = |id: &&String| used.get(*id).copied().unwrap_or(0);
            let pick = self
                .steps
                .iter()
                .filter(|id| on.contains(*id))
                .min_by_key(times);
            let Some((id, next)) = pick.and_then(|id| Some((id, self.fire(&m, id)?))) else {
                break;
            };
            m = next;
            *used.entry(id).or_default() += 1;
            sequence.push(id.clone());
        }
        Scenario {
            by_caller: false,
            sequence,
            failed_at: None,
            marking: m,
        }
    }
}

// ---- the words ----

/// How much a text names before it says "and n more".
#[derive(Clone, Copy)]
struct Size {
    things: usize,
    steps: usize,
    items: usize,
    moves: usize,
    chars: usize,
}

const fn size(things: usize, steps: usize, items: usize, moves: usize, chars: usize) -> Size {
    Size {
        things,
        steps,
        items,
        moves,
        chars,
    }
}

const SIZES: [Size; 3] = [
    size(8, 12, 6, 8, 60),
    size(6, 8, 4, 6, 40),
    size(3, 5, 2, 4, 20),
];

struct Writer<'a> {
    r: &'a Reader,
    size: Size,
    left: BTreeMap<&'static str, usize>,
    /// A place's or a step's quoted name.
    place: HashMap<&'a str, String>,
    step: HashMap<&'a str, String>,
    out: String,
}

/// A character that prints nothing of its own (Go's `unicode.IsPrint` is false
/// for it): controls, formatting marks, private use and non-characters.
fn unprintable(c: char) -> bool {
    c.is_control()
        || matches!(c as u32,
            0xad | 0x600..=0x605 | 0x61c | 0x6dd | 0x70f | 0x890..=0x891 | 0x8e2 | 0x180e
            | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0xe000..=0xf8ff
            | 0xfdd0..=0xfdef | 0xfeff | 0xfff0..=0xfffb | 0x110bd | 0x110cd
            | 0x13430..=0x1343f | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a | 0xe0000..=0xe007f
            | 0xf0000..=0x10ffff)
        || (c as u32) & 0xfffe == 0xfffe
}

/// A label as one line of printable text, cut to n characters: it is the net
/// author's text and goes between quotation marks.
fn plain(s: &str, n: usize) -> String {
    let kept: String = s
        .chars()
        .filter_map(|c| match c {
            c if c.is_whitespace() => Some(' '),
            '"' => Some('\''),
            c if unprintable(c) => None,
            c => Some(c),
        })
        .collect();
    let s = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() {
        return "(no name)".into();
    }
    if s.chars().count() > n {
        let cut: String = s.chars().take(n - 1).collect();
        return format!("{}…", cut.trim());
    }
    s
}

/// The quoted names of one kind: a label, or the id when there is none, with
/// the id added when two would read the same.
fn quoted(labels: &BTreeMap<String, String>, chars: usize) -> HashMap<&str, String> {
    let short: Vec<(&String, &String, String)> = labels
        .iter()
        .map(|(id, l)| (id, l, plain(l, chars)))
        .collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (_, _, s) in &short {
        *seen.entry(s).or_default() += 1;
    }
    let name = |(id, l, s): &(&String, &String, String)| {
        if seen[s.as_str()] > 1 && l != id {
            format!("\"{s}\" ({})", plain(id, chars))
        } else {
            format!("\"{s}\"")
        }
    };
    short.iter().map(|e| (e.0.as_str(), name(e))).collect()
}

fn number(n: f64) -> String {
    if n.abs() < 1e15 {
        return format!("{n}");
    }
    let s = format!("{n:e}");
    match s.split_once('e') {
        Some((m, e)) => format!("{m}e+{e:0>2}"),
        None => s,
    }
}

fn and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

impl<'a> Writer<'a> {
    fn new(r: &'a Reader, size: Size) -> Writer<'a> {
        Writer {
            r,
            size,
            left: BTreeMap::new(),
            place: quoted(&r.place_label, size.chars),
            step: quoted(&r.step_label, size.chars),
            out: String::new(),
        }
    }

    fn line(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn amount(&self, n: f64, colour: usize) -> String {
        match &self.r.colours {
            None => number(n),
            Some(c) => format!("{} {}", number(n), plain(&c[colour], self.size.chars)),
        }
    }

    /// Joins the first `max` items and says how many more there are; the ones
    /// not named are counted in `left_out` under `key`.
    fn list(&mut self, mut items: Vec<String>, max: usize, key: &'static str) -> String {
        if items.len() > max {
            let more = items.len() - max;
            *self.left.entry(key).or_default() += more;
            items.truncate(max);
            items.push(format!("{more} more"));
        }
        and(&items)
    }

    fn step_names(&self, ids: &[String]) -> Vec<String> {
        ids.iter()
            .map(|id| self.step[id.as_str()].clone())
            .collect()
    }

    fn text(&mut self, can: &CanHappen, sc: &Scenario) -> String {
        let r = self.r;
        let Size { items, chars, .. } = self.size;
        if r.name.trim().is_empty() {
            self.line("Here is what your model says.");
        } else {
            let name = plain(&r.name, chars);
            self.line(&format!("Here is what your model \"{name}\" says."));
        }
        if r.places.is_empty() && r.steps.is_empty() {
            self.line("Nothing yet: it keeps count of nothing and has no steps.");
            return std::mem::take(&mut self.out);
        }
        self.line("");
        self.line(&format!(
            "It keeps count of {} and has {}.",
            plural(r.places.len(), "thing", "things"),
            plural(r.steps.len(), "step", "steps")
        ));
        if let Some(colours) = &r.colours {
            let kinds: Vec<String> = colours.iter().map(|c| plain(c, chars)).collect();
            let n = plural(kinds.len(), "kind", "kinds");
            let kinds = self.list(kinds, items, "kinds");
            self.line(&format!("It tells {n} apart: {kinds}."));
        }
        if !r.places.is_empty() {
            let holds = self.holds(&r.count);
            self.line(&format!("At the start, {holds}"));
            self.limits();
        }
        if !r.unused.is_empty() {
            let names = r.unused.iter().map(|id| self.place[id.as_str()].clone());
            let names = names.collect();
            let names = self.list(names, items, "unused things");
            self.line(&format!("No step uses {names}."));
        }
        if !r.steps.is_empty() {
            self.line("");
            self.line("The steps:");
            for id in r.steps.iter().take(self.size.steps) {
                let step = self.step_text(id);
                self.line(&format!("- {step}"));
            }
            if r.steps.len() > self.size.steps {
                let more = r.steps.len() - self.size.steps;
                self.left.insert("steps", more);
                let more = plural(more, "more step is", "more steps are");
                self.line(&format!("- {more} not listed here."));
            }
            self.speeds();
            self.line("");
            self.vacuity(can);
            self.scenario(sc);
        }
        if r.strays > 0 {
            let n = plural(r.strays, "connection is", "connections are");
            self.line(&format!(
                "{n} ignored, for not joining a thing and a step of this model."
            ));
        }
        if r.odd {
            self.line("Some amounts here are not whole numbers. What can happen, and the run, are worked out in whole numbers.");
        }
        std::mem::take(&mut self.out)
    }

    /// What each place has: `"a" holds 2 and "b" holds 1; "c" is empty.`
    fn holds(&mut self, count: &HashMap<String, Vec<f64>>) -> String {
        let (mut full, mut empty) = (vec![], vec![]);
        for id in &self.r.places {
            let parts = self.parts(&count[id], |n| n != 0.0);
            let name = self.place[id.as_str()].clone();
            if parts.is_empty() {
                empty.push(name);
            } else {
                let kinds = self.list(parts, self.size.items, "kinds");
                full.push(format!("{name} holds {kinds}"));
            }
        }
        if full.is_empty() {
            return "everything is empty.".into();
        }
        let full = self.list(full, self.size.things, "things");
        match empty.len() {
            0 => format!("{full}."),
            1 => format!("{full}; {} is empty.", empty[0]),
            n if n <= self.size.items => format!("{full}; {} are empty.", and(&empty)),
            n => format!("{full}; the other {n} are empty."),
        }
    }

    fn parts(&self, count: &[f64], keep: fn(f64) -> bool) -> Vec<String> {
        let kept = count.iter().enumerate().filter(|(_, n)| keep(**n));
        kept.map(|(c, n)| self.amount(*n, c)).collect()
    }

    fn limits(&mut self) {
        let r = self.r;
        let mut capped = vec![];
        for id in &r.places {
            let parts = self.parts(&r.limit[id], |n| n > 0.0);
            if !parts.is_empty() {
                let kinds = self.list(parts, self.size.items, "kinds");
                capped.push(format!("{} holds at most {kinds}", self.place[id.as_str()]));
            }
        }
        if capped.is_empty() {
            return self.line("Nothing has an upper limit.");
        }
        let rest = match r.places.len() - capped.len() {
            0 => String::new(),
            1 => " The other one has no upper limit.".into(),
            n => format!(" The other {n} have no upper limit."),
        };
        let capped = self.list(capped, self.size.things, "limits");
        self.line(&format!(
            "{capped}; a step that would go past a limit cannot happen.{rest}"
        ));
    }

    fn step_text(&mut self, id: &str) -> String {
        let s = &self.r.by_id[id];
        let taken: HashSet<&String> = s.takes.iter().map(|a| &a.place).collect();
        let say = |w: &Self, a: &Arc, how: &str| {
            let place = &w.place[a.place.as_str()];
            format!("{} {how} {place}", w.amount(a.n, a.colour))
        };
        let takes: Vec<String> = s.takes.iter().map(|a| say(self, a, "from")).collect();
        let back = |a: &Arc| {
            if taken.contains(&a.place) {
                "back in"
            } else {
                "in"
            }
        };
        let puts: Vec<String> = s.puts.iter().map(|a| say(self, a, back(a))).collect();
        let needs: Vec<String> = s.needs.iter().map(|a| say(self, a, "in")).collect();
        let not: Vec<String> = s.not.iter().map(|a| self.ceiling(a)).collect();
        let (nothing_taken, nothing_put) = (takes.is_empty(), puts.is_empty());
        let mut list = |l| self.list(l, self.size.items, "step details");
        let mut t = match (nothing_taken, nothing_put) {
            (true, true) => " moves nothing.".to_string(),
            (true, false) => format!(" takes nothing and puts {}.", list(puts)),
            (false, true) => format!(" takes {} and puts nothing back.", list(takes)),
            (false, false) => format!(" takes {}, and puts {}.", list(takes), list(puts)),
        };
        if !needs.is_empty() {
            t += &format!(" It needs {} and leaves it there.", list(needs));
        }
        if !not.is_empty() {
            t += &format!(" It can only happen while {}.", list(not));
        }
        format!("{}{t}", self.step[id])
    }

    /// An inhibitor's condition: fewer than n.
    fn ceiling(&self, a: &Arc) -> String {
        let place = &self.place[a.place.as_str()];
        match &self.r.colours {
            None if a.n == 1.0 => format!("{place} is empty"),
            Some(c) if a.n == 1.0 => {
                format!("{place} holds no {}", plain(&c[a.colour], self.size.chars))
            }
            _ => format!("{place} holds fewer than {}", self.amount(a.n, a.colour)),
        }
    }

    fn speeds(&mut self) {
        let r = self.r;
        let speed = |id: &String| {
            let n = r.rate.get(id)?;
            Some(format!("{} {}", self.step[id.as_str()], number(*n)))
        };
        let parts: Vec<String> = r.steps.iter().filter_map(speed).collect();
        if !parts.is_empty() {
            let parts = self.list(parts, self.size.items, "speeds");
            self.line(&format!(
                "Speeds, used only when the model is played over time: {parts}."
            ));
        }
    }

    fn vacuity(&mut self, can: &CanHappen) {
        let items = self.size.items;
        if can.never.is_empty() && can.unknown.is_empty() {
            let every = if self.r.steps.len() == 1 {
                "The step can happen."
            } else {
                "Every step can happen in some run."
            };
            return self.line(every);
        }
        if can.yes.is_empty() && can.unknown.is_empty() {
            return self.line("No step can ever happen.");
        }
        if !can.yes.is_empty() {
            let l = self.list(self.step_names(&can.yes), items, "steps that can happen");
            self.line(&format!("{l} can happen in some run."));
        }
        if !can.never.is_empty() {
            let l = self.list(
                self.step_names(&can.never),
                items,
                "steps that never happen",
            );
            self.line(&format!("{l} can never happen, in any run."));
        }
        if !can.unknown.is_empty() {
            let l = self.list(self.step_names(&can.unknown), items, "steps not known");
            let n = plural(can.states as usize, "situation", "situations");
            self.line(&format!(
                "Unknown whether {l} can happen: the search stopped after {n}."
            ));
        }
    }

    fn scenario(&mut self, sc: &Scenario) {
        let r = self.r;
        let done = &sc.sequence[..sc.failed_at.unwrap_or(sc.sequence.len())];
        let mut moves = self.step_names(done);
        if moves.len() > self.size.moves {
            let more = moves.len() - self.size.moves;
            self.left.insert("moves", more);
            moves.truncate(self.size.moves);
            moves.push(format!("{more} more"));
        }
        let played = moves.join(", then ");
        let mut after: HashMap<String, Vec<f64>> = r
            .count
            .iter()
            .map(|(id, v)| (id.clone(), vec![0.0; v.len()]))
            .collect();
        for (n, v) in &sc.marking {
            let (id, c) = &r.base[n];
            if let Some(count) = after.get_mut(id) {
                count[*c] = *v as f64;
            }
        }
        let who = if sc.by_caller {
            "The run you gave"
        } else {
            "One possible run"
        };
        if let Some(at) = sc.failed_at {
            if !done.is_empty() {
                let holds = self.holds(&after);
                self.line(&format!("{who}: {played}. Then {holds}"));
            }
            let failed = &sc.sequence[at];
            let why = self.blocked(failed, &sc.marking);
            let why = self.list(why, self.size.items, "reasons");
            let step = &self.step[failed.as_str()];
            self.line(&format!(
                "{who} stops at step {}: {step} cannot happen then, because {why}.",
                at + 1
            ));
        } else if !done.is_empty() {
            let ends = if r.enabled(&sc.marking).is_empty() {
                " Nothing more can happen then."
            } else {
                " More can happen from there."
            };
            let holds = self.holds(&after);
            self.line(&format!("{who}: {played}. Then {holds}{ends}"));
        } else if sc.by_caller {
            self.line("The run you gave has no steps.");
        } // else the line above says that no step can ever happen
    }

    /// Why the firing rule refuses a step in a marking: every condition that is
    /// not met.
    fn blocked(&self, id: &str, m: &Marking) -> Vec<String> {
        let s = &self.r.by_id[id];
        let held = |a: &Arc| m.get(&a.node).copied().unwrap_or(0);
        let has = |a: &Arc| self.amount(held(a) as f64, a.colour);
        let want = |a: &Arc| self.amount(a.n, a.colour);
        let place = |a: &Arc| &self.place[a.place.as_str()];
        let mut why = vec![];
        for a in s.takes.iter().filter(|a| held(a) < a.n as i64) {
            why.push(format!(
                "it takes {} from {}, which holds {}",
                want(a),
                place(a),
                has(a)
            ));
        }
        for a in s.needs.iter().filter(|a| held(a) < a.n as i64) {
            why.push(format!(
                "it needs {} in {}, which holds {}",
                want(a),
                place(a),
                has(a)
            ));
        }
        for a in s.not.iter().filter(|a| held(a) >= a.n as i64) {
            why.push(format!(
                "it can only happen while {}, and it holds {}",
                self.ceiling(a),
                has(a)
            ));
        }
        for a in &s.puts {
            let taken = s.takes.iter().find(|t| t.node == a.node);
            let taken = taken.map_or(0, |t| t.n as i64);
            let limit = self.r.limit[&a.place][a.colour] as i64;
            if limit > 0 && held(a) - taken + a.n as i64 > limit {
                why.push(format!(
                    "{} would go past its limit of {}",
                    place(a),
                    self.amount(limit as f64, a.colour)
                ));
            }
        }
        if why.is_empty() {
            why.push("the engine's rule does not allow it".into());
        }
        why
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The words are the site's own, recorded there for every net it ships; the
    /// ones vendored here are read back the same.
    #[test]
    fn every_vendored_net_reads_back_as_recorded() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let golden = include_str!("../../tests/fixtures/native/readback.txt");
        let mut seen = 0;
        for entry in golden.split("=== ").skip(1) {
            let (path, want) = entry.split_once('\n').unwrap();
            let name = path.rsplit('/').next().unwrap();
            let file = match path.strip_suffix(name).unwrap() {
                "public/catalog/nets/" => here.join("vendor/pflow-xyz/nets").join(name),
                _ => here.join("tests/fixtures/native/landing").join(name),
            };
            let Ok(raw) = std::fs::read_to_string(file) else {
                assert!(
                    !path.starts_with("public/catalog/"),
                    "{path} is not vendored"
                );
                continue;
            };
            let doc: Value = serde_json::from_str(&raw).unwrap();
            let got = read(doc.as_object().unwrap(), &Options::default()).unwrap();
            assert_eq!(
                got["text"].as_str().unwrap(),
                want.strip_suffix('\n').unwrap(),
                "{path}"
            );
            seen += 1;
        }
        assert!(seen >= 28, "{seen} nets");
    }

    /// Any object is read, one with nothing in it included.
    #[test]
    fn a_document_with_no_parts_has_nothing_to_say() {
        let doc = json!({"name": "solo", "subnets": []});
        let got = read(doc.as_object().unwrap(), &Options::default()).unwrap();
        assert_eq!(got["text"], "Here is what your model \"solo\" says.\nNothing yet: it keeps count of nothing and has no steps.\n");
    }

    /// A label is the net author's text: it stays between its quotation marks,
    /// on its line, and short.
    #[test]
    fn a_label_stays_inside_its_quotation_marks() {
        assert_eq!(plain("a \"b\"\n\u{200b}c\u{7}", 60), "a 'b' c");
        assert_eq!(plain("  ", 60), "(no name)");
        assert_eq!(plain("abcdef", 4), "abc…");
        assert_eq!(number(1e15), "1e+15");
    }
}
