//! Byte parity with the Go generators.
//!
//! `tests/fixtures/<origin>/<Name>[.production].sol` are go-pflow's and
//! bitwrap-io's own output for the same schemas (written by
//! `scripts/erc-goldens.sh`, pinned in `erc-goldens.lock`; the schemas are
//! `pflow-tokenmodel/tests/fixtures/erc/<origin>/<Name>.schema.json`). For
//! each one this generates the Rust output from the Go schema JSON and
//! requires the line diff between them to be exactly the recorded one in
//! `tests/parity/<origin>/<Name>[.production].diff`: no file means
//! byte-identical. Every recorded line is a deliberate difference, listed
//! and explained in `docs/solidity.md`.
//!
//! A failure is a bug in the port or an unreviewed change in behaviour. To
//! re-record after a deliberate change, run with `PFLOW_SOLIDITY_BLESS=1`
//! and review the diff files in the same commit.

use std::path::{Path, PathBuf};

use pflow_tokenmodel::Schema;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The lines of `old` and `new` that differ, in order: `-line` for a line
/// only in `old`, `+line` for one only in `new` (an LCS line diff).
fn line_diff(old: &str, new: &str) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let (n, m) = (a.len(), b.len());
    let mut l = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            l[i][j] = if a[i] == b[j] {
                l[i + 1][j + 1] + 1
            } else {
                l[i + 1][j].max(l[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, String::new());
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            i += 1;
            j += 1;
        } else if j < m && (i == n || l[i][j + 1] >= l[i + 1][j]) {
            out.push_str(&format!("+{}\n", b[j]));
            j += 1;
        } else {
            out.push_str(&format!("-{}\n", a[i]));
            i += 1;
        }
    }
    out
}

fn schema(origin: &str, name: &str) -> Schema {
    let p = root()
        .join("../pflow-tokenmodel/tests/fixtures/erc")
        .join(origin)
        .join(format!("{name}.schema.json"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn goldens() -> Vec<(String, String, bool, PathBuf)> {
    let mut out = Vec::new();
    for origin in ["go-pflow", "bitwrap"] {
        let dir = root().join("tests/fixtures").join(origin);
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for f in files {
            let file = f.file_name().unwrap().to_string_lossy().to_string();
            let Some(stem) = file.strip_suffix(".sol") else {
                continue;
            };
            let (name, production) = match stem.strip_suffix(".production") {
                Some(n) => (n.to_string(), true),
                None => (stem.to_string(), false),
            };
            out.push((origin.to_string(), name, production, f));
        }
    }
    out
}

fn diff_path(origin: &str, golden: &Path) -> PathBuf {
    let stem = golden
        .file_name()
        .unwrap()
        .to_string_lossy()
        .replace(".sol", ".diff");
    root().join("tests/parity").join(origin).join(stem)
}

#[test]
fn rust_output_differs_from_go_only_as_recorded() {
    let bless = std::env::var_os("PFLOW_SOLIDITY_BLESS").is_some();
    let mut failures = Vec::new();
    let all = goldens();
    assert_eq!(all.len(), 17, "expected 5 go-pflow + 12 bitwrap goldens");
    for (origin, name, production, golden) in all {
        let s = schema(&origin, &name);
        let rust = if production {
            pflow_solidity::generate_production(&s)
        } else {
            pflow_solidity::generate(&s)
        }
        .unwrap_or_else(|e| panic!("{origin}/{name}: {e}"));
        let go = std::fs::read_to_string(&golden).unwrap();
        let got = line_diff(&go, &rust);
        let path = diff_path(&origin, &golden);
        if bless {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            if got.is_empty() {
                let _ = std::fs::remove_file(&path);
            } else {
                std::fs::write(&path, &got).unwrap();
            }
            continue;
        }
        let want = std::fs::read_to_string(&path).unwrap_or_default();
        if got != want {
            failures.push(format!(
                "{origin}/{}:\n--- recorded\n{want}--- now\n{got}",
                golden.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn no_stale_diff_files() {
    let goldens: Vec<PathBuf> = goldens()
        .into_iter()
        .map(|(o, _, _, g)| diff_path(&o, &g))
        .collect();
    for origin in ["go-pflow", "bitwrap"] {
        let dir = root().join("tests/parity").join(origin);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries {
            let p = e.unwrap().path();
            assert!(goldens.contains(&p), "{} has no golden", p.display());
        }
    }
}

/// The schemas in `pflow_tokenmodel::erc` generate exactly what their Go
/// JSON does (they are equal schemas; this pins that the generator reads
/// nothing the JSON round trip drops).
#[test]
fn erc_module_schemas_generate_like_their_json() {
    for (origin, name, s) in pflow_tokenmodel::erc::all() {
        assert_eq!(
            pflow_solidity::generate(&s).unwrap(),
            pflow_solidity::generate(&schema(origin, name)).unwrap(),
            "{origin}/{name}"
        );
    }
}

#[test]
fn line_diff_is_minimal() {
    assert_eq!(line_diff("a\nb\nc\n", "a\nc\nd\n"), "-b\n+d\n");
    assert_eq!(line_diff("", ""), "");
}
