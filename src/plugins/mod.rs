//! Agent plugins' hooks. A plugin is a directory in the layout Claude Code
//! and Codex share; akhook finds its hooks (hooks.json, the format both
//! agents use) and runs them for any agent, as the agent itself would.

mod exec;
pub mod git;
pub mod run;

use std::{
    collections::BTreeMap,
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;

use crate::config::PluginSource;

pub struct Plugin {
    pub name: String,
    pub root: PathBuf,
    /// Where it came from, for messages.
    pub source: String,
    /// Hooks by event name, in the order the plugin declares them.
    pub hooks: Vec<(String, Group)>,
}

/// A matcher group of hooks.json.
#[derive(Clone, Debug, Deserialize)]
pub struct Group {
    #[serde(default)]
    pub matcher: Option<String>,
    #[serde(default)]
    pub hooks: Vec<Handler>,
}

/// One hook handler. akhook runs `command` handlers; the other types
/// (`http`, `prompt`, `agent`, `mcp_tool`) are reported as unsupported.
#[derive(Clone, Debug, Deserialize)]
pub struct Handler {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub command: Option<String>,
    /// Exec form: `command` is run directly with these arguments.
    #[serde(default)]
    pub args: Option<Vec<String>>,
    /// Seconds.
    #[serde(default)]
    pub timeout: Option<f64>,
    #[serde(default, rename = "async")]
    pub background: bool,
    #[serde(default, rename = "asyncRewake")]
    pub async_rewake: bool,
    #[serde(default, rename = "if")]
    pub condition: Option<String>,
    #[serde(default)]
    pub shell: Option<String>,
    #[serde(default, rename = "onFailure")]
    pub on_failure: Option<String>,
}

/// Loads the plugins in order, each once: a source listed again is skipped,
/// and two different sources with the same plugin name are an error.
pub fn load(sources: &[PluginSource]) -> Result<Vec<Plugin>> {
    let mut plugins: Vec<Plugin> = Vec::new();
    let mut seen = Vec::new();
    for source in sources {
        if seen.contains(source) {
            continue;
        }
        seen.push(source.clone());
        let plugin = load_one(source)?;
        if let Some(other) = plugins.iter().find(|other| other.name == plugin.name) {
            if other.root == plugin.root {
                continue;
            }
            bail!(
                "two plugins are named {}: {} and {}",
                plugin.name,
                other.source,
                plugin.source
            );
        }
        plugins.push(plugin);
    }
    Ok(plugins)
}

fn load_one(source: &PluginSource) -> Result<Plugin> {
    let (root, shown) = match source {
        PluginSource::Dir(dir) => (dir.clone(), dir.display().to_string()),
        PluginSource::Git { url, rev, path } => {
            let checkout = git::checkout(url, rev)?;
            let shown = format!("{}@{rev}", git::redact(url));
            match path {
                Some(path) => (checkout.join(path), format!("{shown} ({})", path.display())),
                None => (checkout, shown),
            }
        }
    };
    let root = root
        .canonicalize()
        .with_context(|| format!("plugin {shown} not found"))?;
    if !root.is_dir() {
        bail!("plugin {shown} is not a directory");
    }
    let (name, hooks) = manifest(&root).with_context(|| format!("loading plugin {shown}"))?;
    Ok(Plugin {
        name,
        root,
        source: shown,
        hooks,
    })
}

/// The plugin's name and hooks. Claude Code's `.claude-plugin/plugin.json`
/// adds its `hooks` to `hooks/hooks.json`; Codex's `hooks`, in the portable
/// root `plugin.json` under `extensions["com.openai"]` or in
/// `.codex-plugin/plugin.json`, replace it. A plugin follows the first of
/// these manifests that declares hooks.
fn manifest(root: &Path) -> Result<(String, Vec<(String, Group)>)> {
    let claude = read_json(&root.join(".claude-plugin/plugin.json"))?;
    let portable = read_json(&root.join("plugin.json"))?;
    let codex = read_json(&root.join(".codex-plugin/plugin.json"))?;
    let manifests = [&claude, &portable, &codex];
    let name = manifests
        .iter()
        .find_map(|manifest| manifest.as_ref()?.get("name")?.as_str())
        .map(str::to_owned)
        .or_else(|| Some(root.file_name()?.to_string_lossy().into_owned()))
        .context("plugin has no name")?;
    if name.is_empty() || name.contains(['/', ':', ' ', '@']) {
        bail!("invalid plugin name {name:?}");
    }
    let declared = [
        (claude.as_ref().and_then(|m| m.get("hooks")), true),
        (
            portable
                .as_ref()
                .and_then(|m| m.pointer("/extensions/com.openai/hooks")),
            false,
        ),
        (codex.as_ref().and_then(|m| m.get("hooks")), false),
    ]
    .into_iter()
    .find_map(|(hooks, merges)| Some((hooks?.clone(), merges)));
    let default = root.join("hooks/hooks.json");
    let mut maps = Vec::new();
    let mut files = Vec::new();
    if declared.as_ref().is_none_or(|(_, merges)| *merges) && default.is_file() {
        files.push(default.canonicalize()?);
    }
    if let Some((declared, _)) = declared {
        let entries = match declared {
            Value::Array(entries) => entries,
            other => vec![other],
        };
        for entry in entries {
            match entry {
                Value::String(path) => {
                    let path = inside(root, &path)?;
                    if !files.contains(&path) {
                        files.push(path);
                    }
                }
                Value::Object(map) => maps.push(Value::Object(map)),
                other => bail!("invalid hooks entry {other}"),
            }
        }
    }
    let mut events = Vec::new();
    for file in files {
        let value = read_json(&file)?.context("hooks file vanished")?;
        let map = value
            .get("hooks")
            .with_context(|| format!("{} has no top-level \"hooks\"", file.display()))?;
        events.push((map.clone(), file.display().to_string()));
    }
    events.extend(maps.into_iter().map(|map| (map, "plugin.json".into())));
    let mut hooks = Vec::new();
    for (map, origin) in events {
        let map: BTreeMap<String, Vec<Group>> =
            serde_json::from_value(map).with_context(|| format!("invalid hooks in {origin}"))?;
        for (event, groups) in map {
            hooks.extend(groups.into_iter().map(|group| (event.clone(), group)));
        }
    }
    Ok((name, hooks))
}

/// A manifest path: relative, starting with `./`, inside the plugin.
fn inside(root: &Path, path: &str) -> Result<PathBuf> {
    let relative = path
        .strip_prefix("./")
        .with_context(|| format!("hooks path {path} must start with ./"))?;
    if Path::new(relative)
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        bail!("hooks path {path} escapes the plugin");
    }
    let resolved = root
        .join(relative)
        .canonicalize()
        .with_context(|| format!("hooks path {path} not found"))?;
    if !resolved.starts_with(root) {
        bail!("hooks path {path} escapes the plugin");
    }
    Ok(resolved)
}

fn read_json(path: &Path) -> Result<Option<Value>> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("parsing {}", path.display()))
            .map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}
