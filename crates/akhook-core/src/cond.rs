//! Conditions: the `when` of a rule, as data. A condition tree is what a
//! rule's `when` builder returns; it is compiled once and then matched
//! against events.

use std::{fmt, str::FromStr};

use globset::{GlobBuilder, GlobMatcher};
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::event::{Event, File, FileAction, ToolKind};

/// A condition tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Cond {
    /// Every condition holds; true when empty.
    All(Vec<Cond>),
    /// Some condition holds; false when empty.
    Any(Vec<Cond>),
    Not(Box<Cond>),
    /// A field passes a test. A field the event does not have passes none.
    Match {
        field: Field,
        test: Test,
    },
}

/// A test on one field's value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Test {
    /// Equal to the value.
    Eq(Value),
    /// Equal to one of the values.
    OneOf(Vec<Value>),
    /// A glob: `*` stays within a path segment, `**` crosses them.
    Glob(String),
    /// A regular expression, found anywhere in the text.
    Regex(String),
    /// A simple command that starts with these words.
    Argv(Vec<Word>),
}

/// One word of an `argv` test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Word {
    /// Exactly this word.
    Is(String),
    /// Any of these words.
    OneOf { one_of: Vec<String> },
}

impl Word {
    fn matches(&self, word: &str) -> bool {
        match self {
            Self::Is(expected) => expected == word,
            Self::OneOf { one_of } => one_of.iter().any(|choice| choice == word),
        }
    }
}

/// A field of an event, by its dotted path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    Agent,
    Cwd,
    Session,
    Turn,
    Prompt,
    LastMessage,
    ToolName,
    ToolKind,
    /// `tool.input`, or a path into it: `tool.input.to`.
    ToolInput(Vec<String>),
    FilePath,
    FileAction,
    FileAdded,
    CommandText,
    /// The words of one simple command.
    CommandArgv,
}

/// What a field holds, which decides the tests it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Text,
    /// Text with a fixed set of values.
    Choice(&'static [&'static str]),
    Json,
    Words,
}

const TOOL_KINDS: &[&str] = &["read", "edit", "shell", "search", "web", "mcp", "other"];
const FILE_ACTIONS: &[&str] = &["create", "modify", "delete"];

impl Field {
    fn ty(&self) -> Type {
        match self {
            Self::ToolKind => Type::Choice(TOOL_KINDS),
            Self::FileAction => Type::Choice(FILE_ACTIONS),
            Self::ToolInput(_) => Type::Json,
            Self::CommandArgv => Type::Words,
            _ => Type::Text,
        }
    }

    fn of_file(&self) -> bool {
        matches!(self, Self::FilePath | Self::FileAction | Self::FileAdded)
    }
}

impl FromStr for Field {
    type Err = CondError;

    fn from_str(path: &str) -> Result<Self, CondError> {
        Ok(match path {
            "agent" => Self::Agent,
            "cwd" => Self::Cwd,
            "session" => Self::Session,
            "turn" => Self::Turn,
            "prompt" => Self::Prompt,
            "last_message" => Self::LastMessage,
            "tool.name" => Self::ToolName,
            "tool.kind" => Self::ToolKind,
            "tool.input" => Self::ToolInput(Vec::new()),
            "file.path" => Self::FilePath,
            "file.action" => Self::FileAction,
            "file.added" => Self::FileAdded,
            "command.text" => Self::CommandText,
            "command.argv" => Self::CommandArgv,
            _ => match path.strip_prefix("tool.input.") {
                Some(rest) if rest.split('.').all(|part| !part.is_empty()) => {
                    Self::ToolInput(rest.split('.').map(str::to_owned).collect())
                }
                _ => return Err(CondError::UnknownField(path.to_owned())),
            },
        })
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Agent => "agent",
            Self::Cwd => "cwd",
            Self::Session => "session",
            Self::Turn => "turn",
            Self::Prompt => "prompt",
            Self::LastMessage => "last_message",
            Self::ToolName => "tool.name",
            Self::ToolKind => "tool.kind",
            Self::ToolInput(path) if path.is_empty() => "tool.input",
            Self::ToolInput(path) => return write!(f, "tool.input.{}", path.join(".")),
            Self::FilePath => "file.path",
            Self::FileAction => "file.action",
            Self::FileAdded => "file.added",
            Self::CommandText => "command.text",
            Self::CommandArgv => "command.argv",
        };
        f.write_str(name)
    }
}

