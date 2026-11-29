use akhook_agent::{Agent, HookError, Output};
use akhook_codex::Codex;
use akhook_core::{Rule, RuleSet};
use akhook_schema::{Answer, Decision, Event, File, FileAction, Hit, Moment, ToolKind};
use serde_json::{Value, json};

fn input(hook: &str, fields: Value) -> String {
    let mut input = json!({
        "session_id": "thr_1",
        "turn_id": "turn_1",
        "transcript_path": "/home/u/.codex/sessions/rollout.jsonl",
        "cwd": "/repo",
        "hook_event_name": hook,
        "model": "gpt-5.5-codex",
        "permission_mode": "default",
    });
    input
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    input.to_string()
}

fn tool_call(tool: &str, tool_input: Value) -> Value {
    json!({"tool_name": tool, "tool_input": tool_input, "tool_use_id": "call_1"})
}

/// One hook call: the event in it, and the output for `answer`.
fn call(hook: &str, fields: Value, answer: Answer) -> (Event, Output) {
    let call = Codex.receive(hook, &input(hook, fields)).unwrap();
    let event = call.event().clone();
    (event, call.reply(&answer))
}

fn event(hook: &str, fields: Value) -> Event {
    call(hook, fields, Answer::default()).0
}

fn reply(hook: &str, fields: Value, answer: Answer) -> Output {
    call(hook, fields, answer).1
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

fn replacing(decision: Option<Decision>, value: Value) -> Answer {
    Answer {
        replace: Some(value),
        ..answer(decision, &[])
    }
}

fn bash(command: &str) -> Value {
    tool_call("Bash", json!({"command": command}))
}

fn patch(text: &str) -> Value {
    tool_call("apply_patch", json!({"command": text}))
}

fn write(path: &str, added: &str) -> File {
    File {
        path: path.into(),
        action: FileAction::Write,
        added: Some(added.into()),
    }
}

fn delete(path: &str) -> File {
    File {
        path: path.into(),
        action: FileAction::Delete,
        added: None,
    }
}

#[test]
fn tool_calls_become_events() {
    let shell = event("PreToolUse", bash("git push -f"));
    assert_eq!(shell.on, Moment::ToolBefore);
    assert_eq!(
        (shell.agent.as_str(), shell.cwd.as_str()),
        ("codex", "/repo")
    );
    assert_eq!(shell.scope.session.as_deref(), Some("thr_1"));
    assert_eq!(shell.scope.turn.as_deref(), Some("turn_1"));
    assert_eq!(shell.scope.subagent, None);
    let tool = shell.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Shell);
    assert_eq!(tool.command.as_deref(), Some("git push -f"));
    assert_eq!(tool.id.as_deref(), Some("call_1"));

    let mcp = event(
        "PreToolUse",
        tool_call("mcp__fs__read_file", json!({"path": "a"})),
    )
    .tool
    .unwrap();
    assert_eq!((mcp.kind, mcp.input), (ToolKind::Mcp, json!({"path": "a"})));
    let other = event("PreToolUse", tool_call("update_plan", json!({})));
    assert_eq!(other.tool.unwrap().kind, ToolKind::Other);

    // PermissionRequest is the same moment, without a call id.
    let asked = event(
        "PermissionRequest",
        json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf build", "description": null}}),
    );
    assert_eq!(asked.on, Moment::ToolBefore);
    assert_eq!(asked.tool.unwrap().command.as_deref(), Some("rm -rf build"));

    let subagent = event(
        "PreToolUse",
        json!({"tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_use_id": "c",
               "agent_id": "a-1", "agent_type": "explorer"}),
    );
    let subagent = subagent.scope.subagent.unwrap();
    assert_eq!(
        (subagent.id.as_str(), subagent.kind.as_deref()),
        ("a-1", Some("explorer"))
    );
}

#[test]
fn patches_become_files() {
    let tool = event(
        "PreToolUse",
        patch(
            "*** Begin Patch\n\
             *** Add File: src/new.rs\n\
             +fn main() {}\n\
             +\n\
             *** Update File: /repo/src/old.rs\n\
             @@ fn old()\n\
             -    a\n\
             +    b\n\
             \x20context\n\
             @@\n\
             +    c\n\
             *** Delete File: gone.txt\n\
             *** Update File: src/a.rs\n\
             *** Move to: src/b.rs\n\
             @@\n\
             +moved\n\
             *** Update File: /elsewhere/x\n\
             -only removed\n\
             *** End Patch",
        ),
    )
    .tool
    .unwrap();
    assert_eq!(tool.kind, ToolKind::Edit);
    assert_eq!(tool.command, None);
    assert_eq!(
        tool.files,
        [
            write("src/new.rs", "fn main() {}\n"),
            write("src/old.rs", "    b\n    c"),
            delete("gone.txt"),
            delete("src/a.rs"),
            write("src/b.rs", "moved"),
            write("/elsewhere/x", ""),
        ]
    );
}

