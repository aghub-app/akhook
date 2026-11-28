use akhook_core::{Answer, CondError, Decision, Event, Rule, RuleError, RuleSet};
use serde_json::{Value, json};

fn rules(rules: Value) -> RuleSet {
    try_rules(rules).unwrap()
}

fn try_rules(rules: Value) -> Result<RuleSet, RuleError> {
    let rules: Vec<Rule> = serde_json::from_value(rules).unwrap();
    RuleSet::new(rules)
}

fn tool(tool: Value) -> Event {
    serde_json::from_value(json!({
        "kind": "tool.before", "agent": "codex", "cwd": "/repo", "tool": tool
    }))
    .unwrap()
}

fn shell(text: &str, argv: Value) -> Event {
    tool(json!({
        "name": "Bash", "kind": "shell",
        "input": {"command": text},
        "command": {"text": text, "argv": argv}
    }))
}

fn edit(files: Value) -> Event {
    tool(json!({"name": "apply_patch", "kind": "edit", "files": files}))
}

fn decided(answer: &Answer) -> Option<(Decision, Vec<&str>)> {
    answer
        .decision
        .map(|d| (d, answer.hits.iter().map(|h| h.rule.as_str()).collect()))
}

fn force_push() -> Value {
    json!([{
        "id": "no-force-push",
        "on": "tool.before",
        "when": {"match": {"field": "command.argv",
                           "test": {"argv": ["git", "push", {"one_of": ["--force", "-f"]}]}}},
        "then": {"deny": "check the remote branch first"}
    }])
}

#[test]
fn argv_matches_each_simple_command() {
    let set = rules(force_push());
    let hit = shell(
        "cargo test && git push -f origin main",
        json!([["cargo", "test"], ["git", "push", "-f", "origin", "main"]]),
    );
    let answer = set.answer(&hit);
    assert_eq!(
        decided(&answer),
        Some((Decision::Deny, vec!["no-force-push"]))
    );
    assert_eq!(
        answer.hits[0].reason.as_deref(),
        Some("check the remote branch first")
    );

    let miss = shell(
        "git push origin main",
        json!([["git", "push", "origin", "main"]]),
    );
    assert_eq!(set.answer(&miss).decision, None);
    // Words of different commands never combine into one.
    let split = shell(
        "git push; echo -f",
        json!([["git", "push"], ["echo", "-f"]]),
    );
    assert_eq!(set.answer(&split).decision, None);
}

#[test]
fn a_files_fields_come_from_the_same_file() {
    let set = rules(json!([{
        "id": "no-unwrap",
        "on": "tool.before",
        "when": {"all": [
            {"match": {"field": "file.path", "test": {"glob": "**/*.rs"}}},
            {"not": {"match": {"field": "file.path", "test": {"glob": "src/generated/**"}}}},
            {"match": {"field": "file.added", "test": {"regex": "\\.unwrap\\(\\)"}}}
        ]},
        "then": {"deny": "use ? or expect"}
    }]));
    // The .rs file adds nothing bad; the unwrap is in a file that is not .rs.
    let crossed = edit(json!([
        {"path": "src/lib.rs", "action": "modify", "added": "let x = y?;"},
        {"path": "notes.md", "action": "modify", "added": "call .unwrap() here"}
    ]));
    assert_eq!(set.answer(&crossed).decision, None);

    let generated = edit(json!([
        {"path": "src/generated/api.rs", "action": "create", "added": "x.unwrap()"}
    ]));
    assert_eq!(set.answer(&generated).decision, None);

    let bad = edit(json!([
        {"path": "README.md", "action": "modify", "added": "x.unwrap()"},
        {"path": "src/main.rs", "action": "modify", "added": "x.unwrap()"}
    ]));
    assert_eq!(set.answer(&bad).decision, Some(Decision::Deny));
}

#[test]
fn file_rules_hold_on_no_call_without_files() {
    let set = rules(json!([{
        "id": "outside-src",
        "on": "tool.before",
        "when": {"not": {"match": {"field": "file.path", "test": {"glob": "src/**"}}}},
        "then": {"ask": "edits outside src need a look"}
    }]));
    assert_eq!(set.answer(&shell("ls", json!([["ls"]]))).decision, None);
    let outside = edit(json!([
        {"path": "src/a.rs", "action": "modify"},
        {"path": "build.rs", "action": "modify"}
    ]));
    assert_eq!(set.answer(&outside).decision, Some(Decision::Ask));
}

