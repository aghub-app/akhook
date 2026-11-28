//! akhook's standard tests. Each is a [`Matcher`] like any other: a tree
//! names it, the solver compiles it for a field and runs it.

pub mod shell;

use akhook_cond::{Check, Matcher, Matchers, TestError, Type};
use globset::{GlobBuilder, GlobMatcher};
use serde::Deserialize;
use serde_json::Value;

/// Every standard test, by its name.
pub fn matchers() -> Matchers {
    Matchers::new()
        .with("eq", Eq)
        .with("one_of", OneOf)
        .with("glob", Glob)
        .with("regex", Regex)
        .with("argv", Argv)
}

/// `{"eq": value}`: equal to the value.
pub struct Eq;

/// `{"one_of": [values]}`: equal to one of the values.
pub struct OneOf;

/// `{"glob": "src/**"}`: `*` stays within a `/` segment, `**` crosses them.
pub struct Glob;

/// `{"regex": "..."}`: the expression is found in the text.
pub struct Regex;

/// `{"argv": ["git", "push", {"one_of": ["-f", "--force"]}]}`: on a shell
/// script, some simple command of it starts with these words (see
/// [`shell`]).
pub struct Argv;

impl Matcher for Eq {
    fn compile(&self, ty: &Type, args: &Value) -> Result<Box<dyn Check>, TestError> {
        conforms(ty, args)?;
        Ok(Box::new(Equal(vec![args.clone()])))
    }
}

impl Matcher for OneOf {
    fn compile(&self, ty: &Type, args: &Value) -> Result<Box<dyn Check>, TestError> {
        let values = parse::<Vec<Value>>(args)?;
        if values.is_empty() {
            return Err(TestError::Invalid("needs at least one value".into()));
        }
        values.iter().try_for_each(|value| conforms(ty, value))?;
        Ok(Box::new(Equal(values)))
    }
}

#[derive(Debug)]
struct Equal(Vec<Value>);

impl Check for Equal {
    fn check(&self, value: &Value) -> bool {
        self.0.contains(value)
    }
}

impl Matcher for Glob {
    fn compile(&self, ty: &Type, args: &Value) -> Result<Box<dyn Check>, TestError> {
        texts(ty)?;
        let pattern = parse::<String>(args)?;
        let glob = GlobBuilder::new(&pattern)
            .literal_separator(true)
            .build()
            .map_err(|e| TestError::Invalid(format!("invalid glob {pattern:?}: {}", e.kind())))?;
        Ok(Box::new(GlobCheck(glob.compile_matcher())))
    }
}

#[derive(Debug)]
struct GlobCheck(GlobMatcher);

impl Check for GlobCheck {
    fn check(&self, value: &Value) -> bool {
        value.as_str().is_some_and(|s| self.0.is_match(s))
    }
}

impl Matcher for Regex {
    fn compile(&self, ty: &Type, args: &Value) -> Result<Box<dyn Check>, TestError> {
        texts(ty)?;
        let pattern = parse::<String>(args)?;
        let regex = regex::Regex::new(&pattern)
            .map_err(|e| TestError::Invalid(format!("invalid regex {pattern:?}: {e}")))?;
        Ok(Box::new(RegexCheck(regex)))
    }
}

#[derive(Debug)]
struct RegexCheck(regex::Regex);

impl Check for RegexCheck {
    fn check(&self, value: &Value) -> bool {
        value.as_str().is_some_and(|s| self.0.is_match(s))
    }
}

impl Matcher for Argv {
    fn compile(&self, ty: &Type, args: &Value) -> Result<Box<dyn Check>, TestError> {
        texts(ty)?;
        let words = parse::<Vec<Word>>(args)?;
        if words.is_empty() {
            return Err(TestError::Invalid("needs at least one word".into()));
        }
        Ok(Box::new(ArgvCheck(words)))
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Word {
    Is(String),
    OneOf { one_of: Vec<String> },
}

impl Word {
    fn matches(&self, word: &str) -> bool {
        match self {
            Self::Is(expected) => expected == word,
            Self::OneOf { one_of } => one_of.iter().any(|w| w == word),
        }
    }
}

#[derive(Debug)]
struct ArgvCheck(Vec<Word>);

impl Check for ArgvCheck {
    fn check(&self, value: &Value) -> bool {
        let Some(script) = value.as_str() else {
            return false;
        };
        shell::simple_commands(script).iter().any(|argv| {
            argv.len() >= self.0.len()
                && self.0.iter().zip(argv).all(|(word, arg)| word.matches(arg))
        })
    }
}

/// Glob, regex and argv read text: a string, or any value that may be one.
fn texts(ty: &Type) -> Result<(), TestError> {
    match ty {
        Type::String | Type::Any => Ok(()),
        _ => Err(TestError::WrongType),
    }
}

/// A value a field of the type can hold.
fn conforms(ty: &Type, value: &Value) -> Result<(), TestError> {
    let fits = match (ty, value) {
        (Type::Any, _) | (Type::String, Value::String(_)) | (Type::Bool, Value::Bool(_)) => true,
        (Type::Choice(choices), Value::String(s)) if choices.contains(s) => true,
        (Type::Array(item), Value::Array(values)) => {
            return values.iter().try_for_each(|value| conforms(item, value));
        }
        _ => false,
    };
    if fits {
        Ok(())
    } else {
        Err(TestError::Invalid(format!("{value} is not {ty}")))
    }
}

fn parse<T: for<'de> Deserialize<'de>>(args: &Value) -> Result<T, TestError> {
    serde_json::from_value(args.clone()).map_err(|e| TestError::Invalid(e.to_string()))
}
