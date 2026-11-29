//! A solver for condition trees over JSON values.
//!
//! It knows no events and no tests. [`Fields`] name the fields a tree may
//! read, where each one is in the value and what it holds; [`Matchers`]
//! are the tests a tree may run on them, by name. A test can be external:
//! the solver lists the calls it needs ([`Compiled::calls`]), someone else
//! makes them, and the solver takes the results ([`Compiled::solve_with`]). A path that goes through
//! an array with `[]` is matched once per element: the fields a tree reads
//! through the same array come from the same element, and fields through
//! different arrays from every pair of elements.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::Arc,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de, ser::SerializeMap};
use serde_json::Value;

/// A condition tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum Cond {
    /// Every condition holds; true when empty.
    All(Vec<Cond>),
    /// Some condition holds; false when empty.
    Any(Vec<Cond>),
    Not(Box<Cond>),
    /// A field passes a test. A field the value does not have passes none.
    Match(Match),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub field: String,
    /// One test by name, with its arguments: `{"glob": "src/**"}`.
    #[ts(type = "Record<string, unknown>")]
    pub test: Test,
}

/// A test by name, with its arguments: `{"glob": "src/**"}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Test {
    pub name: String,
    pub args: Value,
}

impl Serialize for Test {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(&self.name, &self.args)?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for Test {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = BTreeMap::<String, Value>::deserialize(deserializer)?;
        let mut entries = map.into_iter();
        match (entries.next(), entries.next()) {
            (Some((name, args)), None) => Ok(Self { name, args }),
            _ => Err(de::Error::custom("a test is one name with its arguments")),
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

/// What a field holds, for tests to check they apply to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    String,
    Bool,
    /// A string from a fixed set.
    Choice(Vec<String>),
    Array(Box<Type>),
    /// Any JSON value.
    Any,
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String => f.write_str("a string"),
            Self::Bool => f.write_str("a boolean"),
            Self::Choice(choices) => write!(f, "one of {choices:?}"),
            Self::Array(item) => match **item {
                Self::String => f.write_str("an array of strings"),
                Self::Bool => f.write_str("an array of booleans"),
                Self::Choice(ref choices) => write!(f, "an array of strings from {choices:?}"),
                Self::Array(_) => f.write_str("an array of arrays"),
                Self::Any => f.write_str("an array"),
            },
            Self::Any => f.write_str("any value"),
        }
    }
}

/// A test a tree may run.
pub trait Matcher: Send + Sync {
    /// The test, ready to run on a field of the type.
    fn compile(&self, ty: &Type, args: &Value) -> Result<Box<dyn Check>, TestError>;
}

/// A compiled test.
pub trait Check: Send + Sync + fmt::Debug {
    fn check(&self, value: &Value) -> bool;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TestError {
    /// The test does not apply to the field's type.
    #[error("does not apply")]
    WrongType,
    #[error("{0}")]
    Invalid(String),
}

/// Tests by name: those the solver runs, and external ones it only names.
#[derive(Default, Clone)]
pub struct Matchers {
    run: BTreeMap<String, Arc<dyn Matcher>>,
    external: BTreeSet<String>,
}

impl Matchers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, name: impl Into<String>, matcher: impl Matcher + 'static) -> Self {
        self.run.insert(name.into(), Arc::new(matcher));
        self
    }

    /// A test someone else runs: see [`Compiled::calls`].
    pub fn with_external(mut self, name: impl Into<String>) -> Self {
        self.external.insert(name.into());
        self
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.run.keys().chain(&self.external).map(String::as_str)
    }
}

/// A call of an external test: which test, with what arguments, on what
/// value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, optional_fields)]
pub struct Call {
    pub test: String,
    pub args: Value,
    pub value: Value,
}

impl fmt::Debug for Matchers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.names()).finish()
    }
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
    #[error("unknown test {0:?}")]
    UnknownTest(String),
    #[error("{test} does not apply to {field}, which holds {ty}")]
    WrongType {
        field: String,
        test: String,
        ty: Type,
    },
    #[error("{test} on {field}: {reason}")]
    Invalid {
        field: String,
        test: String,
        reason: String,
    },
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
    Match(Loc, Arc<dyn Check>),
    External(Loc, String, Value),
}

/// A field's place: from the root, or from an element of one of the
/// tree's arrays.
#[derive(Debug, Clone)]
struct Loc {
    array: Option<usize>,
    keys: Vec<String>,
}

impl Cond {
    pub fn compile(&self, fields: &dyn Fields, matchers: &Matchers) -> Result<Compiled, CondError> {
        let mut compiler = Compiler {
            fields,
            matchers,
            arrays: Vec::new(),
        };
        let node = compiler.node(self)?;
        Ok(Compiled {
            node,
            arrays: compiler.arrays,
        })
    }
}

struct Compiler<'a> {
    fields: &'a dyn Fields,
    matchers: &'a Matchers,
    arrays: Vec<Vec<String>>,
}

