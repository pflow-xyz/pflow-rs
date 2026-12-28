//! The Shape A reader held to the pflow net JSON Schema,
//! <https://pflow.xyz/schema/net.json>.
//!
//! `tests/fixtures/net-schema/` holds byte-identical copies of the schema and
//! its shared vectors from pflow-xyz (`internal/netschema/`), pinned in
//! `pflow-xyz.lock`. Three things are checked:
//!
//! 1. Every vector gets the verdict a draft 2020-12 validator gives it (the
//!    `schema` field, recorded by pflow-xyz with a real validator), from
//!    [`check`], a strict interpreter of the keywords the schema uses. The
//!    interpreter refuses any keyword or pattern it does not know, so the
//!    schema cannot outgrow it without this test failing.
//! 2. The reader's vocabulary: the fields `ShapeADocument`, `RawPlace`,
//!    `RawTransition` and `RawArc` deserialize are read off serde itself (a
//!    deserializer that records the field list `deserialize_struct` is given),
//!    and must be schema keys. The schema keys the reader does not read are
//!    listed here, so a key added to the schema fails until someone decides.
//! 3. Every net document in this repository's JSON files validates and parses.
//!
//! No dependency beyond pflow-core's own serde and serde_json.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::de::{self, Deserialize, Visitor};
use serde_json::Value;

use pflow_core::json::{RawArc, RawPlace, RawTransition, ShapeADocument};

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/net-schema")
        .join(name);
    let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_slice(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

// ---- 1. a strict interpreter of the schema's keywords ----

/// Keywords that only annotate.
const ANNOTATIONS: &[&str] = &[
    "$schema",
    "$id",
    "$comment",
    "$defs",
    "title",
    "description",
];

/// The patterns the schema uses, each as the predicate it means. An unknown
/// pattern is a test failure, not a pass.
fn pattern_matches(pattern: &str, s: &str) -> bool {
    match pattern {
        // contains a non-whitespace character
        "\\S" => s.chars().any(|c| !c.is_whitespace()),
        // one line, with a non-whitespace character
        "^[^\\r\\n]*[^\\s][^\\r\\n]*$" => !s.contains(['\r', '\n']) && s.chars().any(|c| !c.is_whitespace()),
        "^[A-Za-z0-9_]+$" => !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        other => panic!("the schema uses pattern {other:?}, which this test does not interpret: add it to pattern_matches"),
    }
}

fn type_matches(t: &str, v: &Value) -> bool {
    match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "number" => v.is_number(),
        // JSON Schema: a number with no fractional part (1.0 is an integer).
        "integer" => v.as_f64().is_some_and(|f| f.fract() == 0.0),
        other => panic!("unknown type {other:?}"),
    }
}

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// Checks `v` against `node`, a subschema of `root`. Errors carry the path.
fn check(root: &Value, node: &Value, v: &Value, path: &str) -> Result<(), String> {
    let obj = match node {
        Value::Bool(true) => return Ok(()),
        Value::Bool(false) => return Err(format!("{path}: not allowed")),
        Value::Object(o) => o,
        _ => panic!("{path}: a subschema must be an object or a boolean"),
    };
    for (k, kw) in obj {
        match k.as_str() {
            k if ANNOTATIONS.contains(&k) => {}
            "$ref" => {
                let r = kw.as_str().expect("$ref is a string");
                let name = r.strip_prefix("#/$defs/").unwrap_or_else(|| panic!("only local #/$defs refs are interpreted, not {r}"));
                check(root, &root["$defs"][name], v, path)?;
            }
            "type" => {
                let ok = match kw {
                    Value::String(t) => type_matches(t, v),
                    Value::Array(ts) => ts.iter().any(|t| type_matches(t.as_str().unwrap(), v)),
                    _ => panic!("bad type"),
                };
                if !ok {
                    return Err(format!("{path}: not of type {kw}"));
                }
            }
            "const" => {
                if !json_eq(kw, v) {
                    return Err(format!("{path}: not {kw}"));
                }
            }
            "enum" => {
                if !kw.as_array().unwrap().iter().any(|e| json_eq(e, v)) {
                    return Err(format!("{path}: not one of {kw}"));
                }
            }
            "not" => {
                if check(root, kw, v, path).is_ok() {
                    return Err(format!("{path}: matches a 'not'"));
                }
            }
            "anyOf" => {
                if !kw.as_array().unwrap().iter().any(|s| check(root, s, v, path).is_ok()) {
                    return Err(format!("{path}: matches no anyOf branch"));
                }
            }
            "minimum" => {
                if let Some(f) = v.as_f64() {
                    if f < kw.as_f64().unwrap() {
                        return Err(format!("{path}: below {kw}"));
                    }
                }
            }
            "minLength" | "maxLength" => {
                if let Some(s) = v.as_str() {
                    let n = s.chars().count() as u64; // code points, as JSON Schema counts
                    let bound = kw.as_u64().unwrap();
                    if (k == "minLength" && n < bound) || (k == "maxLength" && n > bound) {
                        return Err(format!("{path}: length {n} against {k} {bound}"));
                    }
                }
            }
            "pattern" => {
                if let Some(s) = v.as_str() {
                    if !pattern_matches(kw.as_str().unwrap(), s) {
                        return Err(format!("{path}: does not match {kw}"));
                    }
                }
            }
            "required" => {
                if let Some(o) = v.as_object() {
                    for r in kw.as_array().unwrap() {
                        if !o.contains_key(r.as_str().unwrap()) {
                            return Err(format!("{path}: missing {r}"));
                        }
                    }
                }
            }
            "items" => {
                if let Some(a) = v.as_array() {
                    for (i, e) in a.iter().enumerate() {
                        check(root, kw, e, &format!("{path}/{i}"))?;
                    }
                }
            }
            "propertyNames" => {
                if let Some(o) = v.as_object() {
                    for key in o.keys() {
                        check(root, kw, &Value::String(key.clone()), &format!("{path}/{key} (name)"))?;
                    }
                }
            }
            "properties" | "additionalProperties" => {
                if let Some(o) = v.as_object() {
                    let props = obj.get("properties").and_then(Value::as_object);
                    for (key, val) in o {
                        let p = format!("{path}/{key}");
                        match props.and_then(|ps| ps.get(key)) {
                            Some(s) if k == "properties" => check(root, s, val, &p)?,
                            None if k == "additionalProperties" => check(root, kw, val, &p)?,
                            _ => {}
                        }
                    }
                }
            }
            other => panic!("the schema uses keyword {other:?} at {path}, which this test does not interpret: add it to check"),
        }
    }
    Ok(())
}

