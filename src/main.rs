mod agents;
mod approval;
mod config;
mod event;
mod init;
mod model;
mod plugins;
mod preset;
mod rules;
mod shell;

use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{Map, Value, json};

use crate::{
    agents::{Agent, AgentKind},
    config::{RuleAction, RuleEvent},
    event::Event,
    model::{Decision, RuleHit},
    plugins::{Plugin, run::Merged},
    rules::RuleSet,
};

#[derive(Parser)]
#[command(version, about = "Cross-agent hook rule engine")]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Extra config applied after the user and project configs; repeatable.
    /// Also read from AKHOOK_ADDITIONAL_CONFIG_PATH (a path list).
    #[arg(long = "add-config-path", global = true, value_name = "PATH")]
    add_config_path: Vec<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    Init {
        #[arg(long)]
        global: bool,
        #[arg(long, value_enum)]
        agent: Vec<AgentKind>,
    },
    Claude {
        #[command(subcommand)]
        command: AgentCommand,
    },
    Codex {
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// OpenCode: the plugin `init` installs calls these.
    #[command(name = "opencode")]
    OpenCode {
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// One-time approvals for `ask` rules on agents that cannot ask (Codex).
    Approval {
        #[command(subcommand)]
        command: ApprovalCommand,
    },
    /// The agent plugins the configs for this directory name.
    Plugins {
        #[command(subcommand)]
        command: PluginsCommand,
    },
}

#[derive(Subcommand)]
enum PluginsCommand {
    /// Fetch every plugin that is not cached yet, and list each plugin's
    /// hooks with the agents that run them.
    Sync,
}

#[derive(Subcommand)]
enum ApprovalCommand {
    /// Print a pending request as JSON.
    Show { id: String },
    /// Let the requested call through once, within ten minutes.
    Grant { id: String },
}

#[derive(Subcommand)]
enum AgentCommand {
    /// Handle one of the agent's hooks: reads its input on stdin and writes
    /// the answer on stdout.
    Hook {
        #[arg(value_enum)]
        event: Event,
    },
}

fn main() {
    if let Err(error) = run() {
        eprintln!("akhook: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let additional = config::additional_config_paths(cli.add_config_path);
    match cli.command {
        Command::Init { global, agent } => {
            init::run(global, agent, Path::new(".").canonicalize()?.as_path())
        }
        Command::Claude { command } => hook(AgentKind::Claude.adapter(), command, &additional),
        Command::Codex { command } => hook(AgentKind::Codex.adapter(), command, &additional),
        Command::OpenCode { command } => hook(AgentKind::OpenCode.adapter(), command, &additional),
        Command::Plugins {
            command: PluginsCommand::Sync,
        } => plugins_sync(&additional),
        Command::Approval {
            command: ApprovalCommand::Show { id },
        } => {
            println!("{}", serde_json::to_string_pretty(&approval::show(&id)?)?);
            Ok(())
        }
        Command::Approval {
            command: ApprovalCommand::Grant { id },
        } => approval::grant(&id),
    }
}

fn hook(agent: &dyn Agent, command: AgentCommand, additional: &[PathBuf]) -> Result<()> {
    let AgentCommand::Hook { event } = command;
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .context("reading hook input")?;
    let response = match event {
        Event::PreToolUse => pre_tool_use(agent, &input, additional),
        _ => lifecycle(agent, event, &input, additional),
    };
    if let Some(response) = response {
        println!("{}", serde_json::to_string(&response)?);
    }
    Ok(())
}

/// What a hook needs from the configs: the project root, the rules and the
/// plugins.
fn load(cwd: &Path, additional: &[PathBuf]) -> Result<(PathBuf, RuleSet, Vec<Plugin>)> {
    let mut config = config::load(cwd, additional)?;
    let plugins = plugins::load(&std::mem::take(&mut config.plugins))?;
    let root = config.root.clone();
    Ok((root, RuleSet::new(config)?, plugins))
}

/// Every hook but PreToolUse: plugins' hooks, and on UserPromptSubmit and
/// Stop the lifecycle rules. These never hold up the agent when akhook
/// fails: the error is reported on stderr and the hook answers nothing.
fn lifecycle(
    agent: &dyn Agent,
    event: Event,
    input: &str,
    additional: &[PathBuf],
) -> Option<Value> {
    let result = (|| {
        let value = agent.event(input, event)?;
        let (root, rules, plugins) = load(&agents::cwd(&value)?, additional)?;
        let rule_event = match event {
            Event::UserPromptSubmit => Some(RuleEvent::PromptSubmit),
            Event::Stop => Some(RuleEvent::Stop),
            _ => None,
        };
        let contexts = match rule_event {
            Some(rule_event) => rules.lifecycle(rule_event, &agents::lifecycle_event(&value)?),
            None => Vec::new(),
        };
        let merged = plugins::run::run(&plugins, agent, event, &value, &root);
        report_conflicts(&merged);
        let mut output = Map::new();
        if event == Event::UserPromptSubmit && !contexts.is_empty() {
            output.insert(
                "hookSpecificOutput".into(),
                json!({"hookEventName": event.name(), "additionalContext": contexts.join("\n\n")}),
            );
        }
        merge_after(&mut output, merged.output);
        Ok::<_, anyhow::Error>((value, output))
    })();
    match result {
        Ok((value, output)) => agent.encode(event, &value, output),
        Err(error) => {
            eprintln!("akhook: {error:#}");
            None
        }
    }
}

/// Adds the plugins' output after the rules' (whose only field is the
/// context).
fn merge_after(output: &mut Map<String, Value>, plugins: Map<String, Value>) {
    for (key, value) in plugins {
        match (output.get_mut(&key), value) {
            (Some(Value::Object(ours)), Value::Object(theirs)) => {
                for (key, value) in theirs {
                    match (ours.get(&key).and_then(Value::as_str), value.as_str()) {
                        (Some(a), Some(b)) if key == "additionalContext" => {
                            let joined = format!("{a}\n\n{b}");
                            ours.insert(key, joined.into());
                        }
                        _ => {
                            ours.insert(key, value);
                        }
                    }
                }
            }
            (_, value) => {
                output.insert(key, value);
            }
        }
    }
}

fn report_conflicts(merged: &Merged) {
    if !merged.conflicts.is_empty() {
        eprintln!(
            "akhook: plugin hooks gave different {}; the first plugin's answer is used",
            merged.conflicts.join(", ")
        );
    }
}

/// A tool call: the rules and the plugins' PreToolUse hooks decide
/// together. A denial from either denies; otherwise an ask asks (or, on
/// agents that cannot ask, needs a one-time approval). akhook denies a call
/// it cannot check.
fn pre_tool_use(agent: &dyn Agent, input: &str, additional: &[PathBuf]) -> Option<Value> {
    let mut value = Value::Null;
    let result = (|| {
        value = agent.event(input, Event::PreToolUse)?;
        let (root, rules, plugins) = load(&agents::cwd(&value)?, additional)?;
        let Some(attempt) = agent.decode(&value)? else {
            return Ok(Map::new());
        };
        let mut hits = rules.hits(&attempt)?;
        let merged = plugins::run::run(&plugins, agent, Event::PreToolUse, &value, &root);
        let mut output = merged.output;
        let mut allowed = Vec::new();
        let mut deferred = Vec::new();
        for permission in merged.permissions {
            let id = format!("plugin:{}", permission.plugin);
            let message = permission
                .reason
                .clone()
                .unwrap_or_else(|| format!("{} by the plugin's hook", permission.decision));
            let action = match permission.decision.as_str() {
                "deny" => RuleAction::Deny,
                "ask" => RuleAction::Ask,
                // Claude Code's defer, which ranks between deny and ask,
                // is an ask where the agent cannot defer.
                "defer" if agent.can_ask() => {
                    deferred.push(message);
                    continue;
                }
                "defer" => RuleAction::Ask,
                "allow" => {
                    allowed.extend(permission.reason);
                    continue;
                }
                other => {
                    eprintln!(
                        "akhook: plugin {}: unknown permissionDecision {other}",
                        permission.plugin
                    );
                    continue;
                }
            };
            hits.push(RuleHit {
                id,
                message,
                action,
            });
        }
        if merged.conflicts.iter().any(|key| key == "updatedInput") {
            hits.push(RuleHit {
                id: "plugins".into(),
                message: "plugin hooks rewrote the call's input differently".into(),
                action: RuleAction::Deny,
            });
        }
        report_conflicts(&Merged {
            conflicts: merged
                .conflicts
                .into_iter()
                .filter(|key| key != "updatedInput")
                .collect(),
            ..Merged::default()
        });
        let response = match Decision::from_hits(hits) {
            Decision::Allow => None,
            Decision::Deny(hits) => Some(agents::decision("deny", &agents::reason(&hits))),
            Decision::Ask(_) if !deferred.is_empty() => {
                Some(agents::decision("defer", &deferred.join("\n\n")))
            }
            Decision::Ask(hits) if agent.can_ask() => {
                Some(agents::decision("ask", &agents::reason(&hits)))
            }
            Decision::Ask(hits) => {
                let reason = agents::reason(&hits);
                match approval::check(&attempt, &hits, rules.ask_instruction.as_deref())? {
                    approval::Outcome::Granted => None,
                    approval::Outcome::Requested(instruction) => Some(agents::decision(
                        "deny",
                        &format!("{reason}\n\n{instruction}"),
                    )),
                }
            }
        };
        if let Some(response) = response {
            return Ok(response);
        }
        if !deferred.is_empty() {
            return Ok(agents::decision("defer", &deferred.join("\n\n")));
        }
        if !allowed.is_empty()
            || output
                .get("hookSpecificOutput")
                .and_then(|specific| specific.get("updatedInput"))
                .is_some()
        {
            let specific = output
                .entry("hookSpecificOutput")
                .or_insert_with(|| json!({"hookEventName": "PreToolUse"}));
            specific["permissionDecision"] = "allow".into();
            if !allowed.is_empty() {
                specific["permissionDecisionReason"] = allowed.join("\n\n").into();
            }
        }
        Ok::<_, anyhow::Error>(output)
    })();
    let output = result.unwrap_or_else(|error| {
        eprintln!("akhook: {error:#}");
        agents::decision(
            "deny",
            &format!("akhook could not check this tool call: {error:#}"),
        )
    });
    agent.encode(Event::PreToolUse, &value, output)
}

fn plugins_sync(additional: &[PathBuf]) -> Result<()> {
    let cwd = Path::new(".").canonicalize()?;
    let config = config::load(&cwd, additional)?;
    let plugins = plugins::load(&config.plugins)?;
    if plugins.is_empty() {
        println!("no plugins configured");
    }
    let kinds = [AgentKind::Claude, AgentKind::Codex, AgentKind::OpenCode];
    for plugin in plugins {
        println!(
            "{} {}\n  {}",
            plugin.name,
            plugin.source,
            plugin.root.display()
        );
        for (name, group) in &plugin.hooks {
            let matcher = group
                .matcher
                .as_deref()
                .filter(|m| !m.is_empty())
                .unwrap_or("*");
            let runs = match Event::from_name(name) {
                Some(event) => {
                    let (yes, no): (Vec<_>, Vec<_>) = kinds
                        .iter()
                        .map(|kind| kind.adapter())
                        .partition(|agent| agent.events().contains(&event));
                    let names = |agents: Vec<&dyn Agent>| {
                        agents
                            .iter()
                            .map(|a| a.name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    if no.is_empty() {
                        format!("runs on {}", names(yes))
                    } else {
                        format!("runs on {}; unsupported on {}", names(yes), names(no))
                    }
                }
                None => "unsupported: akhook does not handle this event".into(),
            };
            for handler in &group.hooks {
                let what = match handler.kind.as_str() {
                    "command" => handler.command.clone().unwrap_or_default(),
                    other => format!("{other} hook (unsupported)"),
                };
                println!("  {name} [{matcher}] {what}\n    {runs}");
            }
        }
    }
    Ok(())
}
