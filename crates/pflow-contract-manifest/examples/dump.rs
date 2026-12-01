//! Writes the contract manifests into a directory (default: this crate's
//! `manifests/`), and the parity table into the docs that carry it:
//! `cargo run -p pflow-contract-manifest --example dump -- <dir>`.
fn main() -> std::io::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/manifests").to_string());
    std::fs::create_dir_all(&dir)?;
    for (name, body) in pflow_contract_manifest::all() {
        std::fs::write(std::path::Path::new(&dir).join(name), body)?;
        println!("{dir}/{name}");
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let table = pflow_contract_manifest::current_parity_table();
    for (doc, prefix) in pflow_contract_manifest::PARITY_DOCS {
        let path = root.join(doc);
        let text = std::fs::read_to_string(&path)?;
        match pflow_contract_manifest::with_parity_table(&text, &table, prefix) {
            Some(new) => {
                std::fs::write(&path, new)?;
                println!("{doc}: parity table");
            }
            None => eprintln!("{doc}: no parity table markers"),
        }
    }
    let path = root.join("README.md");
    let text = std::fs::read_to_string(&path)?;
    let table = pflow_contract_manifest::current_denominator_table();
    match pflow_contract_manifest::with_denominator_table(&text, &table) {
        Some(new) => {
            std::fs::write(&path, new)?;
            println!("README.md: denominator table");
        }
        None => eprintln!("README.md: no denominator table markers"),
    }
    Ok(())
}