#[test]
fn the_strictest_decision_wins_and_allow_overrides_nothing() {
    let set = rules(json!([
        {"id": "trust-shell", "on": "tool.before",
         "when": {"match": {"field": "tool.kind", "test": {"eq": "shell"}}},
         "then": "allow"},
        {"id": "careful-git", "on": "tool.before",
         "when": {"match": {"field": "command.argv", "test": {"argv": ["git"]}}},
         "then": {"ask": "git changes history"}},
        {"id": "no-force-push", "on": "tool.before",
         "when": {"match": {"field": "command.argv",
                            "test": {"argv": ["git", "push", {"one_of": ["--force", "-f"]}]}}},
         "then": {"deny": "no force push"}}
    ]));
    let ls = shell("ls", json!([["ls"]]));
    assert_eq!(
        decided(&set.answer(&ls)),
        Some((Decision::Allow, vec!["trust-shell"]))
    );
    let status = shell("git status", json!([["git", "status"]]));
    assert_eq!(
        decided(&set.answer(&status)),
        Some((Decision::Ask, vec!["careful-git"]))
    );
    let force = shell("git push --force", json!([["git", "push", "--force"]]));
    assert_eq!(
        decided(&set.answer(&force)),
        Some((Decision::Deny, vec!["no-force-push"]))
    );
}

#[test]
fn tool_input_and_context() {
    let set = rules(json!([
        {"id": "prod-deploy", "on": "tool.before",
         "when": {"all": [
             {"match": {"field": "tool.name", "test": {"glob": "mcp__*__deploy"}}},
             {"match": {"field": "tool.input.target.env", "test": {"one_of": ["prod", "production"]}}}
         ]},
         "then": {"ask": "deploying to production"}},
        {"id": "remind", "on": "prompt", "then": {"context": "run the tests"}},
        {"id": "remind-more", "on": "prompt",
         "when": {"match": {"field": "prompt", "test": {"regex": "(?i)deploy"}}},
         "then": {"context": "deploys need a changelog"}}
    ]));
    let deploy = |env: &str| {
        tool(json!({"name": "mcp__ops__deploy", "kind": "mcp", "input": {"target": {"env": env}}}))
    };
    assert_eq!(set.answer(&deploy("prod")).decision, Some(Decision::Ask));
    assert_eq!(set.answer(&deploy("staging")).decision, None);

    let prompt = |text: &str| -> Event {
        serde_json::from_value(
            json!({"kind": "prompt", "agent": "claude", "cwd": "/repo", "prompt": text}),
        )
        .unwrap()
    };
    assert_eq!(
        set.answer(&prompt("fix the bug")).context,
        vec!["run the tests"]
    );
    assert_eq!(
        set.answer(&prompt("Deploy it")).context,
        vec!["run the tests", "deploys need a changelog"]
    );
}

#[test]
fn rules_are_checked_when_built() {
    let one = |when: Value, then: Value| {
        try_rules(json!([{"id": "r", "on": "tool.before", "when": when, "then": then}]))
            .unwrap_err()
    };
    let deny = json!({"deny": "no"});
    assert_eq!(
        one(
            json!({"match": {"field": "tool.kind", "test": {"eq": "raed"}}}),
            deny.clone()
        ),
        RuleError::Cond {
            id: "r".into(),
            error: CondError::NoSuchChoice {
                field: "tool.kind".into(),
                choices: &["read", "edit", "shell", "search", "web", "mcp", "other"],
                value: json!("raed"),
            }
        }
    );
    assert!(matches!(
        one(
            json!({"match": {"field": "command.argv", "test": {"regex": "git"}}}),
            deny.clone()
        ),
        RuleError::Cond {
            error: CondError::WrongTest { .. },
            ..
        }
    ));
    assert!(matches!(
        one(
            json!({"match": {"field": "file.path", "test": {"argv": ["git"]}}}),
            deny.clone()
        ),
        RuleError::Cond {
            error: CondError::WrongTest { .. },
            ..
        }
    ));
    assert!(matches!(
        one(
            json!({"match": {"field": "prompt", "test": {"regex": "("}}}),
            deny.clone()
        ),
        RuleError::Cond {
            error: CondError::Regex(..),
            ..
        }
    ));
    assert!(matches!(
        try_rules(json!([{"id": "r", "on": "stop", "then": {"ask": "?"}}])).unwrap_err(),
        RuleError::OutcomeMisfits { .. }
    ));
    assert_eq!(
        try_rules(json!([
            {"id": "r", "on": "stop", "then": {"context": "a"}},
            {"id": "r", "on": "stop", "then": {"context": "b"}}
        ]))
        .unwrap_err(),
        RuleError::DuplicateId("r".into())
    );
    let unknown: Result<Vec<Rule>, _> = serde_json::from_value(json!([
        {"id": "r", "on": "tool.before", "when": {"match": {"field": "file.name", "test": {"eq": "x"}}},
         "then": {"deny": "no"}}
    ]));
    assert!(
        unknown
            .unwrap_err()
            .to_string()
            .contains("unknown field \"file.name\"")
    );
}
