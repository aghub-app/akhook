//! Prints each case's output; with `--update`, writes them into the cases
//! as what they should get.

use std::{fs, path::PathBuf};

use serde_json::Value;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(
        args.next()
            .ok_or("usage: akhook-examples <example> [--update]")?,
    );
    let update = args.next().as_deref() == Some("--update");
    for mut ran in akhook_examples::cases(&dir)? {
        let name = ran.path.file_stem().unwrap_or_default().to_string_lossy();
        let stdout = &ran.output.stdout;
        println!("{name}: {}", if stdout.is_empty() { "—" } else { stdout });
        for diagnostic in &ran.output.diagnostics {
            println!("  ! {diagnostic}");
        }
        if update {
            ran.case["stdout"] = match stdout.as_str() {
                "" => Value::Null,
                stdout => serde_json::from_str(stdout).map_err(|e| e.to_string())?,
            };
            let text = serde_json::to_string_pretty(&ran.case).map_err(|e| e.to_string())? + "\n";
            fs::write(&ran.path, text).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