#[test]
fn what_a_call_did_comes_after_it() {
    let after = event(
        "PostToolUse",
        json!({"tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_use_id": "c",
               "tool_response": "a\nb"}),
    );
    assert_eq!(after.on, Moment::ToolAfter);
    assert_eq!(after.tool.unwrap().output, Some(json!("a\nb")));
}

#[test]
fn turns_and_sessions_become_events() {
    let prompt = event("UserPromptSubmit", json!({"prompt": "deploy it"}));
    assert_eq!(prompt.on, Moment::TurnBefore);
    assert_eq!(prompt.turn.unwrap().prompt.as_deref(), Some("deploy it"));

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

    let subagent = event(
        "SubagentStop",
        json!({"agent_id": "a-1", "agent_type": "worker", "agent_transcript_path": null,
               "stop_hook_active": false, "last_assistant_message": null}),
    );
    assert_eq!(subagent.on, Moment::TurnAfter);
    assert_eq!(subagent.scope.subagent.unwrap().id, "a-1");

    for (hook, on) in [
        ("SessionStart", Moment::SessionBefore),
        ("SubagentStart", Moment::SessionBefore),
        ("SessionEnd", Moment::SessionAfter),
        ("PreCompact", Moment::CompactBefore),
        ("PostCompact", Moment::CompactAfter),
    ] {
        assert_eq!(event(hook, json!({})).on, on, "{hook}");
    }
}

#[test]
fn bad_input_is_refused() {
    for hook in ["PreModelRequest", "PostModelRequest", "Interrupt"] {
        assert!(matches!(
            Codex.receive(hook, &input(hook, json!({}))),
            Err(HookError::UnknownHook { agent: "codex", .. })
        ));
    }
    assert!(matches!(
        Codex.receive(
            "PreToolUse",
            &input("PreToolUse", tool_call("Bash", json!({})))
        ),
        Err(HookError::Invalid { .. })
    ));
}

#[test]
fn answers_become_hook_output() {
    let deny = reply(
        "PreToolUse",
        bash("ls"),
        answer(Some(Decision::Deny), &["c"]),
    );
    assert_eq!(
        stdout(&deny),
        json!({"hookSpecificOutput": {"hookEventName": "PreToolUse",
            "permissionDecision": "deny", "permissionDecisionReason": "akhook [r]: why",
            "additionalContext": "c"}})
    );

    // Codex refuses an ask, and an allow without new input: neither is written.
    let ask = reply("PreToolUse", bash("ls"), answer(Some(Decision::Ask), &[]));
    assert_eq!(stdout(&ask), Value::Null);
    assert_eq!(ask.diagnostics, ["Codex takes no ask on PreToolUse"]);
    let allow = reply("PreToolUse", bash("ls"), answer(Some(Decision::Allow), &[]));
    assert_eq!((stdout(&allow), allow.diagnostics.len()), (Value::Null, 0));

    let request = json!({"tool_name": "Bash", "tool_input": {"command": "ls"}});
    let allowed = reply(
        "PermissionRequest",
        request.clone(),
        answer(Some(Decision::Allow), &["c"]),
    );
    assert_eq!(
        stdout(&allowed),
        json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest",
            "decision": {"behavior": "allow"}}})
    );
    assert_eq!(
        allowed.diagnostics,
        ["Codex takes no context on PermissionRequest"]
    );
    let denied = reply(
        "PermissionRequest",
        request.clone(),
        answer(Some(Decision::Deny), &[]),
    );
    assert_eq!(
        stdout(&denied)["hookSpecificOutput"]["decision"],
        json!({"behavior": "deny", "message": "akhook [r]: why"})
    );
    let asked = reply(
        "PermissionRequest",
        request,
        answer(Some(Decision::Ask), &[]),
    );
    assert_eq!((stdout(&asked), asked.diagnostics.len()), (Value::Null, 0));

    let post = reply(
        "PostToolUse",
        json!({"tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_response": ""}),
        answer(Some(Decision::Deny), &["c"]),
    );
    assert_eq!(
        stdout(&post),
        json!({"decision": "block", "reason": "akhook [r]: why",
            "hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": "c"}})
    );

    let prompt = reply(
        "UserPromptSubmit",
        json!({"prompt": "p"}),
        answer(None, &["a", "b"]),
    );
    assert_eq!(
        stdout(&prompt),
        json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit",
            "additionalContext": "a\n\nb"}})
    );

    let stop = reply(
        "Stop",
        json!({"stop_hook_active": false}),
        answer(Some(Decision::Deny), &["c"]),
    );
    assert_eq!(
        stdout(&stop),
        json!({"decision": "block", "reason": "akhook [r]: why"})
    );
    assert_eq!(stop.diagnostics, ["Codex takes no context on Stop"]);

    let compact = reply(
        "PreCompact",
        json!({"trigger": "auto"}),
        answer(Some(Decision::Deny), &[]),
    );
    assert_eq!(
        stdout(&compact),
        json!({"continue": false, "stopReason": "akhook [r]: why"})
    );

    let start = reply(
        "SessionStart",
        json!({"source": "startup"}),
        answer(None, &["hi"]),
    );
    assert_eq!(
        stdout(&start),
        json!({"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": "hi"}})
    );
    let end = reply(
        "SessionEnd",
        json!({"reason": "other"}),
        answer(None, &["bye"]),
    );
    assert_eq!(stdout(&end), Value::Null);
    assert_eq!(end.diagnostics, ["Codex takes no context on SessionEnd"]);
}

