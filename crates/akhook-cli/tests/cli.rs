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

#[test]
fn background_functions_run_after_the_call_has_exited() {
    use akhook_host::Store;

    let dir = examples().join("background").canonicalize().unwrap();
    let state = state("background");
    let config = dir.join("akhook.config.js");
    let case = |name: &str| -> Value {
        serde_json::from_str(&fs::read_to_string(dir.join("cases").join(name)).unwrap()).unwrap()
    };
    let install = case("1-install.json");
    let start = std::time::Instant::now();
    let got = call(
        &state,
        "claude-code",
        "PostToolUse",
        &config,
        &install["input"].to_string(),
    );
    assert_eq!(got, Value::Null);
    // The audit takes 200ms; the call did not wait for it.
    assert!(start.elapsed().as_millis() < 2000);
    let store = akhook_cli::store::Sqlite::open(&state.join("akhook/state.db")).unwrap();
    let waited = std::time::Instant::now();
    while store.get("akhook:background:s-1").unwrap().is_none() {
        assert!(
            waited.elapsed().as_secs() < 20,
            "the background function never finished: {}",
            fs::read_to_string(state.join("akhook/background.log")).unwrap_or_default()
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let next = case("2-next-call.json");
    let got = call(
        &state,
        "claude-code",
        "PreToolUse",
        &config,
        &next["input"].to_string(),
    );
    assert_eq!(got, next["stdout"]);
}

#[test]
fn init_registers_each_hook_once() {
    let project = state("init");
    fs::create_dir_all(&project).unwrap();
    let settings = project.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, r#"{"model": "opus", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "notify"}]}]}}"#).unwrap();
    let init = |agent: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_akhook"))
            .args(["init", agent])
            .current_dir(&project)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    init("claude-code");
    init("claude-code");
    let got: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(got["model"], "opus");
    let stop = got["hooks"]["Stop"].as_array().unwrap();
    assert_eq!(stop.len(), 2, "{stop:?}");
    assert_eq!(
        stop[1]["hooks"][0]["command"],
        "akhook claude-code hook Stop"
    );
    assert_eq!(
        got["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "akhook claude-code hook PreToolUse"
    );

    init("codex");
    let codex: Value =
        serde_json::from_str(&fs::read_to_string(project.join(".codex/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(
        codex["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "akhook codex hook PreToolUse"
    );

    init("opencode");
    let plugin = fs::read_to_string(project.join(".opencode/plugins/akhook/index.js")).unwrap();
    assert!(plugin.contains("opencode"));
}
