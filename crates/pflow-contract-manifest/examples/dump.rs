//! Writes the contract manifests into a directory (default: this crate's
//! `manifests/`): `cargo run -p pflow-contract-manifest --example dump -- <dir>`.
fn main() -> std::io::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/manifests").to_string());
    std::fs::create_dir_all(&dir)?;
    for (name, body) in pflow_contract_manifest::all() {
        std::fs::write(std::path::Path::new(&dir).join(name), body)?;
        println!("{dir}/{name}");
    }
    Ok(())
}
