//! Tools, one strategy each: what kind a tool is, and what its input says
//! about files and commands.

use std::{collections::BTreeMap, sync::Arc};

use akhook_schema::{Command, File, Tool, ToolKind};
use serde_json::Value;

/// How one tool's input reads.
pub trait ToolStrategy: Send + Sync {
    fn kind(&self) -> ToolKind;

    /// What the input says about files and commands.
    fn derive(&self, _input: &Value, _cx: &Cx) -> Result<Derived, String> {
        Ok(Derived::default())
    }
}

/// What a tool's input says, beyond the input itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Derived {
    pub files: Vec<File>,
    pub command: Option<Command>,
}

/// What a strategy may need besides the input.
pub struct Cx<'a> {
    /// The event's cwd, absolute.
    pub cwd: &'a str,
}

impl Cx<'_> {
    /// A path as events hold it: relative to cwd when inside it.
    pub fn path(&self, path: &str) -> String {
        let base = self.cwd.trim_end_matches('/');
        match path
            .strip_prefix(base)
            .and_then(|rest| rest.strip_prefix('/'))
        {
            Some(inside) if !inside.is_empty() => inside.to_owned(),
            _ => path.to_owned(),
        }
    }
}

/// A tool known by its kind alone.
pub struct Kinded(pub ToolKind);

impl ToolStrategy for Kinded {
    fn kind(&self) -> ToolKind {
        self.0
    }
}

/// An agent's tools: by name, by name prefix, and the rest.
#[derive(Clone)]
pub struct Tools {
    named: BTreeMap<String, Arc<dyn ToolStrategy>>,
    prefixed: Vec<(String, Arc<dyn ToolStrategy>)>,
    rest: Arc<dyn ToolStrategy>,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            named: BTreeMap::new(),
            prefixed: Vec::new(),
            rest: Arc::new(Kinded(ToolKind::Other)),
        }
    }
}

impl Tools {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn named(mut self, name: &str, strategy: impl ToolStrategy + 'static) -> Self {
        self.named.insert(name.to_owned(), Arc::new(strategy));
        self
    }

    /// Tools whose names start with `prefix`, when none is named exactly.
    pub fn prefixed(mut self, prefix: &str, strategy: impl ToolStrategy + 'static) -> Self {
        self.prefixed.push((prefix.to_owned(), Arc::new(strategy)));
        self
    }

    /// Every other tool.
    pub fn rest(mut self, strategy: impl ToolStrategy + 'static) -> Self {
        self.rest = Arc::new(strategy);
        self
    }

    fn strategy(&self, name: &str) -> &dyn ToolStrategy {
        self.named
            .get(name)
            .or_else(|| {
                self.prefixed
                    .iter()
                    .find(|(prefix, _)| name.starts_with(prefix.as_str()))
                    .map(|(_, strategy)| strategy)
            })
            .unwrap_or(&self.rest)
            .as_ref()
    }

    /// The call as an event's tool.
    pub fn tool(&self, name: &str, input: Value, cx: &Cx) -> Result<Tool, String> {
        let strategy = self.strategy(name);
        let Derived { files, command } = strategy.derive(&input, cx)?;
        Ok(Tool {
            name: name.to_owned(),
            kind: strategy.kind(),
            input,
            files,
            command,
        })
    }
}
