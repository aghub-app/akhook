use akhook_agent::{Agent, HookError, Output};
use akhook_core::{Rule, RuleSet};
use akhook_opencode::OpenCode;
use akhook_schema::{Answer, Decision, Event, FileAction, Hit, Moment, ToolKind};
use serde_json::{Value, json};

/// A hook's input as the plugin forwards it.
fn input(fields: Value) -> String {
    let mut input = json!({
        "directory": "/repo",
        "sessionID": "ses_1",
        "agent": "build",
    });
    input
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    input.to_string()
}

fn tool_call(tool: &str, tool_input: Value) -> Value {
    json!({"tool": tool, "id": "call_1", "messageID": "msg_1", "codemode": false, "input": tool_input})
}

/// One hook call: the event in it, and the output for `answer`.
fn call(hook: &str, fields: Value, answer: Answer) -> (Event, Output) {
    let call = OpenCode.receive(hook, &input(fields)).unwrap();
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
    let before = "tool.execute.before";
    let shell = event(before, tool_call("shell", json!({"command": "git status"})));
    assert_eq!(shell.on, Moment::ToolBefore);
    assert_eq!(shell.agent, "opencode");
    assert_eq!(shell.cwd, "/repo");
    assert_eq!(shell.scope.session.as_deref(), Some("ses_1"));
    assert!(shell.scope.subagent.is_none());
    let tool = shell.tool.unwrap();
    assert_eq!(tool.id.as_deref(), Some("call_1"));
    assert_eq!(tool.kind, ToolKind::Shell);
    assert_eq!(tool.command.as_deref(), Some("git status"));

    let bash = event(before, tool_call("bash", json!({"command": "ls"})));
    assert_eq!(bash.tool.unwrap().kind, ToolKind::Shell);

    let edit = event(
        before,
        tool_call(
            "edit",
            json!({"path": "/repo/src/lib.rs", "oldString": "a", "newString": "b"}),
        ),
    );
    let tool = edit.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Edit);
    assert_eq!(tool.files[0].path, "src/lib.rs");
    assert_eq!(tool.files[0].action, FileAction::Write);
    assert_eq!(tool.files[0].added.as_deref(), Some("b"));

    let write = event(
        before,
        tool_call("write", json!({"path": "notes.md", "content": "hi"})),
    );
    let file = &write.tool.unwrap().files[0];
    assert_eq!(
        (file.path.as_str(), file.added.as_deref()),
        ("notes.md", Some("hi"))
    );

    let read = event(before, tool_call("read", json!({"path": "/etc/hosts"})));
    let tool = read.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Read);
    assert_eq!(tool.files[0].path, "/etc/hosts");
    assert_eq!(tool.files[0].action, FileAction::Read);

    for (name, kind) in [
        ("glob", ToolKind::Search),
        ("grep", ToolKind::Search),
        ("webfetch", ToolKind::Web),
        ("websearch", ToolKind::Web),
        ("todowrite", ToolKind::Other),
        ("subagent", ToolKind::Other),
    ] {
        assert_eq!(
            event(before, tool_call(name, json!({}))).tool.unwrap().kind,
            kind
        );
    }

    let mut mcp = tool_call("github_create_issue", json!({"title": "t"}));
    mcp["namespace"] = json!("github");
    assert_eq!(event(before, mcp).tool.unwrap().kind, ToolKind::Mcp);
    let mut own = tool_call("opencode_rename", json!({}));
    own["namespace"] = json!("opencode");
    assert_eq!(event(before, own).tool.unwrap().kind, ToolKind::Other);
}

#[test]
fn patches_give_the_files_they_touch() {
    let patch = "*** Begin Patch\n\
                 *** Add File: src/new.rs\n\
                 +fn new() {}\n\
                 +\n\
                 *** Update File: /repo/src/lib.rs\n\
                 *** Move to: src/core.rs\n\
                 @@ fn old\n\
                 -old\n\
                 +core\n\
                 *** Delete File: src/gone.rs\n\
                 *** End Patch\n";
    let event = event(
        "tool.execute.before",
        tool_call("patch", json!({"patchText": patch})),
    );
    let tool = event.tool.unwrap();
    assert_eq!(tool.kind, ToolKind::Edit);
    let files: Vec<_> = tool
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.action, f.added.as_deref()))
        .collect();
    assert_eq!(
        files,
        [
            ("src/new.rs", FileAction::Write, Some("fn new() {}\n")),
            ("src/lib.rs", FileAction::Delete, None),
            ("src/core.rs", FileAction::Write, Some("core")),
            ("src/gone.rs", FileAction::Delete, None),
        ]
    );
}

