//! The pflow model record: a model's lineage, licence, verdict and marks.
//!
//! A net's CID hashes its sealed JSON-LD, so anything written inside the net
//! moves the CID. Lineage, licence, a curator's verdict and the marks a reader
//! pins to places and transitions must not: a signature over the CID cannot sit
//! inside what the CID hashes, and judging a model must not make a new model.
//! So the record is its own small JSON-LD object (`@type` `ModelRecord`) that
//! names the model by CID (`modelCID`) and may carry the net itself (`model`).
//! The net document, its `cid` and its `shape_cid` are unchanged.
//!
//! The spec is shared with go-pflow (`lineage`) and pflow-xyz:
//! <https://github.com/pflow-xyz/pflow-xyz/blob/main/docs/lineage.md>. The
//! conformance vectors in `tests/fixtures/record-vectors.json` are the
//! contract every implementation passes.
//!
//! - [`parse`] reads a record, rewrites kind aliases (`merge` to `cross`,
//!   `compose` to `graft`), applies the defaults (`license` `CC0-1.0`,
//!   `visibility` `public`, `@context`, `@type`) and refuses an invalid one
//!   with a [`FieldError`] naming the field at fault.
//! - [`Record::to_value`] (and `Serialize`) writes the normalised record back;
//!   keys this crate does not know are kept as they were read.
//! - [`signing_payload`] is the exact text a signature covers: the RFC 8785
//!   canonical JSON of the signed fields.
//! - [`fork`], [`fork_warnings`], [`Record::storable_on_server`] and
//!   [`prov_embed`] carry the licence rules.
//!
//! When a record carries `model`, `modelCID` must be that net's CID. This
//! crate has no sealer, so it does not check that; a caller that has one
//! (pflow-tokenmodel's `compute_cid`, pflow-hosted's `cid`) should.

mod jcs;

// The README's example runs as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub use jcs::canonicalize;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::fmt;

/// The record's `@context`, added when absent.
pub const CONTEXT: &str = "https://pflow.xyz/schema";

/// The record's `@type`. A record with any other `@type` is refused.
pub const RECORD_TYPE: &str = "ModelRecord";

/// The fields a signature covers when `signature.signedFields` is absent.
/// `verdict`, `judgedBy` and `marks` are left out on purpose, so a judgement
/// can change without breaking a signature.
pub const DEFAULT_SIGNED_FIELDS: [&str; 6] = [
    "modelCID",
    "derivedFrom",
    "madeWith",
    "license",
    "visibility",
    "author",
];

/// The most characters `madeWith` may hold.
pub const MADE_WITH_MAX_CHARS: usize = 200;

/// The most characters a mark's `note` may hold.
pub const MARK_NOTE_MAX_CHARS: usize = 2000;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// A refused record. `field` names the field at fault exactly as the
/// conformance vectors' `error` does (`modelCID`, `derivedFrom`, `kind`,
/// `license`, `visibility`, `verdict`, `targetKind`, ...). A document that is
/// not a JSON object at all is refused with field `record`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

impl FieldError {
    fn new(field: &str, message: impl Into<String>) -> Self {
        FieldError {
            field: field.to_string(),
            message: message.into(),
        }
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

impl std::error::Error for FieldError {}

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        $name:ident, field = $field:literal {
            $( $(#[$vmeta:meta])* $variant:ident = $id:literal ),+ $(,)?
        }
        aliases { $( $alias:literal => $target:ident ),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant ),+
        }

        impl $name {
            /// Every value, in the spec's order.
            pub const ALL: &'static [$name] = &[$( $name::$variant ),+];

            /// The exact id written in a record.
            pub fn id(self) -> &'static str {
                match self {
                    $( $name::$variant => $id ),+
                }
            }

            /// Reads an id (or a read alias). Exact: no case folding.
            pub fn from_id(s: &str) -> Option<Self> {
                match s {
                    $( $id => Some($name::$variant), )+
                    $( $alias => Some($name::$target), )*
                    _ => None,
                }
            }

            fn read(v: &Value) -> Result<Self, FieldError> {
                let s = v.as_str().ok_or_else(|| {
                    FieldError::new($field, format!("must be a string, one of {}", Self::listing()))
                })?;
                Self::from_id(s).ok_or_else(|| {
                    FieldError::new($field, format!("{s:?} is not one of {}", Self::listing()))
                })
            }

            fn listing() -> String {
                [$( $id ),+].join(", ")
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.id())
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.id())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = Value::deserialize(d)?;
                Self::read(&v).map_err(serde::de::Error::custom)
            }
        }
    };
}

string_enum! {
    /// What others may do with a model. Exactly three ids; "unlicensed" and
    /// loose spellings (`cc0`, `CC0`, `cc-by`) are refused when a record is
    /// read. Private is a [`Visibility`], not a licence.
    #[derive(Default)]
    License, field = "license" {
        /// CC0 1.0: no rights reserved. The default.
        #[default]
        Cc0 = "CC0-1.0",
        /// CC BY 4.0: reuse with credit.
        CcBy4 = "CC-BY-4.0",
        /// All rights reserved: reuse needs the author's permission.
        AllRightsReserved = "all-rights-reserved",
    }
    aliases {}
}

