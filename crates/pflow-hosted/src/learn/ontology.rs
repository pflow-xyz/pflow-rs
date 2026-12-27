//! The part of the pflow ontology this crate carries: the catalog's parts
//! (everyday names, laws, chapters, the net each is at its defaults) and the
//! tutorial's lessons. Port of pflow-xyz `internal/ontology`, over the same
//! file.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const NT: &str = include_str!("../../vendor/pflow-xyz/catalog.nt");

const NS: &str = "https://ontology.pflow.xyz/ns#";
const TERM: &str = "https://ontology.pflow.xyz/term/";
const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const SCHEMA: &str = "https://schema.org/";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// One ready-made part's term.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The id `bundle_parts` gives it.
    pub id: String,
    pub iri: String,
    pub title: String,
    /// What a person might call it (`skos:altLabel`): judgment, sorted.
    pub names: Vec<String>,
    /// What it conserves at its defaults; empty when the catalog states no law.
    pub laws: Vec<String>,
    /// The book chapters that work through it.
    pub chapters: Vec<i64>,
    /// The net it is at its defaults.
    pub cid: String,
    /// The sealing contract that CID was computed under.
    pub seal: String,
}

/// A glossary concept.
#[derive(Clone, Debug, PartialEq)]
pub struct Concept {
    pub iri: String,
    pub label: String,
    /// In the copy only for one a lesson teaches.
    pub definition: String,
}

/// One step of a learning path.
#[derive(Clone, Debug, PartialEq)]
pub struct Lesson {
    pub id: String,
    pub label: String,
    pub payoff: String,
    pub teaches: Concept,
    /// Lesson ids, in path order.
    pub needs: Vec<String>,
    pub levels: Vec<String>,
    pub paths: Vec<String>,
    pub chapter: i64,
    /// Empty for the lesson that runs the person's own net.
    pub cid: String,
    pub tools: Vec<String>,
    pub position: i64,
    pub minutes: i64,
}

impl Lesson {
    /// A lesson nothing checks: it has no net of its own.
    pub fn free(&self) -> bool {
        self.cid.is_empty()
    }
}

/// An adoption level.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub id: String,
    pub label: String,
    pub definition: String,
}

/// A learning path.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub id: String,
    pub label: String,
    pub description: String,
}

/// The vendored copy, read.
#[derive(Debug, Default)]
pub struct Catalog {
    /// By id.
    pub parts: Vec<Part>,
    /// By position.
    pub lessons: Vec<Lesson>,
    pub levels: Vec<Level>,
    pub paths: Vec<Path>,
    /// Every glossary concept, by IRI.
    pub concepts: Vec<Concept>,
}

impl Catalog {
    /// A glossary concept by the last part of its IRI ("deadlock").
    pub fn concept(&self, slug: &str) -> Option<&Concept> {
        let iri = format!("{TERM}{slug}");
        let i = self.concepts.binary_search_by(|c| c.iri.cmp(&iri)).ok()?;
        self.concepts.get(i)
    }

    pub fn part(&self, id: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
}

/// The vendored copy, read once.
pub fn load() -> Result<&'static Catalog, String> {
    static CATALOG: OnceLock<Result<Catalog, String>> = OnceLock::new();
    CATALOG
        .get_or_init(|| parse(NT))
        .as_ref()
        .map_err(Clone::clone)
}

type Graph = BTreeMap<String, BTreeMap<String, Vec<String>>>;

/// `<s> <p> <o> .` or `<s> <p> "literal"[^^<t>|@lang] .`: the only two forms
/// in the file.
fn triple(line: &str) -> Option<(&str, &str, String)> {
    let rest = line.strip_prefix('<')?;
    let (s, rest) = rest.split_once("> <")?;
    let (p, rest) = rest.split_once("> ")?;
    let o = rest.strip_suffix(" .")?;
    if let Some(iri) = o.strip_prefix('<') {
        return Some((s, p, iri.strip_suffix('>')?.to_string()));
    }
    let body = o.strip_prefix('"')?;
    let mut escaped = false;
    let end = body.char_indices().find_map(|(i, c)| {
        if escaped {
            escaped = false;
            return None;
        }
        match c {
            '\\' => {
                escaped = true;
                None
            }
            '"' => Some(i),
            _ => None,
        }
    })?;
    // N-Triples' escapes are JSON's, apart from \U and \', which the file does
    // not use (an unreadable literal is an error, not a skipped line).
    let text = serde_json::from_str(&o[..end + 2]).ok()?;
    Some((s, p, text))
}

struct Reader {
    graph: Graph,
    missing: Vec<String>,
}

