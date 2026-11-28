use akhook_agent::{Agent, HookError, Output};
use akhook_claude_code::ClaudeCode;
use akhook_core::{Rule, RuleSet};
use akhook_schema::{Answer, Decision, Event, FileAction, Hit, Moment, ToolKind};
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

/// One hook call: the event in it, and the output for `answer`.
fn call(hook: &str, fields: Value, answer: Answer) -> (Event, Output) {
    let call = ClaudeCode.receive(hook, &input(hook, fields)).unwrap();
    let event = call.event().clone();
    (event, call.reply(&answer))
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
        replace: None,
    }
}

fn replacing(value: Value) -> Answer {
    Answer {
        replace: Some(value),
        ..Answer::default()
    }
}

#[test]
fn tool_calls_become_events() {
    let bash = event(
        "PreToolUse",
        tool_call("Bash", json!({"command": "git push -f"})),
    );
    assert_eq!(bash.on, Moment::ToolBefore);
    assert_eq!(
        (bash.agent.as_str(), bash.cwd.as_str()),
        ("claude-code", "/repo")
    );
    assert_eq!(bash.scope.session.as_deref(), Some("s-1"));
    assert_eq!(bash.scope.subagent, None);
    let tool = bash.tool.unwrap();
    assert_eq!((tool.name.as_str(), tool.kind), ("Bash", ToolKind::Shell));
    assert_eq!(tool.id.as_deref(), Some("toolu_1"));
    assert_eq!(tool.command.as_deref(), Some("git push -f"));

    let edit = event(
        "PreToolUse",
        tool_call(
            "Edit",
            json!({"file_path": "/repo/src/lib.rs", "old_string": "a", "new_string": "b"}),
        ),
    );
    let file = &edit.tool.unwrap().files[0];
    assert_eq!(
        (file.path.as_str(), file.action),
        ("src/lib.rs", FileAction::Write)
    );
    assert_eq!(file.added.as_deref(), Some("b"));

    let read = event(
        "PreToolUse",
        tool_call("Read", json!({"file_path": "/repo/README.md"})),
    );
    let file = &read.tool.unwrap().files[0];
    assert_eq!(
        (file.path.as_str(), file.action),
        ("README.md", FileAction::Read)
    );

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

    let permission = event(
        "PermissionRequest",
        tool_call("Bash", json!({"command": "ls"})),
    );
    assert_eq!(permission.on, Moment::ToolBefore);
}

#[test]
fn what_a_call_did_comes_after_it() {
    let mut done = tool_call("Bash", json!({"command": "ls"}));
    done["tool_response"] = json!({"stdout": "a b", "stderr": ""});
    let after = event("PostToolUse", done).tool.unwrap();
    assert_eq!(after.output, Some(json!({"stdout": "a b", "stderr": ""})));
    assert_eq!(after.error, None);

    let mut failed = tool_call("Bash", json!({"command": "make"}));
    failed["error"] = json!("make: *** no rule");
    let failed = event("PostToolUseFailure", failed);
    assert_eq!(failed.on, Moment::ToolAfter);
    assert_eq!(
        failed.tool.unwrap().error.as_deref(),
        Some("make: *** no rule")
    );
}

#[test]
fn turns_and_sessions_become_events() {
    let prompt = event("UserPromptSubmit", json!({"prompt": "fix it"}));
    assert_eq!(prompt.on, Moment::TurnBefore);
    assert_eq!(prompt.turn.unwrap().prompt.as_deref(), Some("fix it"));

    let stop = event(
        "Stop",
        json!({"stop_hook_active": true, "last_assistant_message": "done"}),
    );
    assert_eq!(stop.on, Moment::TurnAfter);
    let turn = stop.turn.unwrap();
    assert_eq!(
        (turn.message.as_deref(), turn.continued),
        (Some("done"), true)
    );

    let subagent = json!({"agent_id": "a-7", "agent_type": "reviewer"});
    let sub_stop = event("SubagentStop", subagent.clone());
    assert_eq!(sub_stop.on, Moment::TurnAfter);
    let scope = sub_stop.scope.subagent.unwrap();
    assert_eq!(
        (scope.id.as_str(), scope.kind.as_deref()),
        ("a-7", Some("reviewer"))
    );
    let sub_start = event("SubagentStart", subagent);
    assert_eq!(sub_start.on, Moment::SessionBefore);
    assert!(sub_start.scope.subagent.is_some());

    assert_eq!(
        event("SessionStart", json!({"source": "startup"})).on,
        Moment::SessionBefore
    );
    assert_eq!(
        event("SessionEnd", json!({"reason": "exit"})).on,
        Moment::SessionAfter
    );
    assert_eq!(
        event("PreCompact", json!({"trigger": "auto"})).on,
        Moment::CompactBefore
    );
    assert_eq!(
        event("PostCompact", json!({"trigger": "auto"})).on,
        Moment::CompactAfter
    );
}

