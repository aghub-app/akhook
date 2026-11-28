use akhook_agent::{Agent, DecodeError};
use akhook_claude_code::ClaudeCode;
use akhook_core::{Rule, RuleSet};
use akhook_schema::{Answer, Decision, FileAction, Hit, Kind, ToolKind};
use serde_json::{Value, json};

fn claude() -> ClaudeCode {
    ClaudeCode::new()
}

fn input(hook: &str, fields: Value) -> String {
    let mut input = json!({
        "session_id": "s-1",
        "transcript_path": "/home/u/.claude/projects/p/s-1.jsonl",
        "cwd": "/repo",
        "permission_mode": "default",
        "hook_event_name": hook,
    });
    input
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    input.to_string()
}

fn pre_tool_use(tool: &str, tool_input: Value) -> String {
    input(
        "PreToolUse",
        json!({"tool_name": tool, "tool_input": tool_input, "tool_use_id": "toolu_1"}),
    )
}

#[test]
fn tool_calls_become_events() {
    let bash = claude()
        .decode(
            "PreToolUse",
            &pre_tool_use("Bash", json!({"command": "git push -f"})),
        )
        .unwrap();
    assert_eq!(bash.kind, Kind::ToolBefore);
    assert_eq!(
        (bash.agent.as_str(), bash.cwd.as_str()),
        ("claude-code", "/repo")
    );
    assert_eq!(bash.session.as_deref(), Some("s-1"));
    let tool = bash.tool.unwrap();
    assert_eq!((tool.name.as_str(), tool.kind), ("Bash", ToolKind::Shell));
    assert_eq!(tool.command.unwrap().text, "git push -f");

    let edit = claude()
        .decode(
            "PreToolUse",
            &pre_tool_use(
                "Edit",
                json!({"file_path": "/repo/src/lib.rs", "old_string": "a", "new_string": "b"}),
            ),
        )
        .unwrap();
    let file = &edit.tool.unwrap().files[0];
    assert_eq!(file.path, "src/lib.rs");
    assert_eq!(file.action, FileAction::Modify);
    assert_eq!(file.added.as_deref(), Some("b"));

    let outside = claude()
        .decode(
            "PreToolUse",
            &pre_tool_use("Write", json!({"file_path": "/etc/hosts", "content": "x"})),
        )
        .unwrap();
    assert_eq!(outside.tool.unwrap().files[0].path, "/etc/hosts");

    let multi = claude()
        .decode(
            "PreToolUse",
            &pre_tool_use(
                "MultiEdit",
                json!({"file_path": "/repo/a.rs", "edits": [
                    {"old_string": "x", "new_string": "one"},
                    {"old_string": "y", "new_string": "two"}
                ]}),
            ),
        )
        .unwrap();
    assert_eq!(
        multi.tool.unwrap().files[0].added.as_deref(),
        Some("one\ntwo")
    );

    let mcp = claude()
        .decode(
            "PreToolUse",
            &pre_tool_use("mcp__ops__deploy", json!({"to": "prod"})),
        )
        .unwrap();
    let tool = mcp.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Mcp);
    assert_eq!(tool.input, json!({"to": "prod"}));
}

#[test]
fn lifecycle_hooks_become_events() {
    let prompt = claude()
        .decode(
            "UserPromptSubmit",
            &input("UserPromptSubmit", json!({"prompt": "fix it"})),
        )
        .unwrap();
    assert_eq!(
        (prompt.kind, prompt.prompt.as_deref()),
        (Kind::Prompt, Some("fix it"))
    );

    let stop = claude()
        .decode(
            "Stop",
            &input(
                "Stop",
                json!({"stop_hook_active": false, "last_assistant_message": "done"}),
            ),
        )
        .unwrap();
    assert_eq!(
        (stop.kind, stop.last_message.as_deref()),
        (Kind::Stop, Some("done"))
    );
}

#[test]
fn bad_input_is_refused() {
    assert!(matches!(
        ClaudeCode::new().decode("BeforeLunch", "{}"),
        Err(DecodeError::UnknownHook { .. })
    ));
    assert!(matches!(
        ClaudeCode::new().decode("Stop", &input("SessionEnd", json!({}))),
        Err(DecodeError::Invalid { .. })
    ));
    let relative = json!({"cwd": "repo", "hook_event_name": "Stop"}).to_string();
    assert!(matches!(
        ClaudeCode::new().decode("Stop", &relative),
        Err(DecodeError::Invalid { .. })
    ));
    assert!(matches!(
        ClaudeCode::new().decode("Stop", "not json"),
        Err(DecodeError::Invalid { .. })
    ));
}

fn answer(decision: Option<Decision>, context: &[&str]) -> Answer {
    Answer {
        decision,
        hits: decision
            .map(|decision| Hit {
                rule: "r".into(),
                decision,
                reason: Some("why".into()),
            })
            .into_iter()
            .collect(),
        context: context.iter().map(|c| c.to_string()).collect(),
    }
}