impl Serialize for Field {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = String::deserialize(deserializer)?;
        path.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CondError {
    #[error("unknown field {0:?}")]
    UnknownField(String),
    #[error("{field} does not take {test}")]
    WrongTest { field: String, test: &'static str },
    #[error("{field} is one of {choices:?}, never {value}")]
    NoSuchChoice {
        field: String,
        choices: &'static [&'static str],
        value: Value,
    },
    #[error("invalid glob {0:?}: {1}")]
    Glob(String, String),
    #[error("invalid regex {0:?}: {1}")]
    Regex(String, String),
    #[error("argv needs at least one word")]
    EmptyArgv,
}

/// A condition tree ready to match.
#[derive(Debug, Clone)]
pub(crate) struct Compiled {
    node: Node,
    /// The tree reads a file's fields: it is matched once per file.
    per_file: bool,
    /// The tree reads a simple command's words: once per simple command.
    per_command: bool,
}

#[derive(Debug, Clone)]
enum Node {
    All(Vec<Node>),
    Any(Vec<Node>),
    Not(Box<Node>),
    Match(Field, Check),
}

#[derive(Debug, Clone)]
enum Check {
    Eq(Value),
    OneOf(Vec<Value>),
    Glob(GlobMatcher),
    Regex(Regex),
    Argv(Vec<Word>),
}

impl Cond {
    pub(crate) fn compile(&self) -> Result<Compiled, CondError> {
        let mut compiled = Compiled {
            node: Node::All(Vec::new()),
            per_file: false,
            per_command: false,
        };
        compiled.node = compile(self, &mut compiled)?;
        Ok(compiled)
    }
}

fn compile(cond: &Cond, out: &mut Compiled) -> Result<Node, CondError> {
    Ok(match cond {
        Cond::All(conds) => Node::All(
            conds
                .iter()
                .map(|c| compile(c, out))
                .collect::<Result<_, _>>()?,
        ),
        Cond::Any(conds) => Node::Any(
            conds
                .iter()
                .map(|c| compile(c, out))
                .collect::<Result<_, _>>()?,
        ),
        Cond::Not(cond) => Node::Not(Box::new(compile(cond, out)?)),
        Cond::Match { field, test } => {
            out.per_file |= field.of_file();
            out.per_command |= *field == Field::CommandArgv;
            Node::Match(field.clone(), check(field, test)?)
        }
    })
}

fn check(field: &Field, test: &Test) -> Result<Check, CondError> {
    let ty = field.ty();
    let wrong = |test: &'static str| CondError::WrongTest {
        field: field.to_string(),
        test,
    };
    let choice = |value: &Value| match ty {
        Type::Choice(choices) if !value.as_str().is_some_and(|v| choices.contains(&v)) => {
            Err(CondError::NoSuchChoice {
                field: field.to_string(),
                choices,
                value: value.clone(),
            })
        }
        _ => Ok(()),
    };
    match test {
        Test::Argv(words) => {
            if ty != Type::Words {
                return Err(wrong("argv"));
            }
            if words.is_empty() {
                return Err(CondError::EmptyArgv);
            }
            return Ok(Check::Argv(words.clone()));
        }
        _ if ty == Type::Words => {
            return Err(wrong(match test {
                Test::Eq(_) => "eq",
                Test::OneOf(_) => "one_of",
                Test::Glob(_) => "glob",
                _ => "regex",
            }));
        }
        _ => {}
    }
    Ok(match test {
        Test::Eq(value) => {
            choice(value)?;
            Check::Eq(value.clone())
        }
        Test::OneOf(values) => {
            values.iter().try_for_each(choice)?;
            Check::OneOf(values.clone())
        }
        Test::Glob(pattern) => {
            if matches!(ty, Type::Choice(_)) {
                return Err(wrong("glob"));
            }
            let glob = GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
                .map_err(|e| CondError::Glob(pattern.clone(), e.kind().to_string()))?;
            Check::Glob(glob.compile_matcher())
        }
        Test::Regex(pattern) => {
            if matches!(ty, Type::Choice(_)) {
                return Err(wrong("regex"));
            }
            Check::Regex(
                Regex::new(pattern)
                    .map_err(|e| CondError::Regex(pattern.clone(), e.to_string()))?,
            )
        }
        Test::Argv(_) => unreachable!("handled above"),
    })
}

/// The one file and the one simple command a tree is matched with.
#[derive(Clone, Copy, Default)]
pub(crate) struct Scope<'a> {
    pub file: Option<&'a File>,
    pub argv: Option<&'a [String]>,
}