#[test]
fn bad_input_is_refused() {
    let refused = |hook: &str, input: &str| match ClaudeCode.receive(hook, input) {
        Ok(_) => panic!("{hook} {input} was received"),
        Err(error) => error,
    };
    assert!(matches!(
        refused("Notification", &input("Notification", json!({}))),
        HookError::UnknownHook { .. }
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
            "Claude Code takes no context on SessionEnd",
            "Claude Code takes no ask on SessionEnd"
        ]
    );
}

#[test]
fn a_replacement_goes_where_the_hook_takes_one() {
    let bash = tool_call("Bash", json!({"command": "rm -rf build"}));
    let (_, rewritten) = call(
        "PreToolUse",
        bash.clone(),
        replacing(json!({"command": "rm -rf ./build"})),
    );
    assert_eq!(
        stdout(&rewritten)["hookSpecificOutput"]["updatedInput"],
        json!({"command": "rm -rf ./build"})
    );

    let (_, redacted) = call(
        "PostToolUse",
        bash,
        replacing(json!({"stdout": "[redacted]"})),
    );
    assert_eq!(
        stdout(&redacted)["hookSpecificOutput"]["updatedToolOutput"],
        json!({"stdout": "[redacted]"})
    );

    let (_, ignored) = call(
        "UserPromptSubmit",
        json!({"prompt": "hi"}),
        replacing(json!("hello")),
    );
    assert_eq!(stdout(&ignored), Value::Null);
    assert_eq!(
        ignored.diagnostics,
        ["Claude Code takes no replace on UserPromptSubmit"]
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
    let call = ClaudeCode.receive("PreToolUse", &input).unwrap();
    let answer = rules.answer(call.event());
    let output = call.reply(&answer);
    assert_eq!(
        stdout(&output)["hookSpecificOutput"]["permissionDecisionReason"],
        "akhook [no-env]: do not touch env files"
    );
}

#[test]
fn capabilities_cover_every_moment() {
    let caps = ClaudeCode.capabilities();
    assert_eq!(caps.0.len(), 8);
    let tool_before = &caps.0[&Moment::ToolBefore];
    assert_eq!(
        tool_before.decide,
        [Decision::Allow, Decision::Ask, Decision::Deny]
    );
    assert!(tool_before.context && tool_before.replace);
    assert_eq!(caps.0[&Moment::TurnAfter].decide, [Decision::Deny]);
}

#[test]
fn argv_rules_read_bash_scripts() {
    let rules: Vec<Rule> = serde_json::from_value(json!([{
        "id": "no-force-push",
        "on": "tool.before",
        "when": {"match": {"field": "command",
                           "test": {"argv": ["git", "push", {"one_of": ["--force", "-f"]}]}}},
        "then": {"deny": "check the remote branch first"}
    }]))
    .unwrap();
    let rules = RuleSet::new(rules, &akhook_std::matchers()).unwrap();
    let decide = |script: &str| {
        let input = input("PreToolUse", tool_call("Bash", json!({"command": script})));
        let call = ClaudeCode.receive("PreToolUse", &input).unwrap();
        rules.answer(call.event()).decision
    };
    assert_eq!(
        decide("cargo test && GIT_TRACE=1 git push -f origin main"),
        Some(Decision::Deny)
    );
    assert_eq!(
        decide(r#"bash -c "git push --force""#),
        Some(Decision::Deny)
    );
    assert_eq!(decide("git push origin main; echo -f"), None);
    assert_eq!(decide("echo 'git push -f'"), None);
}
