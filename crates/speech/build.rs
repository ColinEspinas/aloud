//! Finds the recordings of the voices in `samples/`: one that is added is in
//! the application, and one that isn't there yet can't be heard.

use std::{env, error::Error, fmt::Write as _, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=samples");
    println!("cargo:rerun-if-changed=build.rs");
    let folder = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("samples");
    let mut files: Vec<_> = fs::read_dir(folder)?
        .map(|file| file.map(|file| file.path()))
        .collect::<Result<_, _>>()?;
    files.sort();
    let mut out = String::from(
        "fn packed(called: &str) -> Option<&'static [u8]> {\n    Some(match called {\n",
    );
    for file in files.iter().filter(|file| file.extension().is_some_and(|kind| kind == "adpcm")) {
        let called = file.file_stem().and_then(|name| name.to_str()).ok_or("a name that isn't text")?;
        writeln!(out, "        {called:?} => include_bytes!({:?}),", file.display().to_string())?;
    }
    out.push_str("        _ => return None,\n    })\n}\n");
    fs::write(Path::new(&env::var("OUT_DIR")?).join("samples.rs"), out)?;
    Ok(())
}