fn validate(schema: &Value, v: &Value) -> Result<(), String> {
    check(schema, schema, v, "")
}

#[test]
fn shared_vectors_get_the_validators_verdicts() {
    let schema = fixture("net.schema.json");
    let cases = fixture("cases.json");
    let cases = cases["cases"].as_array().expect("cases");
    assert!(!cases.is_empty());
    let mut wrong = Vec::new();
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let want = c["schema"].as_bool().unwrap();
        let got = validate(&schema, &c["doc"]);
        if got.is_ok() != want {
            wrong.push(format!(
                "{name}: interpreter says {got:?}, the vector says valid={want}"
            ));
        }
        // A net the schema accepts, the reader reads, unless the vector says
        // the Go and Rust readers refuse it (a guard).
        if want {
            let raw = serde_json::to_vec(&c["doc"]).unwrap();
            let reads = c.get("reader").and_then(Value::as_bool).unwrap_or(true);
            match pflow_core::json::from_json(&raw) {
                Err(e) if reads => wrong.push(format!(
                    "{name}: the schema accepts it, from_json refuses it: {e}"
                )),
                Ok(_) if !reads => wrong.push(format!(
                    "{name}: from_json reads a net the vector says it refuses"
                )),
                _ => {}
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---- 2. the reader's vocabulary, read off serde ----

/// A deserializer that answers every request with an error, recording the
/// field list a derived `Deserialize` passes to `deserialize_struct`.
struct FieldNames(Option<&'static [&'static str]>);

#[derive(Debug)]
struct Stop;
impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stop")
    }
}
impl std::error::Error for Stop {}
impl de::Error for Stop {
    fn custom<T: std::fmt::Display>(_: T) -> Self {
        Stop
    }
}

