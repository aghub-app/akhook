//! Every case under examples/: a config, a hook call of an agent, and the
//! output it should get.

use std::{collections::BTreeMap, fs, path::Path};

use akhook_agent::Agent;
use akhook_claude_code::ClaudeCode;
use akhook_codex::Codex;
use akhook_host::Host;
use akhook_opencode::OpenCode;
use serde_json::Value;

/// The adapter a case's `"agent"` names; Claude Code's when it names none.
fn agent(name: &str) -> Box<dyn Agent> {
    match name {
        "claude-code" => Box::new(ClaudeCode),
        "codex" => Box::new(Codex),
        "opencode" => Box::new(OpenCode),
        other => panic!("no adapter {other:?}"),
    }
}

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
        // Cases run in name order, on one host per agent: later ones see
        // earlier ones' state.
        let mut hosts = BTreeMap::new();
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
            let name = case["agent"].as_str().unwrap_or("claude-code");
            let host = hosts
                .entry(name.to_owned())
                .or_insert_with(|| Host::load(agent(name), &config).unwrap());
            host.wait();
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

#[test]
fn calls_are_answered_at_once() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/parallel");
    let host = Host::load(ClaudeCode, &dir.join("akhook.config.js")).unwrap();
    let case: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("cases/prompt.json")).unwrap()).unwrap();
    let input = case["input"].to_string();
    let start = std::time::Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let output = host.hook("UserPromptSubmit", &input).unwrap();
                assert!(output.stdout.contains("checked"));
            });
        }
    });
    let took = start.elapsed();
    // Four slow answers one after another would take 1.2s.
    if std::thread::available_parallelism().map_or(1, |n| n.get()) >= 4 {
        assert!(took.as_millis() < 900, "four calls took {took:?}");
    }
}
