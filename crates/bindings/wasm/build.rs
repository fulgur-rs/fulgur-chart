//! Writes compact copies of the checked-in schemas, which keep one value per line so that
//! concurrent changes merge.

use std::{env, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    let out_dir = env::var("OUT_DIR")?;
    for name in ["chartjs-schema.json", "vegalite-schema.json"] {
        let source = Path::new("src").join(name);
        println!("cargo::rerun-if-changed={}", source.display());
        let schema = fs::read_to_string(source)?;
        fs::write(Path::new(&out_dir).join(name), compact(&schema))?;
    }
    Ok(())
}

/// The JSON text without the whitespace between its tokens.
fn compact(json: &str) -> String {
    let mut in_string = false;
    let mut escaped = false;
    json.chars()
        .filter(|&c| {
            if in_string {
                in_string = escaped || c != '"';
                escaped = !escaped && c == '\\';
                return true;
            }
            in_string = c == '"';
            !c.is_ascii_whitespace()
        })
        .collect()
}
