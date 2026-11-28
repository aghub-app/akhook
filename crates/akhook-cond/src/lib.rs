//! A solver for condition trees over JSON values.
//!
//! It knows nothing of events. A [`Fields`] names the fields a tree may
//! read, where each one is in the value and what it holds. A path that goes
//! through an array with `[]` is matched once per element: the fields a
//! tree reads through the same array come from the same element, and fields
//! through different arrays from every pair of elements.

use globset::{GlobBuilder, GlobMatcher};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A condition tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Cond {
    /// Every condition holds; true when empty.
    All(Vec<Cond>),
    /// Some condition holds; false when empty.
    Any(Vec<Cond>),
    Not(Box<Cond>),
    /// A field passes a test. A field the value does not have passes none.
    Match {
        field: String,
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
    /// A glob: `*` stays within a `/` segment, `**` crosses them.
    Glob(String),
    /// A regular expression, found anywhere in the text.
    Regex(String),
    /// Words that start with these.
    Argv(Vec<Word>),
}

impl Test {
    fn name(&self) -> &'static str {
        match self {
            Self::Eq(_) => "eq",
            Self::OneOf(_) => "one_of",
            Self::Glob(_) => "glob",
            Self::Regex(_) => "regex",
            Self::Argv(_) => "argv",
        }
    }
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

/// The fields a tree may read.
pub trait Fields {
    fn field(&self, name: &str) -> Option<Field>;
}

/// Where a field is, and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub path: Path,
    pub ty: Type,
}

/// What a field holds, which decides the tests it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    /// A string: eq, one_of, glob, regex.
    Text,
    /// A string from a fixed set: eq and one_of, with values from the set.
    Choice(Vec<String>),
    /// Any JSON: eq and one_of on the value, glob and regex on a string.
    Json,
    /// An array of strings: argv.
    Words,
}

/// A path into a value: object keys (or array indices), and at most one
/// `[]` to go through an array's elements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path(Vec<Step>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Key(String),
    Each,
}

impl Path {
    /// `a.b[].c`: keys between dots, `[]` after a key for its elements.
    pub fn parse(path: &str) -> Self {
        let mut steps = Vec::new();
        for part in path.split('.') {
            match part.strip_suffix("[]") {
                Some(key) => steps.extend([Step::Key(key.to_owned()), Step::Each]),
                None => steps.push(Step::Key(part.to_owned())),
            }
        }
        Self(steps)
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.0.push(Step::Key(key.into()));
        self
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
        choices: Vec<String>,
        value: Value,
    },
    #[error("invalid glob {0:?}: {1}")]
    Glob(String, String),
    #[error("invalid regex {0:?}: {1}")]
    Regex(String, String),
    #[error("argv needs at least one word")]
    EmptyArgv,
    #[error("{0}: a path goes through one array at most")]
    NestedEach(String),
}

/// A condition tree ready to match.
#[derive(Debug, Clone)]
pub struct Compiled {
    node: Node,
    /// The arrays the tree goes through, as paths from the root.
    arrays: Vec<Vec<String>>,
}

#[derive(Debug, Clone)]
enum Node {
    All(Vec<Node>),
    Any(Vec<Node>),
    Not(Box<Node>),
    Match(Loc, Check),
}

/// A field's place: from the root, or from an element of one of the
/// tree's arrays.
#[derive(Debug, Clone)]
struct Loc {
    array: Option<usize>,
    keys: Vec<String>,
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
    pub fn compile(&self, fields: &dyn Fields) -> Result<Compiled, CondError> {
        let mut arrays = Vec::new();
        let node = compile(self, fields, &mut arrays)?;
        Ok(Compiled { node, arrays })
    }
}

