//! What a config loads is kept in the database: a call that needs no JS
//! starts no realm, and a changed file loads the config again.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, SystemTime},
};

use akhook_agent::Agent;
use akhook_cli::{agents::agent, cache, store::Sqlite};
use akhook_host::Host;
use diesel::{Connection, RunQueryDsl, sqlite::SqliteConnection};
use serde_json::json;

const CONFIG: &str = r#"
import { defineConfig } from "akhook"
import { context, deny } from "akhook/then"
import { matcher, regex } from "akhook/when"
import { reason } from "./reason.js"

const loud = matcher("loud", (text) => text === text.toUpperCase())

export default defineConfig([
  { id: "fixed", on: "tool.before", when: ({ command }) => regex(command, /^rm\b/), then: deny(reason) },
  { id: "js-then", on: "tool.before", when: ({ command }) => regex(command, /^curl\b/), then: () => deny("said in JS") },
  { id: "js-matcher", on: "turn.before", when: ({ turn }) => loud(turn.prompt), then: context("no need to shout") },
])
"#;

/// Writes a file as if `age` seconds ago: one that changed just now is not
/// kept.
fn write(path: &Path, text: &str, age: u64) {
    fs::write(path, text).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(age))
        .unwrap();
}

/// A project of the test's own: the config, the module it imports, akhook
/// where an import finds it, and a place for the state.
struct Project {
    dir: PathBuf,
}

impl Project {
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cache-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        let akhook = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/akhook");
        std::os::unix::fs::symlink(
            akhook.canonicalize().unwrap(),
            dir.join("node_modules/akhook"),
        )
        .unwrap();
        let project = Self { dir };
        write(&project.config(), CONFIG, 60);
        write(&project.reason(), "export const reason = \"first\"\n", 60);
        project
    }

    fn config(&self) -> PathBuf {
        self.dir.join("akhook.config.js")
    }

    fn reason(&self) -> PathBuf {
        self.dir.join("reason.js")
    }

    fn state(&self) -> PathBuf {
        self.dir.join("state/akhook/state.db")
    }

    /// A host as a process gets one.
    fn host(&self) -> Host<Box<dyn Agent>> {
        cache::host(
            agent("claude-code").unwrap(),
            &self.config(),
            Arc::new(Sqlite::open(&self.state()).unwrap()),
        )
        .unwrap()
    }
}

fn bash(command: &str) -> String {
    json!({
        "session_id": "s-1",
        "transcript_path": "/tmp/t.jsonl",
        "cwd": "/repo",
        "permission_mode": "default",
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": { "command": command },
        "tool_use_id": "toolu_1",
    })
    .to_string()
}

fn prompt(text: &str) -> String {
    json!({
        "session_id": "s-1",
        "transcript_path": "/tmp/t.jsonl",
        "cwd": "/repo",
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    })
    .to_string()
}

fn answer(host: &Host<Box<dyn Agent>>, hook: &str, input: &str) -> String {
    host.hook(hook, input).unwrap().output.stdout
}

#[test]
fn a_kept_config_starts_a_realm_only_for_js() {
    let project = Project::new("lazy");
    // Nothing is kept yet: the config is loaded in a realm.
    assert!(project.host().started());

    let host = project.host();
    assert!(!host.started());
    assert!(answer(&host, "PreToolUse", &bash("rm -rf target")).contains("first"));
    assert_eq!(answer(&host, "PreToolUse", &bash("ls")), "");
    assert!(!host.started(), "fixed rules started a realm");
    // A rule whose `then` is a function.
    assert!(answer(&host, "PreToolUse", &bash("curl example.com")).contains("said in JS"));
    assert!(host.started());

    // A `when` with a matcher written in JS.
    let host = project.host();
    assert!(!host.started());
    assert!(answer(&host, "UserPromptSubmit", &prompt("STOP")).contains("no need to shout"));
    assert!(host.started());
    assert_eq!(answer(&host, "UserPromptSubmit", &prompt("stop")), "");
}

#[test]
fn a_changed_file_loads_the_config_again() {
    let project = Project::new("changed");
    project.host();
    assert!(!project.host().started());

    // A module the config imports.
    write(&project.reason(), "export const reason = \"second\"\n", 30);
    let host = project.host();
    assert!(host.started());
    assert!(answer(&host, "PreToolUse", &bash("rm -rf target")).contains("second"));
    // What it loaded then is kept in turn.
    let host = project.host();
    assert!(!host.started());
    assert!(answer(&host, "PreToolUse", &bash("rm -rf target")).contains("second"));

    // The config itself.
    write(&project.config(), &CONFIG.replace("^rm", "^mv"), 30);
    let host = project.host();
    assert!(host.started());
    assert_eq!(answer(&host, "PreToolUse", &bash("rm -rf target")), "");
    assert!(answer(&host, "PreToolUse", &bash("mv a b")).contains("second"));
    assert!(!project.host().started());

    // A module that went away: the load fails as it would without a cache.
    fs::remove_file(project.reason()).unwrap();
    let gone = cache::host(
        agent("claude-code").unwrap(),
        &project.config(),
        Arc::new(Sqlite::open(&project.state()).unwrap()),
    );
    assert!(gone.is_err());
}

#[test]
fn a_file_changed_just_now_is_not_kept() {
    let project = Project::new("just-now");
    write(&project.reason(), "export const reason = \"now\"\n", 0);
    assert!(project.host().started());
    let host = project.host();
    assert!(host.started());
    assert!(answer(&host, "PreToolUse", &bash("rm -rf target")).contains("now"));
}

#[test]
fn another_version_of_akhook_loads_the_config_again() {
    let project = Project::new("version");
    project.host();
    assert!(!project.host().started());
    let mut db = SqliteConnection::establish(project.state().to_str().unwrap()).unwrap();
    let changed = diesel::sql_query("UPDATE config SET akhook = '0.0.0'")
        .execute(&mut db)
        .unwrap();
    assert_eq!(changed, 1);
    assert!(project.host().started());
    assert!(!project.host().started());
}

#[test]
fn processes_load_a_config_at_once() {
    let project = Project::new("at-once");
    let input = bash("rm -rf target");
    let children: Vec<_> = (0..8)
        .map(|_| {
            let mut child = Command::new(env!("CARGO_BIN_EXE_akhook"))
                .args(["claude-code", "hook", "PreToolUse", "--config"])
                .arg(project.config())
                .env("XDG_STATE_HOME", project.dir.join("state"))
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
            child
        })
        .collect();
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8_lossy(&out.stdout).contains("first"));
    }
    // What they kept is whole.
    let host = project.host();
    assert!(!host.started());
    assert!(answer(&host, "PreToolUse", &bash("rm -rf target")).contains("first"));
}