#[test]
fn what_a_call_did_comes_after_it() {
    let mut done = tool_call("shell", json!({"command": "ls"}));
    done["status"] = json!("completed");
    done["result"] = json!({"content": "a\nb"});
    let after = event("tool.execute.after", done);
    assert_eq!(after.on, Moment::ToolAfter);
    let tool = after.tool.unwrap();
    assert_eq!(tool.output, Some(json!({"content": "a\nb"})));
    assert!(tool.error.is_none());

    let mut failed = tool_call("shell", json!({"command": "nope"}));
    failed["status"] = json!("error");
    failed["error"] = json!({"message": "command not found"});
    let tool = event("tool.execute.after", failed).tool.unwrap();
    assert_eq!(tool.error.as_deref(), Some("command not found"));
    assert!(tool.output.is_none());
}

#[test]
fn turns_and_sessions_become_events() {
    let prompt = event(
        "session.prompt",
        json!({"messageID": "msg_1", "prompt": {"text": "fix the bug", "files": []}}),
    );
    assert_eq!(prompt.on, Moment::TurnBefore);
    assert_eq!(prompt.turn.unwrap().prompt.as_deref(), Some("fix the bug"));

    let idle = event("session.experimental.idle", json!({"continued": true}));
    assert_eq!(idle.on, Moment::TurnAfter);
    assert!(idle.turn.unwrap().continued);
    let idle = event("session.experimental.idle", json!({}));
    let turn = idle.turn.unwrap();
    assert!(!turn.continued);
    assert_eq!(turn.message, None);
    let idle = event(
        "session.experimental.idle",
        json!({"message": "the tests pass"}),
    );
    assert_eq!(
        idle.turn.unwrap().message.as_deref(),
        Some("the tests pass")
    );

    assert_eq!(event("session.start", json!({})).on, Moment::SessionBefore);
    assert_eq!(
        event("session.compaction", json!({})).on,
        Moment::CompactBefore
    );
}

#[test]
fn a_subagent_session_is_a_subagent_scope() {
    let start = event(
        "session.start",
        json!({"sessionID": "ses_2", "parentID": "ses_1", "agent": "explore"}),
    );
    assert_eq!(start.scope.session.as_deref(), Some("ses_1"));
    let subagent = start.scope.subagent.unwrap();
    assert_eq!(subagent.id, "ses_2");
    assert_eq!(subagent.kind.as_deref(), Some("explore"));
}

#[test]
fn bad_input_is_refused() {
    assert!(matches!(
        OpenCode.receive("event", "{}"),
        Err(HookError::UnknownHook { .. })
    ));
    assert!(matches!(
        OpenCode.receive("tool.execute.before", "{}"),
        Err(HookError::Invalid { .. })
    ));
    let no_command = input(tool_call("shell", json!({})));
    assert!(matches!(
        OpenCode.receive("tool.execute.before", &no_command),
        Err(HookError::Invalid { .. })
    ));
}

#[test]
fn answers_become_what_the_plugin_applies() {
    let before = "tool.execute.before";
    let shell = || tool_call("shell", json!({"command": "ls"}));

    let (_, output) = call(before, shell(), Answer::default());
    assert_eq!(output.stdout, "");
    assert!(output.diagnostics.is_empty());

    let (_, output) = call(before, shell(), answer(Some(Decision::Deny), &[]));
    assert_eq!(stdout(&output), json!({"deny": "akhook [r]: why"}));
    let (_, output) = call(before, shell(), answer(Some(Decision::Ask), &[]));
    assert_eq!(stdout(&output), json!({"ask": "akhook [r]: why"}));
    let (_, output) = call(before, shell(), answer(Some(Decision::Allow), &[]));
    assert_eq!(stdout(&output), json!({"allow": true}));

    // OpenCode takes no context before a tool runs.
    let (_, output) = call(before, shell(), answer(None, &["note"]));
    assert_eq!(output.stdout, "");
    assert_eq!(
        output.diagnostics,
        ["OpenCode takes no context on tool.execute.before"]
    );

    let (_, output) = call(
        "session.prompt",
        json!({"prompt": {"text": "hi"}}),
        answer(Some(Decision::Deny), &["a", "b"]),
    );
    assert_eq!(
        stdout(&output),
        json!({"deny": "akhook [r]: why", "context": ["a", "b"]})
    );

    let (_, output) = call("session.start", json!({}), answer(None, &["welcome"]));
    assert_eq!(stdout(&output), json!({"context": ["welcome"]}));

    let (_, output) = call("session.compaction", json!({}), answer(None, &["keep"]));
    assert_eq!(stdout(&output), json!({"context": ["keep"]}));
    let (_, output) = call(
        "session.compaction",
        json!({}),
        answer(Some(Decision::Deny), &[]),
    );
    assert_eq!(output.stdout, "");
    assert_eq!(
        output.diagnostics,
        ["OpenCode takes no deny on session.compaction"]
    );

    let (_, output) = call(
        "session.experimental.idle",
        json!({}),
        answer(Some(Decision::Deny), &["ignored"]),
    );
    assert_eq!(stdout(&output), json!({"continue": "akhook [r]: why"}));
    assert_eq!(
        output.diagnostics,
        ["OpenCode takes no context on session.experimental.idle"]
    );
}

