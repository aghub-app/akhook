//! What a hook's input says beyond what every hook's does.

use akhook_agent::{Cx, Tools};
use akhook_schema::Event;
use serde_json::{Map, Value};

pub trait Read: Sync {
    fn read(
        &self,
        input: &Map<String, Value>,
        tools: &Tools,
        event: &mut Event,
    ) -> Result<(), String>;
}

/// Nothing more.
pub struct Nothing;

impl Read for Nothing {
    fn read(&self, _: &Map<String, Value>, _: &Tools, _: &mut Event) -> Result<(), String> {
        Ok(())
    }
}

/// `tool_name` and `tool_input`.
pub struct ToolCall;

impl Read for ToolCall {
    fn read(
        &self,
        input: &Map<String, Value>,
        tools: &Tools,
        event: &mut Event,
    ) -> Result<(), String> {
        let name = text(input, "tool_name").ok_or("no tool_name")?;
        let args = input.get("tool_input").cloned().unwrap_or(Value::Null);
        let cx = Cx { cwd: &event.cwd };
        let tool = tools
            .tool(name, args, &cx)
            .map_err(|e| format!("{name}: {e}"))?;
        event.tool = Some(tool);
        Ok(())
    }
}

/// `prompt`.
pub struct Prompt;

impl Read for Prompt {
    fn read(&self, input: &Map<String, Value>, _: &Tools, event: &mut Event) -> Result<(), String> {
        event.prompt = Some(text(input, "prompt").ok_or("no prompt")?.to_owned());
        Ok(())
    }
}

/// `last_assistant_message`, when there is one.
pub struct LastMessage;

impl Read for LastMessage {
    fn read(&self, input: &Map<String, Value>, _: &Tools, event: &mut Event) -> Result<(), String> {
        event.last_message = text(input, "last_assistant_message").map(str::to_owned);
        Ok(())
    }
}

pub fn text<'a>(input: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}