fn compile(
    cond: &Cond,
    fields: &dyn Fields,
    arrays: &mut Vec<Vec<String>>,
) -> Result<Node, CondError> {
    let all = |conds: &[Cond], arrays: &mut Vec<Vec<String>>| {
        conds
            .iter()
            .map(|c| compile(c, fields, arrays))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(match cond {
        Cond::All(conds) => Node::All(all(conds, arrays)?),
        Cond::Any(conds) => Node::Any(all(conds, arrays)?),
        Cond::Not(cond) => Node::Not(Box::new(compile(cond, fields, arrays)?)),
        Cond::Match { field, test } => {
            let spec = fields
                .field(field)
                .ok_or_else(|| CondError::UnknownField(field.clone()))?;
            let loc = locate(field, &spec.path, arrays)?;
            Node::Match(loc, check(field, &spec.ty, test)?)
        }
    })
}

fn locate(field: &str, path: &Path, arrays: &mut Vec<Vec<String>>) -> Result<Loc, CondError> {
    let mut keys = Vec::new();
    let mut array = None;
    for step in &path.0 {
        match step {
            Step::Key(key) => keys.push(key.clone()),
            Step::Each if array.is_some() => return Err(CondError::NestedEach(field.to_owned())),
            Step::Each => {
                let prefix = std::mem::take(&mut keys);
                let index = match arrays.iter().position(|known| *known == prefix) {
                    Some(index) => index,
                    None => {
                        arrays.push(prefix);
                        arrays.len() - 1
                    }
                };
                array = Some(index);
            }
        }
    }
    Ok(Loc { array, keys })
}

fn check(field: &str, ty: &Type, test: &Test) -> Result<Check, CondError> {
    let takes = match ty {
        Type::Text | Type::Json => !matches!(test, Test::Argv(_)),
        Type::Choice(_) => matches!(test, Test::Eq(_) | Test::OneOf(_)),
        Type::Words => matches!(test, Test::Argv(_)),
    };
    if !takes {
        return Err(CondError::WrongTest {
            field: field.to_owned(),
            test: test.name(),
        });
    }
    let choice = |value: &Value| match ty {
        Type::Choice(choices)
            if !value
                .as_str()
                .is_some_and(|v| choices.iter().any(|c| c == v)) =>
        {
            Err(CondError::NoSuchChoice {
                field: field.to_owned(),
                choices: choices.clone(),
                value: value.clone(),
            })
        }
        _ => Ok(()),
    };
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
            let glob = GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
                .map_err(|e| CondError::Glob(pattern.clone(), e.kind().to_string()))?;
            Check::Glob(glob.compile_matcher())
        }
        Test::Regex(pattern) => Check::Regex(
            Regex::new(pattern).map_err(|e| CondError::Regex(pattern.clone(), e.to_string()))?,
        ),
        Test::Argv(words) if words.is_empty() => return Err(CondError::EmptyArgv),
        Test::Argv(words) => Check::Argv(words.clone()),
    })
}

impl Compiled {
    /// Every way the tree holds on the value: for each, the index of the
    /// element taken from each of the tree's arrays, in the order the tree
    /// first reads them. A tree that goes through no array holds at most
    /// one way, with no indices.
    pub fn solve(&self, value: &Value) -> Vec<Vec<usize>> {
        let arrays: Vec<&[Value]> = self
            .arrays
            .iter()
            .map(|keys| match walk(value, keys) {
                Some(Value::Array(items)) => items.as_slice(),
                _ => &[],
            })
            .collect();
        let mut solutions = Vec::new();
        if arrays.iter().any(|items| items.is_empty()) {
            return solutions;
        }
        let mut picks = vec![0; arrays.len()];
        loop {
            let elements: Vec<&Value> = arrays.iter().zip(&picks).map(|(a, &i)| &a[i]).collect();
            if eval(&self.node, value, &elements) {
                solutions.push(picks.clone());
            }
            // Next combination, the last array fastest.
            let mut position = picks.len();
            loop {
                if position == 0 {
                    return solutions;
                }
                position -= 1;
                picks[position] += 1;
                if picks[position] < arrays[position].len() {
                    break;
                }
                picks[position] = 0;
            }
        }
    }

    pub fn holds(&self, value: &Value) -> bool {
        !self.solve(value).is_empty()
    }
}

fn eval(node: &Node, root: &Value, elements: &[&Value]) -> bool {
    match node {
        Node::All(nodes) => nodes.iter().all(|n| eval(n, root, elements)),
        Node::Any(nodes) => nodes.iter().any(|n| eval(n, root, elements)),
        Node::Not(node) => !eval(node, root, elements),
        Node::Match(loc, check) => {
            let base = loc.array.map_or(root, |index| elements[index]);
            walk(base, &loc.keys).is_some_and(|value| passes(check, value))
        }
    }
}

fn walk<'a>(mut value: &'a Value, keys: &[String]) -> Option<&'a Value> {
    for key in keys {
        value = match value {
            Value::Object(map) => map.get(key)?,
            Value::Array(items) => items.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    (!value.is_null()).then_some(value)
}

fn passes(check: &Check, value: &Value) -> bool {
    match check {
        Check::Eq(expected) => expected == value,
        Check::OneOf(values) => values.contains(value),
        Check::Glob(glob) => value.as_str().is_some_and(|s| glob.is_match(s)),
        Check::Regex(regex) => value.as_str().is_some_and(|s| regex.is_match(s)),
        Check::Argv(words) => match value {
            Value::Array(argv) => {
                argv.len() >= words.len()
                    && words
                        .iter()
                        .zip(argv)
                        .all(|(word, arg)| arg.as_str().is_some_and(|arg| word.matches(arg)))
            }
            _ => false,
        },
    }
}
