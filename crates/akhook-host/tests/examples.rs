//! Every case under examples/: a config, a hook call, and the output it
//! should get.

use std::{fs, path::Path};

use akhook_claude_code::ClaudeCode;
use akhook_host::Host;
use serde_json::Value;

#[test]
fn examples() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut checked = 0;
    for example in fs::read_dir(&root).unwrap() {
        let dir = example.unwrap().path();
        let config = dir.join("akhook.config.js");
        if !config.exists() {
            continue;
        }
        let mut host = Host::load(ClaudeCode, &config).unwrap();
        // Cases run in name order, on one host: later ones see earlier ones' state.
        let mut cases: Vec<_> = fs::read_dir(dir.join("cases"))
            .unwrap()
            .map(|case| case.unwrap().path())
            .collect();
        cases.sort();
        for path in cases {
            let case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            // `{{example}}` in an input is the example's directory.
            let input = case["input"].to_string().replace(
                "{{example}}",
                &dir.canonicalize().unwrap().display().to_string(),
            );
            let output = host.hook(case["hook"].as_str().unwrap(), &input).unwrap();
            let stdout = if output.stdout.is_empty() {
                Value::Null
            } else {
                serde_json::from_str(&output.stdout).unwrap()
            };
            assert_eq!(stdout, case["stdout"], "{}", path.display());
            checked += 1;
        }
    }
    assert!(checked > 0, "no cases under {}", root.display());
}