#[test]
fn a_replacement_goes_where_the_hook_takes_one() {
    let new = json!({"command": "npm ci"});
    let rewritten = reply(
        "PreToolUse",
        bash("npm install"),
        replacing(None, new.clone()),
    );
    assert_eq!(
        stdout(&rewritten),
        json!({"hookSpecificOutput": {"hookEventName": "PreToolUse",
            "permissionDecision": "allow", "updatedInput": {"command": "npm ci"}}})
    );
    // A deny wins over the new input; Codex takes no input with a deny.
    let denied = reply(
        "PreToolUse",
        bash("npm install"),
        replacing(Some(Decision::Deny), new.clone()),
    );
    assert_eq!(
        stdout(&denied)["hookSpecificOutput"]["updatedInput"],
        Value::Null
    );
    assert_eq!(denied.diagnostics, ["Codex takes no replace on PreToolUse"]);

    for hook in ["PermissionRequest", "PostToolUse"] {
        let ignored = reply(
            hook,
            json!({"tool_name": "Bash", "tool_input": {"command": "ls"}}),
            replacing(None, new.clone()),
        );
        assert_eq!(stdout(&ignored), Value::Null, "{hook}");
        assert_eq!(
            ignored.diagnostics,
            [format!("Codex takes no replace on {hook}")]
        );
    }
}

#[test]
fn rules_answer_codex() {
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
    let decide = |text: &str| {
        let input = input("PreToolUse", patch(text));
        let call = Codex.receive("PreToolUse", &input).unwrap();
        let answer = rules.answer(call.event());
        stdout(&call.reply(&answer))
    };
    assert_eq!(
        decide(
            "*** Begin Patch\n*** Update File: README.md\n+x\n*** Add File: app/.env.local\n+K=V\n*** End Patch"
        )["hookSpecificOutput"]["permissionDecisionReason"],
        "akhook [no-env]: do not touch env files"
    );
    assert_eq!(
        decide("*** Begin Patch\n*** Update File: README.md\n+x\n*** End Patch"),
        Value::Null
    );
}

#[test]
fn capabilities_say_codex_never_asks() {
    let caps = Codex.capabilities();
    assert_eq!(caps.0.len(), 8);
    assert!(caps.0.values().all(|e| !e.decide.contains(&Decision::Ask)));
    let tool_before = &caps.0[&Moment::ToolBefore];
    assert_eq!(tool_before.decide, [Decision::Allow, Decision::Deny]);
    assert!(tool_before.context && tool_before.replace);
    assert!(!caps.0[&Moment::ToolAfter].replace);
    assert_eq!(caps.0[&Moment::CompactBefore].decide, [Decision::Deny]);
}
