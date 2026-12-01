//! Writes every canonical standard's contract to `<dir>/<Name>.sol`.
//!
//!     cargo run -p pflow-solidity --example emit_standards -- <dir>
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/standards-sol".into()));
    std::fs::create_dir_all(&dir).unwrap();
    for (s, c) in pflow_solidity::standard::all() {
        match c {
            Ok(c) => {
                std::fs::write(dir.join(format!("{}.sol", c.name)), &c.source).unwrap();
                for p in &c.plans {
                    if let Some(u) = p.unsupported.as_ref().or(p.untranslatable.as_ref()) {
                        println!("{} {}: {}", s.id, p.transition, u);
                    }
                }
            }
            Err(e) => println!("{}: REFUSED {e}", s.id),
        }
    }
}