enum Val<'a> {
    Text(&'a str),
    Json(&'a Value),
    Words(&'a [String]),
}

impl Compiled {
    /// The scopes the tree matches in, for the event: one per file and per
    /// simple command it reads, or the event as a whole.
    pub(crate) fn matching<'a>(&self, event: &'a Event) -> Vec<Scope<'a>> {
        let tool = event.tool.as_ref();
        let files: Vec<Option<&File>> = if self.per_file {
            tool.map(|t| t.files.iter().map(Some).collect())
                .unwrap_or_default()
        } else {
            vec![None]
        };
        let commands: Vec<Option<&[String]>> = if self.per_command {
            tool.and_then(|t| t.command.as_ref())
                .map(|c| c.argv.iter().map(|w| Some(w.as_slice())).collect())
                .unwrap_or_default()
        } else {
            vec![None]
        };
        let mut scopes = Vec::new();
        for file in &files {
            for argv in &commands {
                let scope = Scope {
                    file: *file,
                    argv: *argv,
                };
                if eval(&self.node, event, scope) {
                    scopes.push(scope);
                }
            }
        }
        scopes
    }
}

fn eval(node: &Node, event: &Event, scope: Scope) -> bool {
    match node {
        Node::All(nodes) => nodes.iter().all(|n| eval(n, event, scope)),
        Node::Any(nodes) => nodes.iter().any(|n| eval(n, event, scope)),
        Node::Not(node) => !eval(node, event, scope),
        Node::Match(field, check) => {
            resolve(field, event, scope).is_some_and(|val| passes(check, val))
        }
    }
}

fn resolve<'a>(field: &Field, event: &'a Event, scope: Scope<'a>) -> Option<Val<'a>> {
    let tool = event.tool.as_ref();
    let text = |s: &'a Option<String>| s.as_deref().map(Val::Text);
    match field {
        Field::Agent => Some(Val::Text(&event.agent)),
        Field::Cwd => Some(Val::Text(&event.cwd)),
        Field::Session => text(&event.session),
        Field::Turn => text(&event.turn),
        Field::Prompt => text(&event.prompt),
        Field::LastMessage => text(&event.last_message),
        Field::ToolName => tool.map(|t| Val::Text(&t.name)),
        Field::ToolKind => tool.map(|t| Val::Text(tool_kind(t.kind))),
        Field::ToolInput(path) => {
            let mut value = &tool?.input;
            for key in path {
                value = match value {
                    Value::Object(map) => map.get(key)?,
                    Value::Array(items) => items.get(key.parse::<usize>().ok()?)?,
                    _ => return None,
                };
            }
            Some(Val::Json(value))
        }
        Field::FilePath => scope.file.map(|f| Val::Text(&f.path)),
        Field::FileAction => scope.file.map(|f| Val::Text(file_action(f.action))),
        Field::FileAdded => scope.file.and_then(|f| f.added.as_deref()).map(Val::Text),
        Field::CommandText => tool
            .and_then(|t| t.command.as_ref())
            .map(|c| Val::Text(&c.text)),
        Field::CommandArgv => scope.argv.map(Val::Words),
    }
}

fn passes(check: &Check, val: Val) -> bool {
    let text = match &val {
        Val::Text(s) => Some(*s),
        Val::Json(v) => v.as_str(),
        Val::Words(_) => None,
    };
    let equal = |expected: &Value| match &val {
        Val::Text(s) => expected.as_str() == Some(*s),
        Val::Json(v) => expected == *v,
        Val::Words(_) => false,
    };
    match check {
        Check::Eq(expected) => equal(expected),
        Check::OneOf(values) => values.iter().any(equal),
        Check::Glob(glob) => text.is_some_and(|s| glob.is_match(s)),
        Check::Regex(regex) => text.is_some_and(|s| regex.is_match(s)),
        Check::Argv(words) => match val {
            Val::Words(argv) => {
                argv.len() >= words.len() && words.iter().zip(argv).all(|(w, a)| w.matches(a))
            }
            _ => false,
        },
    }
}

fn tool_kind(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Read => "read",
        ToolKind::Edit => "edit",
        ToolKind::Shell => "shell",
        ToolKind::Search => "search",
        ToolKind::Web => "web",
        ToolKind::Mcp => "mcp",
        ToolKind::Other => "other",
    }
}

fn file_action(action: FileAction) -> &'static str {
    match action {
        FileAction::Create => "create",
        FileAction::Modify => "modify",
        FileAction::Delete => "delete",
    }
}