impl License {
    /// The licence's URL, as a model page's JSON-LD `license` gives it. All
    /// rights reserved has none.
    pub fn url(self) -> Option<&'static str> {
        match self {
            License::Cc0 => Some("https://creativecommons.org/publicdomain/zero/1.0/"),
            License::CcBy4 => Some("https://creativecommons.org/licenses/by/4.0/"),
            License::AllRightsReserved => None,
        }
    }

    /// A Creative Commons licence (CC0 1.0 or CC BY 4.0).
    pub fn is_creative_commons(self) -> bool {
        !matches!(self, License::AllRightsReserved)
    }
}

string_enum! {
    /// Whether a model may leave the machine it was made on.
    #[derive(Default)]
    Visibility, field = "visibility" {
        /// The default.
        #[default]
        Public = "public",
        /// Never stored or shared.
        Private = "private",
    }
    aliases {}
}

string_enum! {
    /// The kind of a lineage edge. `merge` is read as `cross` and `compose` as
    /// `graft`; only the canonical names are written.
    EdgeKind, field = "kind" {
        /// Branched from the parent to try something different. A model is a
        /// fork of at most one model.
        Fork = "fork",
        /// One of two or more parents merged into this model.
        Cross = "cross",
        /// Part of the parent (a subnet, a pattern) composed into this model.
        Graft = "graft",
        /// The same model made more precise or corrected.
        Refine = "refine",
    }
    aliases { "merge" => Cross, "compose" => Graft }
}

string_enum! {
    /// A curator's judgement. Absent means not judged.
    Verdict, field = "verdict" {
        Keep = "keep",
        Drop = "drop",
        Star = "star",
    }
    aliases {}
}

string_enum! {
    /// What a mark is pinned to.
    TargetKind, field = "targetKind" {
        Place = "place",
        Transition = "transition",
    }
    aliases {}
}

// ---------------------------------------------------------------------------
// Record parts
// ---------------------------------------------------------------------------

/// One parent of a model, with the kind of edge. Keys this crate does not know
/// are kept in `extra` and written back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Derivation {
    pub cid: String,
    pub kind: EdgeKind,
    #[serde(default, skip_serializing_if = "is_none_or_empty")]
    pub note: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The human reading of a model, pinned to one place or transition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub target: String,
    #[serde(rename = "targetKind")]
    pub target_kind: TargetKind,
    pub note: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The schema's `Signature`: a key vouching for the signed fields. Libraries
/// compute the payload ([`signing_payload`]); verifying `sig` is the
/// application's job.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Signature {
    #[serde(rename = "@type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(rename = "sigType", default, skip_serializing_if = "Option::is_none")]
    pub sig_type: Option<String>,
    #[serde(rename = "publicKey", default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sig: Option<String>,
    #[serde(
        rename = "signedFields",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub signed_fields: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------------
// Record
// ---------------------------------------------------------------------------

/// A normalised model record. Build one with [`parse`], [`from_value`],
/// [`Record::new`] or [`fork`]; write it with [`Record::to_value`] or serde.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// `@context`; [`CONTEXT`] unless the record gave its own.
    pub context: Value,
    /// `modelCID`: the model this record is about.
    pub model_cid: String,
    /// `model`: the net itself, when the two travel as one file.
    pub model: Option<Map<String, Value>>,
    /// `derivedFrom`: the parents, each with the kind of edge.
    pub derived_from: Option<Vec<Derivation>>,
    /// `madeWith`: `hand`, `mcp`, or a tool's name.
    pub made_with: Option<String>,
    pub license: License,
    pub visibility: Visibility,
    /// `author`: a signer identity; a claim, not proof, unless signed.
    pub author: Option<String>,
    pub verdict: Option<Verdict>,
    /// `judgedBy`: who gave the verdict.
    pub judged_by: Option<String>,
    pub marks: Option<Vec<Mark>>,
    pub signature: Option<Signature>,
    /// Keys this crate does not know, kept as read (forward compatible). They
    /// are signed only when `signature.signedFields` names them.
    pub extra: Map<String, Value>,
}

/// The keys a [`Record`] holds in typed fields.
const KNOWN_KEYS: [&str; 13] = [
    "@context",
    "@type",
    "modelCID",
    "model",
    "derivedFrom",
    "madeWith",
    "license",
    "visibility",
    "author",
    "verdict",
    "judgedBy",
    "marks",
    "signature",
];

