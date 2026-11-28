use std::cell::RefCell;

use akhook_agent::{Agent, HookError, Output};
use akhook_claude_code::ClaudeCode;
use akhook_core::{Rule, RuleSet};
use akhook_schema::{Answer, Decision, Event, FileAction, Hit, Kind, ToolKind};
use serde_json::{Value, json};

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

fn tool_call(tool: &str, tool_input: Value) -> Value {
    json!({"tool_name": tool, "tool_input": tool_input, "tool_use_id": "toolu_1"})
}

/// One hook call with rules that give `answer`: the event they were
/// asked about, and the output.
fn call_with(claude: &ClaudeCode, hook: &str, fields: Value, answer: Answer) -> (Event, Output) {
    let asked = RefCell::new(None);
    let rules = |event: &Event| {
        *asked.borrow_mut() = Some(event.clone());
        answer.clone()
    };
    let output = claude.hook(hook, &input(hook, fields), &rules).unwrap();
    (asked.into_inner().expect("the rules were asked"), output)
}

fn call(hook: &str, fields: Value, answer: Answer) -> (Event, Output) {
    call_with(&ClaudeCode::new(), hook, fields, answer)
}

fn event(hook: &str, fields: Value) -> Event {
    call(hook, fields, Answer::default()).0
}

fn stdout(output: &Output) -> Value {
    if output.stdout.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&output.stdout).unwrap()
    }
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

#[test]
fn tool_calls_become_events() {
    let bash = event(
        "PreToolUse",
        tool_call("Bash", json!({"command": "git push -f"})),
    );
    assert_eq!(bash.kind, Kind::ToolBefore);
    assert_eq!(
        (bash.agent.as_str(), bash.cwd.as_str()),
        ("claude-code", "/repo")
    );
    assert_eq!(bash.session.as_deref(), Some("s-1"));
    let tool = bash.tool.unwrap();
    assert_eq!((tool.name.as_str(), tool.kind), ("Bash", ToolKind::Shell));
    assert_eq!(tool.command.unwrap().text, "git push -f");

    let edit = event(
        "PreToolUse",
        tool_call(
            "Edit",
            json!({"file_path": "/repo/src/lib.rs", "old_string": "a", "new_string": "b"}),
        ),
    );
    let file = &edit.tool.unwrap().files[0];
    assert_eq!(file.path, "src/lib.rs");
    assert_eq!(file.action, FileAction::Modify);
    assert_eq!(file.added.as_deref(), Some("b"));

    let outside = event(
        "PreToolUse",
        tool_call("Write", json!({"file_path": "/etc/hosts", "content": "x"})),
    );
    assert_eq!(outside.tool.unwrap().files[0].path, "/etc/hosts");

    let multi = event(
        "PreToolUse",
        tool_call(
            "MultiEdit",
            json!({"file_path": "/repo/a.rs", "edits": [
                {"old_string": "x", "new_string": "one"},
                {"old_string": "y", "new_string": "two"}
            ]}),
        ),
    );
    assert_eq!(
        multi.tool.unwrap().files[0].added.as_deref(),
        Some("one\ntwo")
    );

    let mcp = event(
        "PreToolUse",
        tool_call("mcp__ops__deploy", json!({"to": "prod"})),
    );
    let tool = mcp.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Mcp);
    assert_eq!(tool.input, json!({"to": "prod"}));
}

#[test]
fn lifecycle_hooks_become_events() {
    let prompt = event("UserPromptSubmit", json!({"prompt": "fix it"}));
    assert_eq!(
        (prompt.kind, prompt.prompt.as_deref()),
        (Kind::Prompt, Some("fix it"))
    );
    let stop = event(
        "Stop",
        json!({"stop_hook_active": false, "last_assistant_message": "done"}),
    );
    assert_eq!(
        (stop.kind, stop.last_message.as_deref()),
        (Kind::Stop, Some("done"))
    );
}

#[test]
fn bad_input_is_refused() {
    let claude = ClaudeCode::new();
    let never = |_: &Event| -> Answer { panic!("no event, no rules") };
    let refused = |hook: &str, input: &str| claude.hook(hook, input, &never).unwrap_err();
    assert!(matches!(
        refused("BeforeLunch", "{}"),
        HookError::UnknownHook { .. }
    ));
    assert!(matches!(
        refused("Stop", &input("SessionEnd", json!({}))),
        HookError::Invalid { .. }
    ));
    let relative = json!({"cwd": "repo", "hook_event_name": "Stop"}).to_string();
    assert!(matches!(
        refused("Stop", &relative),
        HookError::Invalid { .. }
    ));
    assert!(matches!(
        refused("Stop", "not json"),
        HookError::Invalid { .. }
    ));
    assert!(matches!(
        refused("UserPromptSubmit", &input("UserPromptSubmit", json!({}))),
        HookError::Invalid { .. }
    ));
}

#[test]
fn answers_become_hook_output() {
    let bash = tool_call("Bash", json!({"command": "ls"}));
    let (_, denied) = call(
        "PreToolUse",
        bash.clone(),
        answer(Some(Decision::Deny), &["mind it"]),
    );
    assert_eq!(
        stdout(&denied),
        json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": "akhook [r]: why",
            "additionalContext": "mind it"
        }})
    );
    let (_, nothing) = call("PreToolUse", bash.clone(), Answer::default());
    assert_eq!(nothing, Output::default());

    let (_, blocked) = call("Stop", json!({}), answer(Some(Decision::Deny), &[]));
    assert_eq!(
        stdout(&blocked),
        json!({"decision": "block", "reason": "akhook [r]: why"})
    );

    let (_, refused) = call("PermissionRequest", bash, answer(Some(Decision::Deny), &[]));
    assert_eq!(
        stdout(&refused),
        json!({"hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": {"behavior": "deny", "message": "akhook [r]: why"}
        }})
    );

    let (_, late) = call(
        "SessionEnd",
        json!({"reason": "exit"}),
        answer(Some(Decision::Ask), &["late"]),
    );
    assert_eq!(stdout(&late), Value::Null);
    assert_eq!(
        late.diagnostics,
        [
            "Claude Code takes no ask on SessionEnd",
            "Claude Code takes no context on SessionEnd"
        ]
    );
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
    let input = input(
        "PreToolUse",
        tool_call(
            "Write",
            json!({"file_path": "/repo/app/.env.local", "content": "K=V"}),
        ),
    );
    let output = ClaudeCode::new()
        .hook("PreToolUse", &input, &|event| rules.answer(event))
        .unwrap();
    assert_eq!(
        stdout(&output)["hookSpecificOutput"]["permissionDecisionReason"],
        "akhook [no-env]: do not touch env files"
    );
}

#[test]
fn capabilities_follow_the_hooks() {
    let caps = ClaudeCode::new().capabilities();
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
    let (run, _) = call_with(
        &claude,
        "PreToolUse",
        tool_call("mcp__host__run", json!({"cmd": "make"})),
        Answer::default(),
    );
    let tool = run.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Shell);
    assert_eq!(tool.command.unwrap().text, "make");
    // Claude Code's own tools are still there.
    let (read, _) = call_with(
        &claude,
        "PreToolUse",
        tool_call("Read", json!({"file_path": "/repo/a"})),
        Answer::default(),
    );
    assert_eq!(read.tool.unwrap().kind, ToolKind::Read);
}
