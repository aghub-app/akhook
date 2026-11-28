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
        match name {
            "agent" | "cwd" | "session" | "turn" | "prompt" | "last_message" => {
                field(name, Type::Text)
            }
            "tool.name" => field("tool.name", Type::Text),
            "tool.kind" => field("tool.kind", choice(&ToolKind::ALL)),
            "tool.input" => field("tool.input", Type::Json),
            "file.path" => field("tool.files[].path", Type::Text),
            "file.action" => field("tool.files[].action", choice(&FileAction::ALL)),
            "file.added" => field("tool.files[].added", Type::Text),
            "command.text" => field("tool.command.text", Type::Text),
            "command.argv" => field("tool.command.argv[]", Type::Words),
            _ => {
                let rest = name.strip_prefix("tool.input.")?;
                if rest.split('.').any(str::is_empty) {
                    return None;
                }
                let path = rest
                    .split('.')
                    .fold(Path::parse("tool.input"), |path, key| path.key(key));
                Some(Field {
                    path,
                    ty: Type::Json,
                })
            }
        }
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
