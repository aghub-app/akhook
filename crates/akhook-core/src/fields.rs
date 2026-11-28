use akhook_cond::{Field, Fields, Path, Type};
use akhook_schema::{FileAction, ToolKind};
use serde::Serialize;
use serde_json::Value;

/// The fields of an event that conditions read, by the names rules use.
pub struct EventFields;

impl Fields for EventFields {
    fn field(&self, name: &str) -> Option<Field> {
        let field = |path: &str, ty: Type| {
            Some(Field {
                path: Path::parse(path),
                ty,
            })
        };
        let json = |root: &str, rest: &str| {
            if rest.split('.').any(str::is_empty) {
                return None;
            }
            let path = rest
                .split('.')
                .fold(Path::parse(root), |path, key| path.key(key));
            Some(Field {
                path,
                ty: Type::Any,
            })
        };
        match name {
            "agent" | "cwd" | "scope.session" | "scope.turn" | "scope.subagent.id" => {
                field(name, Type::String)
            }
            "scope.subagent.type" => field("scope.subagent.type", Type::String),
            "tool.id" | "tool.name" | "tool.error" => field(name, Type::String),
            "tool.kind" => field("tool.kind", choice(&ToolKind::ALL)),
            "tool.input" | "tool.output" => field(name, Type::Any),
            "file.path" => field("tool.files[].path", Type::String),
            "file.action" => field("tool.files[].action", choice(&FileAction::ALL)),
            "file.added" => field("tool.files[].added", Type::String),
            "command" => field("tool.command", Type::String),
            "turn.prompt" | "turn.message" => field(name, Type::String),
            "turn.continued" => field("turn.continued", Type::Bool),
            _ => {
                if let Some(rest) = name.strip_prefix("tool.input.") {
                    json("tool.input", rest)
                } else if let Some(rest) = name.strip_prefix("tool.output.") {
                    json("tool.output", rest)
                } else {
                    None
                }
            }
        }
    }
}

/// What an element of an array the event's fields go through is called,
/// in a rule's matches.
pub fn element(path: &[String]) -> &str {
    match path {
        [tool, files] if tool == "tool" && files == "files" => "file",
        _ => path.last().map_or("", String::as_str),
    }
}

/// An enum's values as rules write them.
fn choice<T: Serialize>(all: &[T]) -> Type {
    Type::Choice(
        all.iter()
            .map(|value| match serde_json::to_value(value) {
                Ok(Value::String(name)) => name,
                _ => unreachable!("unit variants serialize as strings"),
            })
            .collect(),
    )
}
