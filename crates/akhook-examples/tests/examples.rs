//! Every case under examples/ gets the output it says.

use std::{fs, path::Path};

use serde_json::Value;

fn examples() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

#[test]
fn every_case_gets_its_output() {
    let mut checked = 0;
    for example in fs::read_dir(examples()).unwrap() {
        let dir = example.unwrap().path();
        if !dir.join("akhook.config.js").exists() {
            continue;
        }
        for ran in akhook_examples::cases(&dir).unwrap() {
            let stdout = match ran.output.stdout.as_str() {
                "" => Value::Null,
                stdout => serde_json::from_str(stdout).unwrap(),
            };
            assert_eq!(stdout, ran.case["stdout"], "{}", ran.path.display());
            checked += 1;
        }
    }
    assert!(checked > 0, "no cases under {}", examples().display());
}

#[test]
fn calls_are_answered_at_once() {
    let dir = examples().join("parallel");
    let host = akhook_examples::host(akhook_examples::agent("claude-code").unwrap(), &dir).unwrap();
    let case: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("cases/prompt.json")).unwrap()).unwrap();
    let input = case["input"].to_string();
    let start = std::time::Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let answered = host.hook("UserPromptSubmit", &input).unwrap();
                assert!(answered.output.stdout.contains("checked"));
            });
        }
    });
    let took = start.elapsed();
    // Four slow answers one after another would take 1.2s.
    if std::thread::available_parallelism().map_or(1, |n| n.get()) >= 4 {
        assert!(took.as_millis() < 900, "four calls took {took:?}");
    }
}