impl Reader {
    fn all(&self, iri: &str, prop: &str) -> &[String] {
        self.graph
            .get(iri)
            .and_then(|n| n.get(prop))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn one(&mut self, iri: &str, prop: &str) -> String {
        match self.all(iri, prop) {
            [v] => v.clone(),
            v => {
                let n = v.len();
                self.missing.push(format!("{iri} has {n} of {prop}"));
                String::new()
            }
        }
    }

    fn ints(&mut self, iri: &str, prop: &str) -> Vec<i64> {
        let mut out = vec![];
        for v in self.all(iri, prop).to_vec() {
            match v.parse() {
                Ok(n) => out.push(n),
                Err(_) => self.missing.push(format!("{iri}: {prop} is {v:?}")),
            }
        }
        out.sort_unstable();
        out
    }

    fn sorted(&self, iri: &str, prop: &str) -> Vec<String> {
        let mut out = self.all(iri, prop).to_vec();
        out.sort();
        out
    }

    /// The `skos:notation` of each thing a property names, sorted.
    fn notations(&mut self, iri: &str, prop: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .all(iri, prop)
            .to_vec()
            .iter()
            .map(|i| self.one(i, &format!("{SKOS}notation")))
            .collect();
        out.sort();
        out
    }
}

fn parse(nt: &str) -> Result<Catalog, String> {
    let mut graph = Graph::new();
    for (i, line) in nt.trim().lines().enumerate() {
        let (s, p, o) =
            triple(line).ok_or_else(|| format!("ontology copy, line {}: not a triple", i + 1))?;
        graph
            .entry(s.to_string())
            .or_default()
            .entry(p.to_string())
            .or_default()
            .push(o);
    }
    let iris: Vec<String> = graph.keys().cloned().collect();
    let mut r = Reader {
        graph,
        missing: vec![],
    };
    let mut c = Catalog::default();
    let ns = |p: &str| format!("{NS}{p}");
    let skos = |p: &str| format!("{SKOS}{p}");
    let schema = |p: &str| format!("{SCHEMA}{p}");
    let label = format!("{RDFS}label");
    for iri in &iris {
        let types: BTreeSet<String> = r.all(iri, RDF_TYPE).iter().cloned().collect();
        let is = |class: &str| types.contains(&ns(class));
        if iri.starts_with(TERM) {
            c.concepts.push(Concept {
                label: r.one(iri, &skos("prefLabel")),
                definition: match r.all(iri, &skos("definition")) {
                    [d] => d.clone(),
                    _ => String::new(),
                },
                iri: iri.clone(),
            });
        } else if is("NetPattern") {
            let net = r.one(iri, &ns("defaultInstance"));
            let mut laws: Vec<String> = r
                .all(iri, &ns("hasInvariant"))
                .to_vec()
                .iter()
                .map(|law| r.one(law, &ns("constraintExpr")))
                .collect();
            laws.sort();
            c.parts.push(Part {
                id: r.one(iri, &skos("notation")),
                iri: iri.clone(),
                title: r.one(iri, &skos("prefLabel")),
                names: r.sorted(iri, &skos("altLabel")),
                laws,
                chapters: r.ints(iri, &ns("coveredInChapter")),
                cid: r.one(&net, &ns("modelCID")),
                seal: r.one(&net, &ns("sealedUnder")),
            });
        } else if is("Lesson") {
            let concept = r.one(iri, &schema("teaches"));
            let time = r.one(iri, &schema("timeRequired"));
            let net = r.all(iri, &ns("exampleNet")).first().cloned();
            c.lessons.push(Lesson {
                id: r.one(iri, &skos("notation")),
                label: r.one(iri, &label),
                payoff: r.one(iri, &schema("description")),
                teaches: Concept {
                    label: r.one(&concept, &skos("prefLabel")),
                    definition: r.one(&concept, &skos("definition")),
                    iri: concept,
                },
                needs: r.notations(iri, &schema("competencyRequired")),
                levels: r.notations(iri, &ns("adoptionLevel")),
                paths: r.notations(iri, &ns("inPath")),
                chapter: r
                    .ints(iri, &ns("coveredInChapter"))
                    .first()
                    .copied()
                    .unwrap_or(0),
                cid: net.map(|n| r.one(&n, &ns("modelCID"))).unwrap_or_default(),
                tools: r.sorted(iri, &ns("tool")),
                position: r
                    .ints(iri, &schema("position"))
                    .first()
                    .copied()
                    .unwrap_or(0),
                minutes: time
                    .strip_prefix("PT")
                    .and_then(|t| t.strip_suffix('M'))
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(0),
            });
        } else if is("AdoptionLevel") {
            c.levels.push(Level {
                id: r.one(iri, &skos("notation")),
                label: r.one(iri, &skos("prefLabel")),
                definition: r.one(iri, &skos("definition")),
            });
        } else if is("LearningPath") {
            c.paths.push(Path {
                id: r.one(iri, &skos("notation")),
                label: r.one(iri, &label),
                description: r.one(iri, &schema("description")),
            });
        }
    }
    if !r.missing.is_empty() {
        r.missing.sort();
        return Err(format!("ontology copy: {}", r.missing.join("; ")));
    }
    c.parts.sort_by(|a, b| a.id.cmp(&b.id));
    c.lessons.sort_by_key(|l| l.position);
    c.levels.sort_by(|a, b| a.id.cmp(&b.id));
    c.paths.sort_by(|a, b| a.id.cmp(&b.id));
    let order: BTreeMap<String, usize> = c
        .lessons
        .iter()
        .enumerate()
        .map(|(i, l)| (l.id.clone(), i))
        .collect();
    for l in &mut c.lessons {
        l.needs.sort_by_key(|n| order.get(n).copied());
    }
    Ok(c)
}

// ---- find ----

/// A part found by plain words: the label that matched best, the words of the
/// question it has, and those no label of the part has. A person sees both,
/// because a part that shares a word is not always the thing they meant.
#[derive(Debug)]
pub struct Match<'a> {
    pub part: &'a Part,
    pub label: String,
    pub words: Vec<String>,
    pub missing: Vec<String>,
    /// The question is one of its labels.
    pub exact: bool,
    label_hit: usize,
}

