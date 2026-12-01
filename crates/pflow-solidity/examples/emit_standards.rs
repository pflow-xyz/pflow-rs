//! Writes every canonical standard's contract to `<dir>/<Name>.sol`.
//!
//!     cargo run -p pflow-solidity --example emit_standards -- <dir>

fn main() {
    let dir = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/standards".into()),
    );
    std::fs::create_dir_all(&dir).unwrap();
    for (s, c) in pflow_solidity::standard::emit_all() {
        match c {
            Ok(c) => {
                std::fs::write(dir.join(format!("{}.sol", c.name)), &c.source).unwrap();
                println!("{:<28} {} transitions", s.id, c.plans.len());
            }
            Err(e) => println!("{:<28} REFUSED: {e}", s.id),
        }
    }
}
