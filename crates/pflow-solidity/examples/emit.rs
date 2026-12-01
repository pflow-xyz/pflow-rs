//! Writes one Solidity file per schema JSON given (the tokenmodel Schema's
//! JSON, as go-pflow and bitwrap-io marshal it):
//!
//!     cargo run -p pflow-solidity --example emit -- [--production] <out-dir> <schema.json>...
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let production = args.first().map(|a| a == "--production").unwrap_or(false);
    if production {
        args.remove(0);
    }
    let out = std::path::PathBuf::from(args.remove(0));
    std::fs::create_dir_all(&out)?;
    for path in args {
        let schema: pflow_tokenmodel::Schema =
            serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        let stem = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replace(".schema.json", "");
        let suffix = if production {
            ".production.sol"
        } else {
            ".sol"
        };
        match if production {
            pflow_solidity::generate_production(&schema)
        } else {
            pflow_solidity::generate(&schema)
        } {
            Ok(sol) => std::fs::write(out.join(format!("{stem}{suffix}")), sol)?,
            Err(e) => eprintln!("{stem}: {e}"),
        }
    }
    Ok(())
}