impl Record {
    /// A record about `model_cid` with every default and nothing else.
    pub fn new(model_cid: impl Into<String>) -> Self {
        Record {
            context: Value::String(CONTEXT.to_string()),
            model_cid: model_cid.into(),
            model: None,
            derived_from: None,
            made_with: None,
            license: License::default(),
            visibility: Visibility::default(),
            author: None,
            verdict: None,
            judged_by: None,
            marks: None,
            signature: None,
            extra: Map::new(),
        }
    }

    /// The normalised record as JSON. As when reading, an empty optional
    /// string or an empty list is not written.
    pub fn to_value(&self) -> Value {
        let mut m = self.extra.clone();
        m.insert("@context".into(), self.context.clone());
        m.insert("@type".into(), Value::String(RECORD_TYPE.into()));
        m.insert("modelCID".into(), Value::String(self.model_cid.clone()));
        if let Some(model) = &self.model {
            m.insert("model".into(), Value::Object(model.clone()));
        }
        if let Some(d) = self.derived_from.as_ref().filter(|d| !d.is_empty()) {
            m.insert("derivedFrom".into(), to_json(d));
        }
        if let Some(s) = non_empty(&self.made_with) {
            m.insert("madeWith".into(), Value::String(s.clone()));
        }
        m.insert("license".into(), Value::String(self.license.id().into()));
        m.insert(
            "visibility".into(),
            Value::String(self.visibility.id().into()),
        );
        if let Some(s) = non_empty(&self.author) {
            m.insert("author".into(), Value::String(s.clone()));
        }
        if let Some(v) = self.verdict {
            m.insert("verdict".into(), Value::String(v.id().into()));
        }
        if let Some(s) = non_empty(&self.judged_by) {
            m.insert("judgedBy".into(), Value::String(s.clone()));
        }
        if let Some(marks) = self.marks.as_ref().filter(|m| !m.is_empty()) {
            m.insert("marks".into(), to_json(marks));
        }
        if let Some(sig) = &self.signature {
            m.insert("signature".into(), to_json(sig));
        }
        Value::Object(m)
    }

    /// Checks the record against the spec's rules, as [`parse`] would.
    /// Useful after building or editing one by hand (a [`fork`] has an empty
    /// `model_cid` until the forked net is sealed, and is refused until then).
    pub fn validate(&self) -> Result<(), FieldError> {
        from_value(self.to_value()).map(|_| ())
    }

    /// Whether pflow.xyz stores this model: only public, Creative Commons
    /// (CC0 1.0 or CC BY 4.0) models. The error says why not.
    pub fn storable_on_server(&self) -> Result<(), String> {
        if self.visibility == Visibility::Private {
            return Err("it is private: private models are never stored or shared".into());
        }
        if !self.license.is_creative_commons() {
            return Err(
                "pflow.xyz stores only Creative Commons models (CC0 1.0 or CC BY 4.0)".into(),
            );
        }
        Ok(())
    }

    /// The fields signed: `signature.signedFields` when given, else
    /// [`DEFAULT_SIGNED_FIELDS`]. (An empty list is refused when a record is
    /// read; set by hand, it signs nothing and [`Record::validate`] refuses
    /// it.)
    pub fn signed_fields(&self) -> Vec<String> {
        match self
            .signature
            .as_ref()
            .and_then(|s| s.signed_fields.as_ref())
        {
            Some(fields) => fields.clone(),
            None => DEFAULT_SIGNED_FIELDS
                .iter()
                .map(|s| s.to_string())
                .collect(),
        }
    }
}

fn non_empty(s: &Option<String>) -> Option<&String> {
    s.as_ref().filter(|s| !s.is_empty())
}

fn is_none_or_empty(s: &Option<String>) -> bool {
    non_empty(s).is_none()
}

fn to_json<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("record parts serialise to JSON")
}

