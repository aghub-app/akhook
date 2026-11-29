//! The agents akhook answers, by the names the command takes.

use akhook_agent::Agent;
use akhook_claude_code::ClaudeCode;
use akhook_codex::Codex;
use akhook_opencode::OpenCode;

pub fn agent(name: &str) -> Result<Box<dyn Agent>, String> {
    Ok(match name {
        "claude-code" => Box::new(ClaudeCode),
        "codex" => Box::new(Codex),
        "opencode" => Box::new(OpenCode),
        other => {
            return Err(format!(
                "akhook answers no agent {other:?} (claude-code, codex, opencode)"
            ));
        }
    })
}
