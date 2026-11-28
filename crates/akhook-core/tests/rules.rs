use akhook_core::{Rule, RuleSet};
use akhook_schema::{Answer, Decision, Event};
use serde_json::{Value, json};

fn rules(rules: Value) -> RuleSet {
    try_rules(rules).unwrap()
}

fn try_rules(rules: Value) -> Result<RuleSet, garde::Report> {
    let rules: Vec<Rule> = serde_json::from_value(rules).unwrap();
    RuleSet::new(rules, &akhook_std::matchers())
}

fn tool(tool: Value) -> Event {
    serde_json::from_value(json!({
        "on": "tool.before", "agent": "codex", "cwd": "/repo", "tool": tool
    }))
    .unwrap()
}

fn shell(text: &str) -> Event {
    tool(json!({
        "name": "Bash", "kind": "shell",
        "input": {"command": text},
        "command": text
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
        "when": {"match": {"field": "command",
                           "test": {"argv": ["git", "push", {"one_of": ["--force", "-f"]}]}}},
        "then": {"deny": "check the remote branch first"}
    }])
}

#[test]
fn argv_matches_each_simple_command() {
    let set = rules(force_push());
    let hit = shell("cargo test && git push -f origin main");
    let answer = set.answer(&hit);
    assert_eq!(
        decided(&answer),
        Some((Decision::Deny, vec!["no-force-push"]))
    );
    assert_eq!(
        answer.hits[0].reason.as_deref(),
        Some("check the remote branch first")
    );

    let miss = shell("git push origin main");
    assert_eq!(set.answer(&miss).decision, None);
    // Words of different commands never combine into one.
    let split = shell("git push; echo -f");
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
        {"path": "src/lib.rs", "action": "write", "added": "let x = y?;"},
        {"path": "notes.md", "action": "write", "added": "call .unwrap() here"}
    ]));
    assert_eq!(set.answer(&crossed).decision, None);

    let generated = edit(json!([
        {"path": "src/generated/api.rs", "action": "write", "added": "x.unwrap()"}
    ]));
    assert_eq!(set.answer(&generated).decision, None);

    let bad = edit(json!([
        {"path": "README.md", "action": "write", "added": "x.unwrap()"},
        {"path": "src/main.rs", "action": "write", "added": "x.unwrap()"}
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
    assert_eq!(set.answer(&shell("ls")).decision, None);
    let outside = edit(json!([
        {"path": "src/a.rs", "action": "write"},
        {"path": "build.rs", "action": "write"}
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
         "when": {"match": {"field": "command", "test": {"argv": ["git"]}}},
         "then": {"ask": "git changes history"}},
        {"id": "no-force-push", "on": "tool.before",
         "when": {"match": {"field": "command",
                            "test": {"argv": ["git", "push", {"one_of": ["--force", "-f"]}]}}},
         "then": {"deny": "no force push"}}
    ]));
    let ls = shell("ls");
    assert_eq!(
        decided(&set.answer(&ls)),
        Some((Decision::Allow, vec!["trust-shell"]))
    );
    let status = shell("git status");
    assert_eq!(
        decided(&set.answer(&status)),
        Some((Decision::Ask, vec!["careful-git"]))
    );
    let force = shell("git push --force");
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
        {"id": "remind", "on": "turn.before", "then": {"context": "run the tests"}},
        {"id": "remind-more", "on": "turn.before",
         "when": {"match": {"field": "turn.prompt", "test": {"regex": "(?i)deploy"}}},
         "then": {"context": "deploys need a changelog"}}
    ]));
    let deploy = |env: &str| {
        tool(json!({"name": "mcp__ops__deploy", "kind": "mcp", "input": {"target": {"env": env}}}))
    };
    assert_eq!(set.answer(&deploy("prod")).decision, Some(Decision::Ask));
    assert_eq!(set.answer(&deploy("staging")).decision, None);

    let prompt = |text: &str| -> Event {
        serde_json::from_value(
            json!({"on": "turn.before", "agent": "claude", "cwd": "/repo", "turn": {"prompt": text}}),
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

/// Every problem of a rule set, as "where: what", one per line.
fn problems(rules: Value) -> Vec<String> {
    let report = try_rules(rules).unwrap_err();
    report
        .iter()
        .map(|(path, error)| format!("{path}: {error}"))
        .collect()
}

#[test]
fn every_problem_is_reported_by_where_it_is() {
    let when = |field: &str, test: Value| json!({"match": {"field": field, "test": test}});
    let mut found = problems(json!([
        {"id": " ", "on": "turn.after", "then": {"ask": "?"}},
        {"id": "r", "on": "tool.before", "when": when("file.name", json!({"eq": "x"})),
         "then": {"deny": ""}},
        {"id": "r", "on": "tool.before", "when": when("tool.kind", json!({"eq": "raed"})),
         "then": "allow"},
        {"id": "s", "on": "tool.before", "when": when("turn.continued", json!({"regex": "git"})),
         "then": "allow"},
        {"id": "t", "on": "tool.before", "when": when("tool.kind", json!({"argv": ["git"]})),
         "then": "allow"},
        {"id": "u", "on": "turn.before", "when": when("turn.prompt", json!({"regex": "("})),
         "then": {"context": "x"}}
    ]));
    found.sort();
    let regex_error = found
        .iter()
        .find(|p| p.starts_with("rules[5]"))
        .unwrap()
        .clone();
    assert!(
        regex_error.starts_with("rules[5].when: regex on turn.prompt: invalid regex \"(\""),
        "{regex_error}"
    );
    found.retain(|p| !p.starts_with("rules[5]"));
    assert_eq!(
        found,
        [
            "rules: two rules are called \"r\"",
            "rules[0].id: must not be blank",
            "rules[0].then: ask means nothing on \"turn.after\"",
            "rules[1].then: must not be blank",
            "rules[1].when: unknown field \"file.name\"",
            "rules[2].when: eq on tool.kind: \"raed\" is not one of [\"read\", \"edit\", \"shell\", \"search\", \"web\", \"mcp\", \"other\"]",
            "rules[3].when: regex does not apply to turn.continued, which holds a boolean",
            "rules[4].when: argv does not apply to tool.kind, which holds one of [\"read\", \"edit\", \"shell\", \"search\", \"web\", \"mcp\", \"other\"]",
        ]
    );
}

#[test]
fn rules_read_what_a_call_did_and_where() {
    let set = rules(json!([
        {"id": "flaky-tests", "on": "tool.after",
         "when": {"match": {"field": "tool.error", "test": {"regex": "timed out"}}},
         "then": {"context": "the test suite is flaky; rerun once before digging in"}},
        {"id": "no-secrets-out", "on": "tool.after",
         "when": {"match": {"field": "tool.output.stdout", "test": {"regex": "AKIA[0-9A-Z]{16}"}}},
         "then": {"deny": "the output has an AWS key"}},
        {"id": "reviewer-reads-only", "on": "tool.before",
         "when": {"all": [
             {"match": {"field": "scope.subagent.type", "test": {"eq": "reviewer"}}},
             {"match": {"field": "tool.kind", "test": {"eq": "edit"}}}
         ]},
         "then": {"deny": "the reviewer reads, it does not edit"}}
    ]));
    let after = |tool: Value| -> Event {
        serde_json::from_value(
            json!({"on": "tool.after", "agent": "pi", "cwd": "/repo", "tool": tool}),
        )
        .unwrap()
    };
    let failed = after(json!({"name": "bash", "kind": "shell", "error": "cargo test timed out"}));
    assert_eq!(set.answer(&failed).context.len(), 1);
    let leaked = after(json!({"name": "bash", "kind": "shell",
                              "output": {"stdout": "key=AKIAABCDEFGHIJKLMNOP"}}));
    assert_eq!(set.answer(&leaked).decision, Some(Decision::Deny));

    let edit_in = |subagent: Value| -> Event {
        serde_json::from_value(json!({
            "on": "tool.before", "agent": "claude-code", "cwd": "/repo",
            "scope": {"session": "s", "subagent": subagent},
            "tool": {"name": "Edit", "kind": "edit"}
        }))
        .unwrap()
    };
    assert_eq!(
        set.answer(&edit_in(json!({"id": "a1", "type": "reviewer"})))
            .decision,
        Some(Decision::Deny)
    );
    assert_eq!(
        set.answer(&edit_in(json!({"id": "a2", "type": "coder"})))
            .decision,
        None
    );
}

#[test]
fn a_turn_is_kept_going_once() {
    let set = rules(json!([{
        "id": "tests-first", "on": "turn.after",
        "when": {"match": {"field": "turn.continued", "test": {"eq": false}}},
        "then": {"deny": "run the tests before you stop"}
    }]));
    let stop = |continued: bool| -> Event {
        serde_json::from_value(json!({
            "on": "turn.after", "agent": "codex", "cwd": "/repo",
            "turn": {"message": "done", "continued": continued}
        }))
        .unwrap()
    };
    assert_eq!(set.answer(&stop(false)).decision, Some(Decision::Deny));
    assert_eq!(set.answer(&stop(true)).decision, None);

    assert_eq!(
        problems(json!([{
            "id": "r", "on": "turn.after",
            "when": {"match": {"field": "turn.continued", "test": {"eq": "yes"}}},
            "then": {"deny": "no"}
        }])),
        ["rules[0].when: eq on turn.continued: \"yes\" is not a boolean"]
    );
}

#[test]
fn only_a_function_runs_in_the_background() {
    assert_eq!(
        problems(json!([{
            "id": "r", "on": "tool.after", "background": true, "then": {"context": "x"}
        }])),
        ["rules[0].background: only a function runs in the background"]
    );
    let ok: Vec<Rule> = serde_json::from_value(json!([
        {"id": "r", "on": "tool.after", "background": true, "then": "js"}
    ]))
    .unwrap();
    assert!(RuleSet::new(ok, &akhook_std::matchers()).is_ok());
}