impl Compiler<'_> {
    fn node(&mut self, cond: &Cond) -> Result<Node, CondError> {
        Ok(match cond {
            Cond::All(conds) => Node::All(self.nodes(conds)?),
            Cond::Any(conds) => Node::Any(self.nodes(conds)?),
            Cond::Not(cond) => Node::Not(Box::new(self.node(cond)?)),
            Cond::Match(Match { field, test }) => {
                let spec = self
                    .fields
                    .field(field)
                    .ok_or_else(|| CondError::UnknownField(field.clone()))?;
                let loc = self.locate(field, &spec.path)?;
                if self.matchers.external.contains(&test.name) {
                    return Ok(Node::External(loc, test.name.clone(), test.args.clone()));
                }
                let matcher = self
                    .matchers
                    .run
                    .get(&test.name)
                    .ok_or_else(|| CondError::UnknownTest(test.name.clone()))?;
                let check = matcher
                    .compile(&spec.ty, &test.args)
                    .map_err(|error| match error {
                        TestError::WrongType => CondError::WrongType {
                            field: field.clone(),
                            test: test.name.clone(),
                            ty: spec.ty.clone(),
                        },
                        TestError::Invalid(reason) => CondError::Invalid {
                            field: field.clone(),
                            test: test.name.clone(),
                            reason,
                        },
                    })?;
                Node::Match(loc, Arc::from(check))
            }
        })
    }

    fn nodes(&mut self, conds: &[Cond]) -> Result<Vec<Node>, CondError> {
        conds.iter().map(|cond| self.node(cond)).collect()
    }

    fn locate(&mut self, field: &str, path: &Path) -> Result<Loc, CondError> {
        let mut keys = Vec::new();
        let mut array = None;
        for step in &path.0 {
            match step {
                Step::Key(key) => keys.push(key.clone()),
                Step::Each if array.is_some() => {
                    return Err(CondError::NestedEach(field.to_owned()));
                }
                Step::Each => {
                    let prefix = std::mem::take(&mut keys);
                    let index = match self.arrays.iter().position(|known| *known == prefix) {
                        Some(index) => index,
                        None => {
                            self.arrays.push(prefix);
                            self.arrays.len() - 1
                        }
                    };
                    array = Some(index);
                }
            }
        }
        Ok(Loc { array, keys })
    }
}

impl Compiled {
    /// The arrays the tree goes through, as paths from the root, in the
    /// order [`solve`](Self::solve)'s indices refer to them.
    pub fn arrays(&self) -> &[Vec<String>] {
        &self.arrays
    }

    /// Every call of an external test the tree may need on the value, each
    /// once.
    pub fn calls(&self, value: &Value) -> Vec<Call> {
        let mut calls = Vec::new();
        self.each(value, |(_, elements)| {
            collect(&self.node, value, elements, &mut calls)
        });
        calls
    }

    /// Every way the tree holds on the value: for each, the index of the
    /// element taken from each of the tree's arrays. A tree that goes through
    /// no array holds at most one way, with no indices. External tests fail.
    pub fn solve(&self, value: &Value) -> Vec<Vec<usize>> {
        self.solve_with(value, &|_| false)
    }

    /// [`solve`](Self::solve), with the results of external calls.
    pub fn solve_with(&self, value: &Value, results: &dyn Fn(&Call) -> bool) -> Vec<Vec<usize>> {
        let mut solutions = Vec::new();
        self.each(value, |(picks, elements)| {
            if eval(&self.node, value, elements, results) {
                solutions.push(picks.to_vec());
            }
        });
        solutions
    }

    pub fn holds(&self, value: &Value) -> bool {
        !self.solve(value).is_empty()
    }

    /// Every pick of one element from each array, the last array fastest.
    fn each(&self, value: &Value, mut visit: impl FnMut((&[usize], &[&Value]))) {
        let arrays: Vec<&[Value]> = self
            .arrays
            .iter()
            .map(|keys| match walk(value, keys) {
                Some(Value::Array(items)) => items.as_slice(),
                _ => &[],
            })
            .collect();
        if arrays.iter().any(|items| items.is_empty()) {
            return;
        }
        let mut picks = vec![0; arrays.len()];
        loop {
            let elements: Vec<&Value> = arrays.iter().zip(&picks).map(|(a, &i)| &a[i]).collect();
            visit((&picks, &elements));
            let mut position = picks.len();
            loop {
                if position == 0 {
                    return;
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
}

fn field<'a>(loc: &Loc, root: &'a Value, elements: &[&'a Value]) -> Option<&'a Value> {
    walk(loc.array.map_or(root, |index| elements[index]), &loc.keys)
}

fn eval(node: &Node, root: &Value, elements: &[&Value], results: &dyn Fn(&Call) -> bool) -> bool {
    match node {
        Node::All(nodes) => nodes.iter().all(|n| eval(n, root, elements, results)),
        Node::Any(nodes) => nodes.iter().any(|n| eval(n, root, elements, results)),
        Node::Not(node) => !eval(node, root, elements, results),
        Node::Match(loc, check) => field(loc, root, elements).is_some_and(|v| check.check(v)),
        Node::External(loc, test, args) => field(loc, root, elements).is_some_and(|v| {
            results(&Call {
                test: test.clone(),
                args: args.clone(),
                value: v.clone(),
            })
        }),
    }
}

fn collect(node: &Node, root: &Value, elements: &[&Value], calls: &mut Vec<Call>) {
    match node {
        Node::All(nodes) | Node::Any(nodes) => {
            nodes.iter().for_each(|n| collect(n, root, elements, calls));
        }
        Node::Not(node) => collect(node, root, elements, calls),
        Node::Match(..) => {}
        Node::External(loc, test, args) => {
            if let Some(value) = field(loc, root, elements) {
                let call = Call {
                    test: test.clone(),
                    args: args.clone(),
                    value: value.clone(),
                };
                if !calls.contains(&call) {
                    calls.push(call);
                }
            }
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