impl Serialize for Record {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Record {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        from_value(v).map_err(serde::de::Error::custom)
    }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// Reads, normalises and validates a record from JSON text.
pub fn parse(json: &str) -> Result<Record, FieldError> {
    let v: Value = serde_json::from_str(json)
        .map_err(|e| FieldError::new("record", format!("not JSON: {e}")))?;
    from_value(v)
}

/// Reads, normalises and validates a record from a JSON value.
///
/// Empty values (spec rule 6): an empty `madeWith`, `author`, `judgedBy` or
/// edge `note`, and an empty `derivedFrom` or `marks` list, read as absent and
/// are not written back. A known field that is `null` is refused, naming the
/// field.
pub fn from_value(v: Value) -> Result<Record, FieldError> {
    let Value::Object(mut m) = v else {
        return Err(FieldError::new("record", "a record is a JSON object"));
    };
    // A known field that is null is refused, naming the field.
    for key in KNOWN_KEYS {
        if m.get(key).is_some_and(Value::is_null) {
            return Err(FieldError::new(
                key,
                "is null: leave a field out rather than set it to null",
            ));
        }
    }

    let context = m
        .remove("@context")
        .unwrap_or_else(|| Value::String(CONTEXT.to_string()));
    if let Some(t) = m.remove("@type") {
        if t.as_str() != Some(RECORD_TYPE) {
            return Err(FieldError::new(
                "@type",
                format!("must be {RECORD_TYPE:?}, not {t}"),
            ));
        }
    }

    // 1. modelCID
    let model_cid = match m.remove("modelCID") {
        None => return Err(FieldError::new("modelCID", "is required")),
        Some(Value::String(s)) if is_cid(&s) => s,
        Some(other) => {
            return Err(FieldError::new(
                "modelCID",
                format!("{other} is not a CID (z followed by 20 to 100 base58btc characters)"),
            ))
        }
    };

    let model = match m.remove("model") {
        None => None,
        Some(Value::Object(net)) => Some(net),
        Some(_) => {
            return Err(FieldError::new(
                "model",
                "must be a JSON object (a pflow net)",
            ))
        }
    };

    // 2. derivedFrom
    let derived_from = match m.remove("derivedFrom") {
        None => None,
        Some(v) => Some(read_derived_from(v, &model_cid)?).filter(|d| !d.is_empty()),
    };

    let made_with = optional_string(&mut m, "madeWith")?;
    if let Some(s) = &made_with {
        if s.chars().count() > MADE_WITH_MAX_CHARS {
            return Err(FieldError::new(
                "madeWith",
                format!("must be at most {MADE_WITH_MAX_CHARS} characters"),
            ));
        }
    }

    // 3. license, 4. visibility and verdict
    let license = match m.remove("license") {
        None => License::default(),
        Some(v) => License::read(&v)?,
    };
    let visibility = match m.remove("visibility") {
        None => Visibility::default(),
        Some(v) => Visibility::read(&v)?,
    };
    let author = optional_string(&mut m, "author")?;
    let verdict = match m.remove("verdict") {
        None => None,
        Some(v) => Some(Verdict::read(&v)?),
    };
    let judged_by = optional_string(&mut m, "judgedBy")?;

    // 4. marks
    let marks = match m.remove("marks") {
        None => None,
        Some(v) => Some(read_marks(v)?).filter(|marks| !marks.is_empty()),
    };

    let signature = match m.remove("signature") {
        None => None,
        Some(v) => Some(read_signature(v)?),
    };

    Ok(Record {
        context,
        model_cid,
        model,
        derived_from,
        made_with,
        license,
        visibility,
        author,
        verdict,
        judged_by,
        marks,
        signature,
        // 5. whatever is left is kept as it was.
        extra: m,
    })
}

/// `^z[1-9A-HJ-NP-Za-km-z]{20,100}$`: a base58btc multibase CID.
pub fn is_cid(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('z') else {
        return false;
    };
    (20..=100).contains(&rest.len())
        && rest.bytes().all(|b| {
            matches!(b, b'1'..=b'9' | b'A'..=b'H' | b'J'..=b'N' | b'P'..=b'Z' | b'a'..=b'k' | b'm'..=b'z')
        })
}

fn optional_string(m: &mut Map<String, Value>, key: &str) -> Result<Option<String>, FieldError> {
    match m.remove(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s).filter(|s| !s.is_empty())),
        Some(_) => Err(FieldError::new(key, "must be a string")),
    }
}