fn stdout(hook: &str, fields: Value, answer: &Answer) -> (Value, Vec<String>) {
    let event = ClaudeCode::new()
        .decode(hook, &input(hook, fields))
        .unwrap();
    let output = ClaudeCode::new().encode(&event, answer);
    assert_eq!(output.exit_code, 0);
    let stdout = if output.stdout.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&output.stdout).unwrap()
    };
    (stdout, output.diagnostics)
}

#[test]
fn answers_become_hook_output() {
    let bash = json!({"tool_name": "Bash", "tool_input": {"command": "ls"}});
    assert_eq!(
        stdout(
            "PreToolUse",
            bash.clone(),
            &answer(Some(Decision::Deny), &["mind it"])
        )
        .0,
        json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": "akhook [r]: why",
            "additionalContext": "mind it"
        }})
    );
    assert_eq!(
        stdout("PreToolUse", bash.clone(), &Answer::default()).0,
        Value::Null
    );

    assert_eq!(
        stdout("Stop", json!({}), &answer(Some(Decision::Deny), &[])).0,
        json!({"decision": "block", "reason": "akhook [r]: why"})
    );
    assert_eq!(
        stdout(
            "PermissionRequest",
            bash,
            &answer(Some(Decision::Deny), &[])
        )
        .0,
        json!({"hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": {"behavior": "deny", "message": "akhook [r]: why"}
        }})
    );

    let (out, diagnostics) = stdout(
        "SessionEnd",
        json!({"reason": "exit"}),
        &answer(None, &["late"]),
    );
    assert_eq!(out, Value::Null);
    assert_eq!(diagnostics, ["Claude Code takes no context on SessionEnd"]);
}

#[test]
fn rules_answer_claude_code() {
    let rules: Vec<Rule> = serde_json::from_value(json!([{
        "id": "no-env",
        "on": "tool.before",
        "when": {"all": [
            {"match": {"field": "tool.kind", "test": {"eq": "edit"}}},
            {"match": {"field": "file.path", "test": {"glob": "**/.env*"}}}
        ]},
        "then": {"deny": "do not touch env files"}
    }]))
    .unwrap();
    let rules = RuleSet::new(rules, &akhook_std::matchers()).unwrap();
    let event = claude()
        .decode(
            "PreToolUse",
            &pre_tool_use(
                "Write",
                json!({"file_path": "/repo/app/.env.local", "content": "K=V"}),
            ),
        )
        .unwrap();
    let output = ClaudeCode::new().encode(&event, &rules.answer(&event));
    let stdout: Value = serde_json::from_str(&output.stdout).unwrap();
    assert_eq!(
        stdout["hookSpecificOutput"]["permissionDecisionReason"],
        "akhook [no-env]: do not touch env files"
    );
}

#[test]
fn capabilities_follow_the_hooks() {
    let caps = claude().capabilities();
    assert_eq!(caps.events.len(), 13);
    assert_eq!(
        caps.context,
        [
            Kind::ToolBefore,
            Kind::ToolAfter,
            Kind::ToolFailed,
            Kind::Prompt,
            Kind::SubagentStart,
            Kind::SessionStart
        ]
    );
    assert_eq!(
        caps.deny,
        [
            Kind::ToolBefore,
            Kind::ToolAfter,
            Kind::Permission,
            Kind::Prompt,
            Kind::Stop,
            Kind::SubagentStop
        ]
    );
}

#[test]
fn a_host_brings_its_own_tools() {
    use akhook_agent::{Cx, Derived, ToolStrategy};
    use akhook_schema::Command;

    /// A host's shell tool: `{"cmd": "..."}`.
    struct RunShell;

    impl ToolStrategy for RunShell {
        fn kind(&self) -> ToolKind {
            ToolKind::Shell
        }

        fn derive(&self, input: &Value, _: &Cx) -> Result<Derived, String> {
            let text = input["cmd"].as_str().ok_or("no cmd")?.to_owned();
            Ok(Derived {
                command: Some(Command {
                    text,
                    argv: Vec::new(),
                }),
                ..Derived::default()
            })
        }
    }

    let claude =
        ClaudeCode::with_tools(akhook_claude_code::tools().named("mcp__host__run", RunShell));
    let event = claude
        .decode(
            "PreToolUse",
            &pre_tool_use("mcp__host__run", json!({"cmd": "make"})),
        )
        .unwrap();
    let tool = event.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Shell);
    assert_eq!(tool.command.unwrap().text, "make");
    // Claude Code's own tools are still there.
    let read = claude
        .decode(
            "PreToolUse",
            &pre_tool_use("Read", json!({"file_path": "/repo/a"})),
        )
        .unwrap();
    assert_eq!(read.tool.unwrap().kind, ToolKind::Read);
}