#[test]
fn after_a_call_text_is_added_to_what_it_returned() {
    let after = "tool.execute.after";
    let completed = || {
        let mut call = tool_call("read", json!({"path": "a.txt"}));
        call["status"] = json!("completed");
        call["result"] = json!({"content": "text"});
        call
    };
    let (_, output) = call(after, completed(), answer(Some(Decision::Deny), &["note"]));
    assert_eq!(
        stdout(&output),
        json!({"append": "akhook [r]: why\n\nnote"})
    );

    let (_, output) = call(after, completed(), replacing(json!("redacted")));
    assert_eq!(stdout(&output), json!({"result": {"content": "redacted"}}));
    let (_, output) = call(
        after,
        completed(),
        replacing(json!({"content": "c", "output": {"n": 1}})),
    );
    assert_eq!(
        stdout(&output),
        json!({"result": {"content": "c", "output": {"n": 1}}})
    );

    let mut failed = tool_call("read", json!({"path": "a.txt"}));
    failed["status"] = json!("error");
    failed["error"] = json!({"message": "not found"});
    let mut both = answer(Some(Decision::Deny), &["try b.txt"]);
    both.replace = Some(json!("x"));
    let (_, output) = call(after, failed, both);
    assert_eq!(stdout(&output), json!({"append": "try b.txt"}));
    assert_eq!(
        output.diagnostics,
        [
            "OpenCode takes no deny on a failed call on tool.execute.after",
            "OpenCode takes no replace on a failed call on tool.execute.after"
        ]
    );
}

#[test]
fn a_replacement_goes_where_the_hook_takes_one() {
    let (_, output) = call(
        "tool.execute.before",
        tool_call("shell", json!({"command": "rm -rf build"})),
        replacing(json!({"command": "rm -rf ./build"})),
    );
    assert_eq!(
        stdout(&output),
        json!({"input": {"command": "rm -rf ./build"}})
    );

    let (_, output) = call(
        "session.prompt",
        json!({"prompt": {"text": "hi"}}),
        replacing(json!("other")),
    );
    assert_eq!(output.stdout, "");
    assert_eq!(
        output.diagnostics,
        ["OpenCode takes no replace on session.prompt"]
    );
}

#[test]
fn rules_answer_opencode() {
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
    let input = input(tool_call(
        "write",
        json!({"path": "/repo/app/.env.local", "content": "K=V"}),
    ));
    let call = OpenCode.receive("tool.execute.before", &input).unwrap();
    let answer = rules.answer(call.event());
    let output = call.reply(&answer);
    assert_eq!(
        stdout(&output),
        json!({"deny": "akhook [no-env]: do not touch env files"})
    );
}

#[test]
fn capabilities_list_what_opencode_sends() {
    let caps = OpenCode.capabilities();
    assert_eq!(
        caps.0.keys().copied().collect::<Vec<_>>(),
        [
            Moment::SessionBefore,
            Moment::TurnBefore,
            Moment::TurnAfter,
            Moment::ToolBefore,
            Moment::ToolAfter,
            Moment::CompactBefore,
        ]
    );
    let tool_before = &caps.0[&Moment::ToolBefore];
    assert_eq!(
        tool_before.decide,
        [Decision::Allow, Decision::Ask, Decision::Deny]
    );
    assert!(!tool_before.context && tool_before.replace);
    assert_eq!(caps.0[&Moment::TurnAfter].decide, [Decision::Deny]);
    assert!(caps.0[&Moment::CompactBefore].decide.is_empty());
}

#[test]
fn the_plugin_is_shipped() {
    assert!(akhook_opencode::PLUGIN.contains("export default"));
    assert!(akhook_opencode::PLUGIN.contains("AKHOOK_BIN"));
}