fn read_derived_from(v: Value, model_cid: &str) -> Result<Vec<Derivation>, FieldError> {
    let Value::Array(items) = v else {
        return Err(FieldError::new(
            "derivedFrom",
            "must be a list of {cid, kind, note?}",
        ));
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.into_iter().enumerate() {
        let Value::Object(mut e) = item else {
            return Err(FieldError::new(
                "derivedFrom",
                format!("entry {i} must be an object {{cid, kind, note?}}"),
            ));
        };
        let cid = match e.remove("cid") {
            Some(Value::String(s)) if is_cid(&s) => s,
            Some(other) => {
                return Err(FieldError::new(
                    "derivedFrom",
                    format!("entry {i}: {other} is not a CID"),
                ))
            }
            None => {
                return Err(FieldError::new(
                    "derivedFrom",
                    format!("entry {i} has no cid"),
                ))
            }
        };
        if cid == model_cid {
            return Err(FieldError::new(
                "derivedFrom",
                format!("entry {i} names the model itself: a model cannot grow from itself"),
            ));
        }
        let kind = match e.remove("kind") {
            Some(v) => EdgeKind::read(&v)?,
            None => return Err(FieldError::new("kind", format!("entry {i} has no kind"))),
        };
        let note = match e.remove("note") {
            None => None,
            Some(Value::String(s)) => Some(s).filter(|s| !s.is_empty()),
            Some(_) => {
                return Err(FieldError::new(
                    "note",
                    format!("entry {i}: note must be a string"),
                ))
            }
        };
        out.push(Derivation {
            cid,
            kind,
            note,
            extra: e,
        });
    }
    if out.iter().filter(|d| d.kind == EdgeKind::Fork).count() > 1 {
        return Err(FieldError::new(
            "derivedFrom",
            "a model is a fork of one model: at most one entry may have kind fork",
        ));
    }
    Ok(out)
}

fn read_marks(v: Value) -> Result<Vec<Mark>, FieldError> {
    let Value::Array(items) = v else {
        return Err(FieldError::new(
            "marks",
            "must be a list of {target, targetKind, note}",
        ));
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.into_iter().enumerate() {
        let Value::Object(mut e) = item else {
            return Err(FieldError::new(
                "marks",
                format!("entry {i} must be an object {{target, targetKind, note}}"),
            ));
        };
        let target = match e.remove("target") {
            Some(Value::String(s)) if !s.is_empty() => s,
            _ => {
                return Err(FieldError::new(
                    "target",
                    format!("mark {i} needs a place or transition id"),
                ))
            }
        };
        let target_kind = match e.remove("targetKind") {
            Some(v) => TargetKind::read(&v)?,
            None => {
                return Err(FieldError::new(
                    "targetKind",
                    format!("mark {i} has no targetKind"),
                ))
            }
        };
        let note = match e.remove("note") {
            Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= MARK_NOTE_MAX_CHARS => {
                s
            }
            _ => {
                return Err(FieldError::new(
                    "note",
                    format!("mark {i} needs a note of 1 to {MARK_NOTE_MAX_CHARS} characters"),
                ))
            }
        };
        out.push(Mark {
            target,
            target_kind,
            note,
            extra: e,
        });
    }
    Ok(out)
}

fn read_signature(v: Value) -> Result<Signature, FieldError> {
    let Value::Object(mut e) = v else {
        return Err(FieldError::new("signature", "must be an object"));
    };
    let mut take = |key: &str| -> Result<Option<String>, FieldError> {
        match e.remove(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(FieldError::new(
                "signature",
                format!("{key} must be a string"),
            )),
        }
    };
    let type_ = take("@type")?;
    let sig_type = take("sigType")?;
    let public_key = take("publicKey")?;
    let sig = take("sig")?;
    let signed_fields = match e.remove("signedFields") {
        None => None,
        Some(Value::Array(items)) if items.is_empty() => {
            return Err(FieldError::new(
                "signature",
                "signedFields is empty: a signature over no fields is refused",
            ))
        }
        Some(Value::Array(items)) => Some(
            items
                .into_iter()
                .map(|f| match f {
                    Value::String(s) => Ok(s),
                    _ => Err(FieldError::new(
                        "signature",
                        "signedFields must be a list of field names",
                    )),
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Some(_) => {
            return Err(FieldError::new(
                "signature",
                "signedFields must be a list of field names",
            ))
        }
    };
    Ok(Signature {
        type_,
        sig_type,
        public_key,
        sig,
        signed_fields,
        extra: e,
    })
}

// ---------------------------------------------------------------------------
// Signing
// ---------------------------------------------------------------------------

/// The exact UTF-8 text a signature over `record` covers: the RFC 8785 (JCS)
/// canonical JSON of an object holding the normalised record's fields named
/// in `signature.signedFields` (else [`DEFAULT_SIGNED_FIELDS`]), the ones
/// present only. An unknown key is signed when, and only when, it is named.
///
/// A signature is a claim: a key vouches for these fields, the model's CID
/// among them. It never proves who wrote the model.
pub fn signing_payload(record: &Record) -> String {
    let Value::Object(all) = record.to_value() else {
        unreachable!("a record writes an object")
    };
    let mut signed = Map::new();
    for field in record.signed_fields() {
        if let Some(v) = all.get(&field) {
            signed.insert(field, v.clone());
        }
    }
    canonicalize(&Value::Object(signed))
}

// ---------------------------------------------------------------------------
// Licence rules
// ---------------------------------------------------------------------------

/// A new record for a fork of `parent_cid`. It inherits the parent's licence
/// and visibility (the defaults when the parent's record is not at hand),
/// which its maker may change afterwards; nothing else is inherited (not the
/// author, verdict, marks or unknown keys).
///
/// `model_cid` is left empty: set it to the forked net's CID once it is
/// sealed. [`Record::validate`] refuses the record until then.
pub fn fork(
    parent_cid: &str,
    parent: Option<&Record>,
    made_with: Option<&str>,
    author: Option<&str>,
) -> Record {
    let mut r = Record::new(String::new());
    if let Some(p) = parent {
        r.license = p.license;
        r.visibility = p.visibility;
    }
    r.derived_from = Some(vec![Derivation {
        cid: parent_cid.to_string(),
        kind: EdgeKind::Fork,
        note: None,
        extra: Map::new(),
    }]);
    r.made_with = made_with.map(str::to_string);
    r.author = author.map(str::to_string);
    r
}

/// What a maker should be told before forking `parent`. Empty for CC0.
pub fn fork_warnings(parent: &Record) -> Vec<String> {
    match parent.license {
        License::Cc0 => vec![],
        License::CcBy4 => vec!["a fork of a CC BY 4.0 model must credit its author".into()],
        License::AllRightsReserved => vec![
            "its author has not granted reuse, so this fork may not be shared or published \
             without their permission"
                .into(),
        ],
    }
}

/// The properties a model page's JSON-LD (`CreativeWork`) gains from its
/// record: `prov:wasDerivedFrom` (one `{"@id": "<base>/o/<cid>"}` per parent,
/// when there are any) and `license` (the licence URL; none for all rights
/// reserved). `base` is the site's origin, such as `https://pflow.xyz`.
pub fn prov_embed(record: &Record, base: &str) -> Value {
    let base = base.trim_end_matches('/');
    let mut m = Map::new();
    if let Some(parents) = record.derived_from.as_ref().filter(|d| !d.is_empty()) {
        let ids = parents
            .iter()
            .map(|d| {
                let mut o = Map::new();
                o.insert("@id".into(), Value::String(format!("{base}/o/{}", d.cid)));
                Value::Object(o)
            })
            .collect();
        m.insert("prov:wasDerivedFrom".into(), Value::Array(ids));
    }
    if let Some(url) = record.license.url() {
        m.insert("license".into(), Value::String(url.into()));
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const M: &str = "zb2rhkZx5wMs1MYjM4VfBLYW3JNtmrR8BqrAHcG9RxgPTyQSc";
    const P1: &str = "zb2rhe5P4gXftAwvA4eXQ5HJwsER2owDyS9sKaQRRVQPn93bA";
    const P2: &str = "zb2rhk6GMPQF3hfzwXTaNYFLKomMKeJQkTxCTwELbJm38vrJk";

    fn rec(v: Value) -> Record {
        from_value(v).unwrap()
    }

    #[test]
    fn license_urls() {
        assert_eq!(
            License::Cc0.url(),
            Some("https://creativecommons.org/publicdomain/zero/1.0/")
        );
        assert_eq!(
            License::CcBy4.url(),
            Some("https://creativecommons.org/licenses/by/4.0/")
        );
        assert_eq!(License::AllRightsReserved.url(), None);
    }

    #[test]
    fn license_ids_are_exact() {
        for bad in ["unlicensed", "cc0", "CC0", "cc-by", "CC-BY", "cc0-1.0", ""] {
            assert_eq!(License::from_id(bad), None, "{bad}");
        }
        for l in License::ALL {
            assert_eq!(License::from_id(l.id()), Some(*l));
        }
        assert_eq!(License::default(), License::Cc0);
    }

    #[test]
    fn edge_kind_aliases_read_but_never_written() {
        assert_eq!(EdgeKind::from_id("merge"), Some(EdgeKind::Cross));
        assert_eq!(EdgeKind::from_id("compose"), Some(EdgeKind::Graft));
        assert_eq!(EdgeKind::Cross.id(), "cross");
        assert_eq!(EdgeKind::Graft.id(), "graft");
    }

    #[test]
    fn fork_inherits_licence_and_visibility() {
        let parent = rec(json!({
            "modelCID": P1, "license": "CC-BY-4.0", "visibility": "private",
            "author": "github:parent", "verdict": "star", "x-extra": 1
        }));
        let mut f = fork(P1, Some(&parent), Some("hand"), Some("github:me"));
        assert_eq!(f.license, License::CcBy4);
        assert_eq!(f.visibility, Visibility::Private);
        assert_eq!(f.author.as_deref(), Some("github:me"));
        assert_eq!(f.made_with.as_deref(), Some("hand"));
        assert_eq!(f.verdict, None);
        assert!(f.extra.is_empty());
        let d = f.derived_from.as_ref().unwrap();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].cid, P1);
        assert_eq!(d[0].kind, EdgeKind::Fork);

        // No CID until the forked net is sealed.
        assert_eq!(f.validate().unwrap_err().field, "modelCID");
        f.model_cid = M.into();
        f.validate().unwrap();
    }

    #[test]
    fn fork_without_parent_record_gets_defaults() {
        let f = fork(P2, None, None, None);
        assert_eq!(f.license, License::Cc0);
        assert_eq!(f.visibility, Visibility::Public);
        assert_eq!(f.made_with, None);
        assert_eq!(f.author, None);
    }

    #[test]
    fn fork_warnings_by_licence() {
        let mut p = Record::new(P1);
        assert!(fork_warnings(&p).is_empty());
        p.license = License::CcBy4;
        assert_eq!(
            fork_warnings(&p),
            vec!["a fork of a CC BY 4.0 model must credit its author".to_string()]
        );
        p.license = License::AllRightsReserved;
        assert_eq!(
            fork_warnings(&p),
            vec![
                "its author has not granted reuse, so this fork may not be shared or \
                 published without their permission"
                    .to_string()
            ]
        );
    }

    #[test]
    fn storable_on_server_only_public_creative_commons() {
        let mut r = Record::new(M);
        assert_eq!(r.storable_on_server(), Ok(()));
        r.license = License::CcBy4;
        assert_eq!(r.storable_on_server(), Ok(()));
        r.license = License::AllRightsReserved;
        assert_eq!(
            r.storable_on_server(),
            Err("pflow.xyz stores only Creative Commons models (CC0 1.0 or CC BY 4.0)".into())
        );
        r.visibility = Visibility::Private;
        assert_eq!(
            r.storable_on_server(),
            Err("it is private: private models are never stored or shared".into())
        );
        r.license = License::Cc0;
        assert_eq!(
            r.storable_on_server(),
            Err("it is private: private models are never stored or shared".into())
        );
    }

    #[test]
    fn prov_embed_parents_and_license() {
        let r = rec(json!({
            "modelCID": M,
            "derivedFrom": [{"cid": P1, "kind": "fork"}, {"cid": P2, "kind": "graft"}],
            "license": "CC-BY-4.0"
        }));
        assert_eq!(
            prov_embed(&r, "https://pflow.xyz/"),
            json!({
                "prov:wasDerivedFrom": [
                    {"@id": format!("https://pflow.xyz/o/{P1}")},
                    {"@id": format!("https://pflow.xyz/o/{P2}")}
                ],
                "license": "https://creativecommons.org/licenses/by/4.0/"
            })
        );
    }

    #[test]
    fn prov_embed_all_rights_reserved_has_no_license() {
        let r = rec(json!({"modelCID": M, "license": "all-rights-reserved"}));
        assert_eq!(prov_embed(&r, "https://pflow.xyz"), json!({}));
        let r = rec(json!({"modelCID": M}));
        assert_eq!(
            prov_embed(&r, "https://pflow.xyz"),
            json!({"license": "https://creativecommons.org/publicdomain/zero/1.0/"})
        );
    }

    #[test]
    fn unknown_keys_round_trip() {
        let input = json!({
            "modelCID": M,
            "x-future": {"nested": [1, 2.5, "three"]},
            "derivedFrom": [{"cid": P1, "kind": "merge", "weight": 0.5}],
            "marks": [{"target": "p1", "targetKind": "place", "note": "n", "by": "a"}],
            "signature": {"sigType": "ed25519", "sig": "00", "created": "2026-12-10"}
        });
        let r = rec(input.clone());
        assert_eq!(r.extra["x-future"], input["x-future"]);
        let out = r.to_value();
        assert_eq!(out["x-future"], input["x-future"]);
        assert_eq!(out["derivedFrom"][0]["weight"], json!(0.5));
        assert_eq!(out["derivedFrom"][0]["kind"], json!("cross"));
        assert_eq!(out["marks"][0]["by"], json!("a"));
        assert_eq!(out["signature"]["created"], json!("2026-12-10"));
        // Reading the written record gives the same record.
        assert_eq!(from_value(out.clone()).unwrap(), r);
        // serde goes the same way.
        let text = serde_json::to_string(&r).unwrap();
        let back: Record = serde_json::from_str(&text).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn unknown_keys_signed_only_when_named() {
        let mut r = rec(json!({"modelCID": M, "x-future": "v"}));
        assert!(!signing_payload(&r).contains("x-future"));
        r.signature = Some(Signature {
            signed_fields: Some(vec!["modelCID".into(), "x-future".into(), "verdict".into()]),
            ..Default::default()
        });
        assert_eq!(
            signing_payload(&r),
            format!("{{\"modelCID\":\"{M}\",\"x-future\":\"v\"}}")
        );
    }

    #[test]
    fn empty_signed_fields_are_refused() {
        let err =
            from_value(json!({"modelCID": M, "signature": {"signedFields": []}})).unwrap_err();
        assert_eq!(err.field, "signature");
        let mut r = Record::new(M);
        r.signature = Some(Signature {
            signed_fields: Some(vec![]),
            ..Default::default()
        });
        assert_eq!(signing_payload(&r), "{}");
        assert_eq!(r.validate().unwrap_err().field, "signature");
    }

    #[test]
    fn empty_values_are_not_written() {
        let mut r = Record::new(M);
        r.made_with = Some(String::new());
        r.author = Some(String::new());
        r.judged_by = Some(String::new());
        r.marks = Some(vec![]);
        r.derived_from = Some(vec![Derivation {
            cid: P1.into(),
            kind: EdgeKind::Refine,
            note: Some(String::new()),
            extra: Map::new(),
        }]);
        assert_eq!(
            r.to_value(),
            json!({
                "@context": CONTEXT, "@type": RECORD_TYPE, "modelCID": M,
                "derivedFrom": [{"cid": P1, "kind": "refine"}],
                "license": "CC0-1.0", "visibility": "public"
            })
        );
        r.derived_from = Some(vec![]);
        assert_eq!(r.to_value().get("derivedFrom"), None);
    }

    #[test]
    fn verdict_does_not_change_default_payload() {
        let a = rec(json!({"modelCID": M, "madeWith": "hand"}));
        let b = rec(json!({
            "modelCID": M, "madeWith": "hand", "verdict": "drop", "judgedBy": "x",
            "marks": [{"target": "t1", "targetKind": "transition", "note": "dead"}]
        }));
        assert_eq!(signing_payload(&a), signing_payload(&b));
    }

    #[test]
    fn refusals_name_their_field() {
        let cases = [
            (json!({"modelCID": M, "@type": "PetriNet"}), "@type"),
            (json!({"modelCID": 7}), "modelCID"),
            (json!({"modelCID": "zshort"}), "modelCID"),
            (
                json!({"modelCID": format!("z{}", "1".repeat(101))}),
                "modelCID",
            ),
            (json!({"modelCID": M, "model": "net"}), "model"),
            (
                json!({"modelCID": M, "derivedFrom": {"cid": P1}}),
                "derivedFrom",
            ),
            (
                json!({"modelCID": M, "derivedFrom": [{"cid": "x", "kind": "fork"}]}),
                "derivedFrom",
            ),
            (json!({"modelCID": M, "derivedFrom": [{"cid": P1}]}), "kind"),
            (
                json!({"modelCID": M, "derivedFrom": [{"cid": P1, "kind": "Fork"}]}),
                "kind",
            ),
            (
                json!({"modelCID": M, "madeWith": "x".repeat(201)}),
                "madeWith",
            ),
            (json!({"modelCID": M, "license": "CC0"}), "license"),
            (json!({"modelCID": M, "license": 0}), "license"),
            (json!({"modelCID": M, "author": 1}), "author"),
            (
                json!({"modelCID": M, "marks": [{"target": "", "targetKind": "place", "note": "n"}]}),
                "target",
            ),
            (
                json!({"modelCID": M, "marks": [{"target": "p", "targetKind": "place", "note": ""}]}),
                "note",
            ),
            (
                json!({"modelCID": M, "marks": [{"target": "p", "targetKind": "place", "note": "x".repeat(2001)}]}),
                "note",
            ),
            (json!({"modelCID": M, "signature": "0xdead"}), "signature"),
            (
                json!({"modelCID": M, "signature": {"signedFields": "modelCID"}}),
                "signature",
            ),
            (json!([M]), "record"),
        ];
        for (input, field) in cases {
            let err = from_value(input.clone()).unwrap_err();
            assert_eq!(err.field, field, "{input}: {err}");
        }
        assert_eq!(parse("{").unwrap_err().field, "record");
    }

    #[test]
    fn limits_are_inclusive_and_count_characters() {
        // 200 characters of a two-byte letter is 400 bytes, and allowed.
        rec(json!({"modelCID": M, "madeWith": "é".repeat(200)}));
        rec(json!({"modelCID": M, "marks": [
            {"target": "p", "targetKind": "place", "note": "é".repeat(2000)}
        ]}));
    }

    #[test]
    fn null_is_refused_naming_the_field() {
        for key in KNOWN_KEYS {
            let mut v = json!({"modelCID": M});
            v[key] = Value::Null;
            assert_eq!(from_value(v).unwrap_err().field, key, "{key}");
        }
        let cases = [
            (
                json!({"modelCID": M, "derivedFrom": [{"cid": P1, "kind": "fork", "note": null}]}),
                "note",
            ),
            (
                json!({"modelCID": M, "derivedFrom": [{"cid": P1, "kind": null}]}),
                "kind",
            ),
            (
                json!({"modelCID": M, "marks": [{"target": "p", "targetKind": "place", "note": null}]}),
                "note",
            ),
            (
                json!({"modelCID": M, "signature": {"sig": null}}),
                "signature",
            ),
            (
                json!({"modelCID": M, "signature": {"signedFields": null}}),
                "signature",
            ),
        ];
        for (input, field) in cases {
            assert_eq!(
                from_value(input.clone()).unwrap_err().field,
                field,
                "{input}"
            );
        }
    }

    #[test]
    fn given_context_is_kept() {
        let r = rec(json!({"modelCID": M, "@context": ["https://pflow.xyz/schema", {"x": "y"}]}));
        assert_eq!(r.to_value()["@context"][1], json!({"x": "y"}));
        let r = rec(json!({"modelCID": M}));
        assert_eq!(r.to_value()["@context"], json!(CONTEXT));
        assert_eq!(r.to_value()["@type"], json!(RECORD_TYPE));
    }

    #[test]
    fn model_travels_with_the_record() {
        let net = json!({"@type": "PetriNet", "places": {}, "transitions": {}, "arcs": []});
        let r = rec(json!({"modelCID": M, "model": net}));
        assert_eq!(r.to_value()["model"], net);
        // The net is not in the default signed fields; its CID is.
        assert!(!signing_payload(&r).contains("PetriNet"));
    }
}
