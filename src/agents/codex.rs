use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

use super::{Agent, attempt, cwd, field, resolve, settings_path, tool_call};
use crate::{
    event::Event,
    model::{Candidate, FileAction, ToolAttempt},
};

pub struct Codex;

impl Agent for Codex {
    fn name(&self) -> &'static str {
        "codex"
    }

    fn settings_file(&self, global: bool, root: &Path) -> Result<PathBuf> {
        settings_path(global, root, ".codex", "hooks.json")
    }

    fn events(&self) -> &'static [Event] {
        &[
            Event::PreToolUse,
            Event::PostToolUse,
            Event::PermissionRequest,
            Event::UserPromptSubmit,
            Event::Stop,
            Event::SubagentStart,
            Event::SubagentStop,
            Event::SessionStart,
            Event::SessionEnd,
            Event::PreCompact,
            Event::PostCompact,
        ]
    }

    fn decode(&self, value: &Value) -> Result<Option<ToolAttempt>> {
        decode(value).map(Some)
    }

    // Codex parses `ask` but runs the tool anyway, so asks go through
    // one-time approvals instead.
    fn can_ask(&self) -> bool {
        false
    }

    /// Codex reports file edits as apply_patch and lets matchers name them
    /// Edit or Write.
    fn tool_aliases(&self, tool: &str) -> &'static [&'static str] {
        match tool {
            "apply_patch" => &["Edit", "Write"],
            _ => &[],
        }
    }

    fn regex_matchers(&self) -> bool {
        true
    }

    fn default_timeout(&self, event: Event) -> Duration {
        match event {
            Event::SessionEnd => Duration::from_secs(1),
            _ => Duration::from_secs(600),
        }
    }

    /// Codex allows SessionEnd hooks three seconds at most.
    fn registration_timeout(&self, event: Event) -> u64 {
        match event {
            Event::SessionEnd => 3,
            _ => 600,
        }
    }

    /// Codex marks a hook failed when its output has a field the event does
    /// not take, so those are dropped here, and reported.
    fn encode(
        &self,
        event: Event,
        _input: &Value,
        mut output: Map<String, Value>,
    ) -> Option<Value> {
        const COMMON: &[&str] = &["continue", "stopReason", "systemMessage", "suppressOutput"];
        let (top, specific): (&[&str], &[&str]) = match event {
            Event::PreToolUse => (
                &[],
                &[
                    "permissionDecision",
                    "permissionDecisionReason",
                    "additionalContext",
                    "updatedInput",
                ],
            ),
            Event::PermissionRequest => (&[], &["decision"]),
            Event::PostToolUse => (
                &["decision", "reason", "continue", "stopReason"],
                &["additionalContext"],
            ),
            Event::UserPromptSubmit => (&["decision", "reason"], &["additionalContext"]),
            Event::Stop | Event::SubagentStop => (&["decision", "reason"], &[]),
            Event::SessionStart => (&[], &["additionalContext"]),
            Event::SubagentStart => (&["systemMessage"], &["additionalContext"]),
            _ => (&[], &[]),
        };
        let common = !matches!(
            event,
            Event::PreToolUse
                | Event::PermissionRequest
                | Event::PostToolUse
                | Event::SubagentStart
        );
        let mut dropped = Vec::new();
        output.retain(|key, _| {
            let keep = key == "hookSpecificOutput"
                || top.contains(&key.as_str())
                || (common && COMMON.contains(&key.as_str()));
            if !keep {
                dropped.push(key.clone());
            }
            keep
        });
        if let Some(Value::Object(inner)) = output.get_mut("hookSpecificOutput") {
            inner.retain(|key, _| {
                let keep = key == "hookEventName" || specific.contains(&key.as_str());
                if !keep {
                    dropped.push(format!("hookSpecificOutput.{key}"));
                }
                keep
            });
            if inner.len() == 1 {
                output.remove("hookSpecificOutput");
            }
        }
        if !dropped.is_empty() {
            eprintln!(
                "akhook: Codex does not take {} on {}; dropped",
                dropped.join(", "),
                event.name()
            );
        }
        (!output.is_empty()).then_some(Value::Object(output))
    }
}

/// Candidates of a tool call with Codex's tools: Bash and apply_patch.
pub fn decode(value: &Value) -> Result<ToolAttempt> {
    let tool = field(value, "tool_name")?;
    let cwd = cwd(value)?;
    let call = tool_call(value)?;
    if !matches!(tool, "Bash" | "apply_patch") {
        return Ok(attempt(value, cwd, vec![call]));
    }
    let payload = value.get("tool_input").context("missing tool_input")?;
    let mut candidates = match tool {
        "Bash" => vec![Candidate::ShellExec {
            command: field(payload, "command")?.into(),
        }],
        "apply_patch" => parse_patch(field(payload, "command")?, &cwd)?,
        _ => unreachable!(),
    };
    candidates.push(call);
    Ok(attempt(value, cwd, candidates))
}