/// Words that say nothing about which part is meant.
const STOP: &str = "a an the and or of for to in on at by with from is are be it its that this some my our your me i we you want need find something thing kind like then when where which how what do does can part parts model net";

/// Folds the endings an everyday phrase varies in (retry, retries, retrying),
/// so a match is by word and not by spelling. Bytes, as in Go: both sides go
/// through it, so it only has to be consistent.
fn stem(w: &str) -> Vec<u8> {
    let mut w = w.as_bytes();
    for s in [
        "ing", "ies", "als", "al", "ers", "er", "ed", "es", "s", "e", "y",
    ] {
        if w.len() >= s.len() + 4 && w.ends_with(s.as_bytes()) {
            w = &w[..w.len() - s.len()];
            break;
        }
    }
    let n = w.len();
    if n > 4 && w[n - 1] == w[n - 2] {
        w = &w[..n - 1]; // batching, batch; stopping, stop
    }
    w.strip_suffix(b"y").unwrap_or(w).to_vec()
}

fn split(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// The stems of a label, and of each pair of neighbours written as one word
/// ("back off" is also "backoff").
fn index(label: &str) -> BTreeSet<Vec<u8>> {
    let ws = split(label);
    let mut out: BTreeSet<Vec<u8>> = ws.iter().map(|w| stem(w)).collect();
    out.extend(ws.windows(2).map(|p| stem(&format!("{}{}", p[0], p[1]))));
    out
}

impl Catalog {
    /// The parts whose labels have the most of the phrase's words: the title,
    /// the id and the everyday names, nothing else. Every part tied at the
    /// top, an exact label first, and nothing when no word matches.
    pub fn find(&self, phrase: &str) -> Vec<Match<'_>> {
        let words = split(phrase);
        let mut seen = BTreeSet::new();
        let ask: Vec<(&String, Vec<u8>)> = words
            .iter()
            .filter(|w| !STOP.split(' ').any(|s| s == w.as_str()))
            .map(|w| (w, stem(w)))
            .filter(|(_, s)| seen.insert(s.clone()))
            .collect();
        let whole = words.join(" ");
        let mut out: Vec<Match> = vec![];
        for part in &self.parts {
            let mut m = Match {
                part,
                label: String::new(),
                words: vec![],
                missing: vec![],
                exact: false,
                label_hit: 0,
            };
            let mut hit = BTreeSet::new();
            for label in [&part.title, &part.id].into_iter().chain(&part.names) {
                if !whole.is_empty() && split(label).join(" ") == whole {
                    m.exact = true;
                    m.label = label.clone();
                }
                let idx = index(label);
                let mut n = 0;
                for (word, stem) in &ask {
                    if idx.contains(stem) {
                        hit.insert(word.as_str());
                        n += 1;
                    }
                }
                if n > m.label_hit {
                    m.label_hit = n;
                    if !m.exact {
                        m.label = label.clone();
                    }
                }
            }
            for (word, _) in &ask {
                let list = if hit.contains(word.as_str()) {
                    &mut m.words
                } else {
                    &mut m.missing
                };
                list.push((*word).clone());
            }
            if !m.words.is_empty() || m.exact {
                out.push(m);
            }
        }
        let best = out.iter().map(|m| m.words.len()).max().unwrap_or(0);
        out.retain(|m| m.exact || m.words.len() == best);
        out.sort_by(|a, b| b.exact.cmp(&a.exact).then(b.label_hit.cmp(&a.label_hit)));
        out
    }
}
