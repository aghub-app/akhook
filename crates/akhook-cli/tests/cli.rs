//! The command, run as agents run it: a process per call, state shared
//! through the database.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde_json::Value;

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// A state directory of the test's own.
fn state(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("akhook-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// Runs one call: its stdout, as JSON (null when empty).
fn call(state: &Path, agent: &str, hook: &str, config: &Path, input: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_akhook"))
        .args([agent, "hook", hook, "--config"])
        .arg(config)
        .env("XDG_STATE_HOME", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    if stdout.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&stdout).unwrap()
    }
}

/// Every case of an example, each in a process of its own, in name order.
fn cases(example: &str) {
    let dir = examples().join(example).canonicalize().unwrap();
    let state = state(example);
    let mut paths: Vec<_> = fs::read_dir(dir.join("cases"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        let case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let input = case["input"]
            .to_string()
            .replace("{{example}}", &dir.display().to_string());
        let agent = case["agent"].as_str().unwrap_or("claude-code");
        let got = call(
            &state,
            agent,
            case["hook"].as_str().unwrap(),
            &dir.join("akhook.config.js"),
            &input,
        );
        assert_eq!(got, case["stdout"], "{}", path.display());
    }
}

#[test]
fn answers_calls_with_fixed_outcomes() {
    cases("guard");
}

#[test]
fn state_outlives_each_process() {
    cases("state");
}

#[test]
fn finds_the_config_from_the_events_cwd() {
    let dir = examples().join("command").canonicalize().unwrap();
    let case: Value = serde_json::from_str(
        &fs::read_to_string(dir.join("cases/publish-unreleased.json")).unwrap(),
    )
    .unwrap();
    let input = case["input"]
        .to_string()
        .replace("{{example}}", &dir.display().to_string());
    let mut child = Command::new(env!("CARGO_BIN_EXE_akhook"))
        .args(["claude-code", "hook", "PreToolUse"])
        .env("XDG_STATE_HOME", state("find"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let got: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(got, case["stdout"]);
}