fn parse_patch(command: &str, cwd: &Path) -> Result<Vec<Candidate>> {
    let mut lines = command
        .lines()
        .skip_while(|line| *line != "*** Begin Patch");
    if lines.next().is_none() {
        bail!("apply_patch has no Begin Patch marker");
    }
    let mut candidates = Vec::new();
    let mut current: Option<PendingPatch> = None;
    let mut ended = false;
    for line in lines {
        if line == "*** End Patch" {
            ended = true;
            break;
        }
        let header = if let Some(path) = line.strip_prefix("*** Add File: ") {
            Some((path, FileAction::Create))
        } else if let Some(path) = line.strip_prefix("*** Update File: ") {
            Some((path, FileAction::Modify))
        } else {
            line.strip_prefix("*** Delete File: ")
                .map(|path| (path, FileAction::Delete))
        };
        if let Some((path, action)) = header {
            if let Some(previous) = current.take() {
                previous.finish(&mut candidates);
            }
            if path.trim().is_empty() {
                bail!("apply_patch has empty file path");
            }
            current = Some(PendingPatch {
                path: resolve(cwd, path),
                action,
                is_add: action == FileAction::Create,
                added: Vec::new(),
                emitted: false,
            });
            continue;
        }
        let Some(pending) = &mut current else {
            bail!("apply_patch content before file header");
        };
        if let Some(destination) = line.strip_prefix("*** Move to: ") {
            if pending.action != FileAction::Modify
                || pending.emitted
                || !pending.added.is_empty()
                || destination.trim().is_empty()
            {
                bail!("invalid Move to header");
            }
            candidates.push(Candidate::FileChange {
                path: pending.path.clone(),
                action: FileAction::Delete,
                added_text: None,
            });
            pending.path = resolve(cwd, destination);
            pending.action = FileAction::Create;
        } else if let Some(text) = line.strip_prefix('+') {
            if pending.action == FileAction::Delete {
                bail!("delete patch has added lines");
            }
            pending.added.push(text.to_owned());
        } else if line.starts_with("@@")
            || line == "*** End of File"
            || line.starts_with(' ')
            || line.starts_with('-')
        {
            if pending.is_add || pending.action == FileAction::Delete {
                bail!("add patch has non-added lines");
            }
            pending.flush_added(&mut candidates);
        } else {
            bail!("unrecognized apply_patch line: {line}");
        }
    }
    if !ended {
        bail!("apply_patch has no End Patch marker");
    }
    if let Some(previous) = current {
        previous.finish(&mut candidates);
    }
    if candidates.is_empty() {
        bail!("apply_patch has no file changes");
    }
    Ok(candidates)
}

struct PendingPatch {
    path: PathBuf,
    action: FileAction,
    is_add: bool,
    added: Vec<String>,
    emitted: bool,
}

impl PendingPatch {
    fn flush_added(&mut self, candidates: &mut Vec<Candidate>) {
        if !self.added.is_empty() {
            candidates.push(Candidate::FileChange {
                path: self.path.clone(),
                action: self.action,
                added_text: Some(self.added.join("\n")),
            });
            self.added.clear();
            self.emitted = true;
        }
    }

    fn finish(mut self, candidates: &mut Vec<Candidate>) {
        self.flush_added(candidates);
        if !self.emitted {
            candidates.push(Candidate::FileChange {
                path: self.path,
                action: self.action,
                added_text: (self.action != FileAction::Delete).then(String::new),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_covers_each_file_and_rejects_malformed_input() {
        let cwd = Path::new("/tmp/project");
        let patch = "*** Begin Patch\n*** Add File: src/new.rs\n+Box::leak(x)\n*** Update File: src/old.rs\n@@\n-old\n+new\n*** Delete File: src/gone.rs\n*** End Patch";
        let items = parse_patch(patch, cwd).unwrap();
        assert_eq!(items.len(), 3);
        assert!(
            matches!(&items[0], Candidate::FileChange { action: FileAction::Create, added_text: Some(s), .. } if s == "Box::leak(x)")
        );
        assert!(matches!(
            &items[2],
            Candidate::FileChange {
                action: FileAction::Delete,
                added_text: None,
                ..
            }
        ));
        assert!(
            parse_patch(
                "*** Begin Patch\n*** Add File: x\nplain\n*** End Patch",
                cwd
            )
            .is_err()
        );
        let separated = parse_patch(
            "*** Begin Patch\n*** Update File: src/lib.rs\n@@\n+Box::\n context\n@@\n+leak(x)\n*** End Patch",
            cwd,
        )
        .unwrap();
        assert_eq!(separated.len(), 2);
        assert!(
            matches!(&separated[0], Candidate::FileChange { added_text: Some(s), .. } if s == "Box::")
        );
        assert!(
            matches!(&separated[1], Candidate::FileChange { added_text: Some(s), .. } if s == "leak(x)")
        );
    }
}