impl<'de> de::Deserializer<'de> for &mut FieldNames {
    type Error = Stop;
    fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Stop> {
        Err(Stop)
    }
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        fields: &'static [&'static str],
        _: V,
    ) -> Result<V::Value, Stop> {
        self.0 = Some(fields);
        Err(Stop)
    }
    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map enum identifier ignored_any
    }
}

fn fields_of<T: for<'de> Deserialize<'de>>() -> BTreeSet<String> {
    let mut d = FieldNames(None);
    let _ = T::deserialize(&mut d);
    d.0.expect("a struct")
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn schema_keys(schema: &Value, part: &str) -> BTreeSet<String> {
    let node = if part == "net" {
        schema
    } else {
        &schema["$defs"][part]
    };
    node["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

#[test]
fn reader_reads_only_schema_keys_and_names_the_rest() {
    let schema = fixture("net.schema.json");
    // The schema keys pflow-core's Shape A reader does not read. A key added to
    // the schema fails here until it is read, or listed with the others.
    let not_read: &[(&str, BTreeSet<String>, &[&str])] = &[
        (
            "net",
            fields_of::<ShapeADocument>(),
            &[
                "@context",
                "@type",
                "@version",
                "author",
                "description",
                "goals",
                "name",
                "parents",
                "views",
            ],
        ),
        ("Place", fields_of::<RawPlace>(), &["@type", "description"]),
        (
            "Transition",
            fields_of::<RawTransition>(),
            &["@type", "description", "rate"],
        ),
        ("Arc", fields_of::<RawArc>(), &["@type"]),
    ];
    let mut wrong = Vec::new();
    for (part, read, listed) in not_read {
        let keys = schema_keys(&schema, part);
        for f in read {
            if !keys.contains(f) {
                wrong.push(format!(
                    "{part}: the reader reads {f:?}, which the schema does not have"
                ));
            }
        }
        let unread: Vec<&String> = keys.difference(read).collect();
        let listed: Vec<String> = listed.iter().map(|s| s.to_string()).collect();
        if unread.iter().map(|s| s.as_str()).collect::<Vec<_>>()
            != listed.iter().map(|s| s.as_str()).collect::<Vec<_>>()
        {
            wrong.push(format!("{part}: schema keys the reader does not read are {unread:?}; this test lists {listed:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn field_introspection_sees_the_reader() {
    // Guards the trick above: it must see real field lists, not empty ones.
    assert!(fields_of::<RawArc>().contains("inhibitTransition"));
    assert!(fields_of::<ShapeADocument>().contains("@id"));
}

// ---- 3. every net document in the repository ----

fn is_net(v: &Value) -> bool {
    v.get("places").is_some_and(Value::is_object)
        && v.get("transitions").is_some_and(Value::is_object)
        && v.get("arcs").is_some()
}

fn find_nets(file: &str, ptr: String, v: &Value, out: &mut Vec<(String, String, Value)>) {
    if is_net(v) {
        out.push((file.to_string(), ptr, v.clone()));
        return;
    }
    match v {
        Value::Object(o) => o
            .iter()
            .for_each(|(k, e)| find_nets(file, format!("{ptr}/{k}"), e, out)),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .for_each(|(i, e)| find_nets(file, format!("{ptr}/{i}"), e, out)),
        _ => {}
    }
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String, Value)>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let rel = p
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if p.is_dir() {
            if name.starts_with('.')
                || name == "target"
                || name == "node_modules"
                || name.starts_with("bazel-")
            {
                continue;
            }
            walk(&p, root, out);
        } else if name.ends_with(".json") || name.ends_with(".jsonld") {
            if let Ok(v) = serde_json::from_slice::<Value>(&std::fs::read(&p).unwrap()) {
                find_nets(&rel, String::new(), &v, out);
            }
        }
    }
}

/// Net-shaped objects that are not net documents.
fn not_a_document(file: &str, ptr: &str) -> bool {
    // the vectors (valid and invalid on purpose) and the schema itself
    file.starts_with("crates/pflow-core/tests/fixtures/net-schema/")
        // go-pflow's parsed and colour-unfolded forms beside each golden's input
        || (file.starts_with("crates/pflow-parser/tests/fixtures/editor-shape/") && (ptr == "/parsed" || ptr == "/expanded"))
        // the hosted tools' JSON Schema of a net argument: it says what arcs are, it has none
        || (file == "crates/pflow-wasm/mcp/hosted-tools.json"
            && ptr.starts_with("/tools/")
            && ptr.ends_with("/inputSchema/properties/net/properties"))
}

/// Nets kept malformed on purpose, each with its reason. The test fails if one
/// starts validating, so the list cannot outlive its reason.
const EXPECT_INVALID: &[(&str, &str)] = &[
    (
        "crates/pflow-canon/tests/fixtures/edge/bad-role.jsonld",
        "a numeric role, for shape_cid's refusal",
    ),
    (
        "crates/pflow-canon/tests/fixtures/edge/colors-fractional.jsonld",
        "fractional, negative, null and string components, for shape_cid's number reading",
    ),
    (
        "crates/pflow-canon/tests/fixtures/edge/guards.jsonld",
        "a bare scalar weight, the legacy form readers still accept",
    ),
    (
        "crates/pflow-hosted/tests/fixtures/nets/agreement/guard-not-text.jsonld",
        "a guard that is a number, for the refusal pflow.xyz/mcp gives it",
    ),
    (
        "crates/pflow-hosted/tests/fixtures/nets/local/edge.json",
        "malformed numbers, for the hosted tools' refusals",
    ),
    (
        "crates/pflow-reachability/tests/coffee-machine.model.json",
        "pflow-polyglot's coffee machine in its own shape (modelType, scalar vectors, inhibit)",
    ),
    (
        "crates/pflow-wasm/mcp/test-corpus/public/go-pflow-sir_model.json",
        "a snapshot of go-pflow's example from before it moved to vectors",
    ),
    (
        "crates/pflow-wasm/mcp/test-corpus/public/go-pflow-sudoku-4x4.jsonld",
        "a snapshot of go-pflow's example from before its arcs were typed Arrow",
    ),
];

#[test]
fn every_net_document_in_the_repository_validates() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("Cargo.lock").exists() {
        // Under Bazel the sandbox holds this crate's files only.
        eprintln!("skip: the workspace root is not visible; cargo test runs this");
        return;
    }
    let root = root.canonicalize().unwrap();
    let schema = fixture("net.schema.json");
    let mut nets = Vec::new();
    walk(&root, &root, &mut nets);
    let mut wrong = Vec::new();
    let mut seen_invalid = BTreeSet::new();
    let mut checked = 0;
    for (file, ptr, doc) in &nets {
        if not_a_document(file, ptr) {
            continue;
        }
        let verdict = validate(&schema, doc);
        if let Some((_, why)) = EXPECT_INVALID.iter().find(|(f, _)| f == file) {
            seen_invalid.insert(file.clone());
            if verdict.is_ok() {
                wrong.push(format!(
                    "{file} validates, but is listed as invalid ({why}): take it off the list"
                ));
            }
            continue;
        }
        checked += 1;
        if let Err(e) = verdict {
            wrong.push(format!("{file}#{ptr}: {e}"));
            continue;
        }
        // The reader refuses a guarded net, and reads every other.
        let guarded = doc["transitions"].as_object().is_some_and(|ts| {
            ts.values()
                .any(|t| t["guard"].as_str().is_some_and(|g| !g.trim().is_empty()))
        });
        match pflow_core::json::from_json(&serde_json::to_vec(doc).unwrap()) {
            Err(e) if !guarded => wrong.push(format!(
                "{file}#{ptr}: validates, but from_json refuses it: {e}"
            )),
            Ok(_) if guarded => {
                wrong.push(format!("{file}#{ptr}: from_json reads a net with a guard"))
            }
            _ => {}
        }
    }
    for (file, _) in EXPECT_INVALID {
        if !seen_invalid.contains(*file) {
            wrong.push(format!("{file} is listed as invalid but was not found"));
        }
    }
    assert!(
        checked >= 100,
        "checked only {checked} nets; the walk is broken"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    eprintln!("{checked} nets validate");
}
