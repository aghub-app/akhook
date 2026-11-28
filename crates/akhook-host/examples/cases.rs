//! Runs an example's cases in name order through one host and prints each
//! output; with `--update`, writes them into the cases as what they should
//! get: `cargo run -p akhook-host --example cases -- examples/state [--update]`

use std::{fs, path::PathBuf};

use akhook_claude_code::ClaudeCode;
use akhook_host::Host;
use serde_json::Value;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or("usage: cases <example> [--update]")?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let update = args.next().as_deref() == Some("--update");
    let host = Host::load(ClaudeCode, &dir.join("akhook.config.js"))?;
    let mut cases: Vec<_> = fs::read_dir(dir.join("cases"))
        .map_err(|e| e.to_string())?
        .map(|case| case.unwrap().path())
        .collect();
    cases.sort();
    for path in cases {
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let mut case: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let input = case["input"]
            .to_string()
            .replace("{{example}}", &dir.display().to_string());
        host.wait();
        let output = host.hook(case["hook"].as_str().unwrap_or_default(), &input)?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        println!(
            "{name}: {}",
            if output.stdout.is_empty() {
                "—"
            } else {
                &output.stdout
            }
        );
        for diagnostic in &output.diagnostics {
            println!("  ! {diagnostic}");
        }
        if update {
            case["stdout"] = match output.stdout.as_str() {
                "" => Value::Null,
                stdout => serde_json::from_str(stdout).map_err(|e| e.to_string())?,
            };
            let text = serde_json::to_string_pretty(&case).map_err(|e| e.to_string())? + "\n";
            fs::write(&path, text).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
