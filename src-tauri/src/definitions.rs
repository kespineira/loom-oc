//! File-based definitions for OpenCode (agents and commands).
//!
//! OpenCode supports two ways to declare an agent or command:
//!   1. As a key inside `opencode.json` under `agent.<name>` /
//!      `command.<name>` (handled by [`crate::config`]).
//!   2. As a standalone file at
//!      `<scope_root>/.opencode/{agent[s]|command[s]}/<name>.<ext>`.
//!      For Markdown files (`.md`, supported for both agents and commands)
//!      the body is the system prompt (agents) or `template` (commands);
//!      for JSON files (`.json`, agents only) the contents are the same
//!      shape as a single agent entry inside `opencode.json`'s `agent`
//!      map and there is no separate body — `prompt` is part of the JSON.
//!
//! This module reads, writes, and deletes those files atomically with the
//! same revision/mtime conflict-detection scheme used for `opencode.json`,
//! while preserving any unknown keys on round-trip.
//!
//! The OpenCode docs say the canonical directory names are plural
//! (`agents/`, `commands/`); singular (`agent/`, `command/`) variants are
//! also accepted by OpenCode and are scanned here for backwards
//! compatibility. Both directory names are listed; either is acceptable
//! when reading or writing.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::ser::SerializeStruct;
use serde::Serialize;
use serde_json::Value as JsonValue;
use serde_yaml_ng::Value as YamlValue;
use thiserror::Error;

use crate::config::{
    canonical_allowed_roots, canonicalize_with_missing_tail, reject_symlinks_up_to_root,
    ConfigError,
};
use crate::paths::{xdg_config_home, ConfigTarget, CONFIG_DIR_NAME};

/// `.opencode` is the project-local configuration directory; for the global
/// scope we use the XDG base directly (no extra `.opencode` segment, since
/// `~/.config/opencode/` already plays that role).
pub const PROJECT_OPENCODE_DIR: &str = ".opencode";

/// Both directory names are accepted by OpenCode. Plural is the canonical
/// modern form; singular is supported for backwards compatibility.
pub const AGENT_DIRS: &[&str] = &["agents", "agent"];
pub const COMMAND_DIRS: &[&str] = &["commands", "command"];

/// Discriminates the two flavours of file definitions OpenCode supports.
/// Used internally by helpers that walk directories or validate paths so
/// agents and commands share the same code path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefinitionKind {
    Agent,
    Command,
}

impl DefinitionKind {
    pub fn dirs(self) -> &'static [&'static str] {
        match self {
            DefinitionKind::Agent => AGENT_DIRS,
            DefinitionKind::Command => COMMAND_DIRS,
        }
    }

    pub fn parent_reason(self) -> &'static str {
        match self {
            DefinitionKind::Agent => "parent must be .opencode/agent or .opencode/agents",
            DefinitionKind::Command => "parent must be .opencode/command or .opencode/commands",
        }
    }

    /// Allowed file extensions for this kind. Agents support both
    /// Markdown-with-frontmatter and standalone JSON; commands are
    /// Markdown-only (per OpenCode docs at the time of writing).
    pub fn allowed_extensions(self) -> &'static [&'static str] {
        match self {
            DefinitionKind::Agent => &["md", "json"],
            DefinitionKind::Command => &["md"],
        }
    }

    pub fn extension_reason(self) -> &'static str {
        match self {
            DefinitionKind::Agent => "filename must be <name>.md or <name>.json (no leading dot)",
            DefinitionKind::Command => "filename must be <name>.md (no leading dot)",
        }
    }
}

/// On-disk format of an agent definition file. `Md` is the canonical
/// Markdown-with-YAML-frontmatter shape; `Json` is the alternative single
/// JSON object form (where `prompt` is a frontmatter field rather than the
/// body of a Markdown file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentFileFormat {
    Md,
    Json,
}

impl AgentFileFormat {
    /// Pick the format from the path's file extension. Returns an error if
    /// the extension is missing or unrecognised. Case-insensitive.
    pub fn from_path(path: &Path) -> Result<Self, DefinitionsError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("md") => Ok(AgentFileFormat::Md),
            Some("json") => Ok(AgentFileFormat::Json),
            _ => Err(DefinitionsError::PathNotAllowed {
                path: path.to_path_buf(),
                reason: "agent file extension must be .md or .json",
            }),
        }
    }
}

#[derive(Debug, Error)]
pub enum DefinitionsError {
    #[error("path is not allowed: {path:?} (reason: {reason})")]
    PathNotAllowed { path: PathBuf, reason: &'static str },
    #[error("scope root could not be resolved")]
    ScopeRootUnresolved,
    #[error("definition file was modified externally: expected {expected_revision:?}, actual {actual_revision:?}")]
    RevisionConflict {
        path: PathBuf,
        expected_revision: Option<String>,
        actual_revision: Option<String>,
        actual_mtime_ms: Option<u128>,
    },
    #[error("invalid frontmatter in {path:?}: {message}")]
    Frontmatter { path: PathBuf, message: String },
    #[error("io error on {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl From<ConfigError> for DefinitionsError {
    fn from(value: ConfigError) -> Self {
        match value {
            ConfigError::PathNotAllowed { path, reason } => {
                DefinitionsError::PathNotAllowed { path, reason }
            }
            ConfigError::Io { path, source } => DefinitionsError::Io { path, source },
            other => DefinitionsError::Frontmatter {
                path: PathBuf::new(),
                message: other.to_string(),
            },
        }
    }
}

impl Serialize for DefinitionsError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut state = serializer.serialize_struct("DefinitionsError", 6)?;
        state.serialize_field("message", &self.to_string())?;
        match self {
            DefinitionsError::PathNotAllowed { path, reason } => {
                state.serialize_field("kind", "path_not_allowed")?;
                state.serialize_field("path", path)?;
                state.serialize_field("reason", reason)?;
            }
            DefinitionsError::ScopeRootUnresolved => {
                state.serialize_field("kind", "scope_root_unresolved")?;
            }
            DefinitionsError::RevisionConflict {
                path,
                expected_revision,
                actual_revision,
                actual_mtime_ms,
            } => {
                state.serialize_field("kind", "revision_conflict")?;
                state.serialize_field("path", path)?;
                state.serialize_field("expected_revision", expected_revision)?;
                state.serialize_field("actual_revision", actual_revision)?;
                state.serialize_field("actual_mtime_ms", actual_mtime_ms)?;
            }
            DefinitionsError::Frontmatter { path, message } => {
                state.serialize_field("kind", "frontmatter")?;
                state.serialize_field("path", path)?;
                state.serialize_field("message", message)?;
            }
            DefinitionsError::Io { path, source } => {
                state.serialize_field("kind", "io")?;
                state.serialize_field("path", path)?;
                state.serialize_field("source", &source.to_string())?;
            }
        }
        state.end()
    }
}

#[derive(Debug, Serialize)]
pub struct AgentFile {
    pub path: PathBuf,
    pub name: String,
    /// Frontmatter exposed to the frontend as JSON (since IPC uses serde_json
    /// natively). For Markdown files this is the YAML frontmatter; for JSON
    /// files this is the entire file contents. Unknown keys round-trip
    /// cleanly in both directions.
    pub frontmatter: JsonValue,
    /// Markdown body that follows the frontmatter delimiter. For JSON-format
    /// agent files this is always the empty string — the prompt lives in
    /// `frontmatter.prompt` instead of in a separate body block.
    pub body: String,
    pub raw: String,
    pub revision: Option<String>,
    pub mtime_ms: Option<u128>,
    /// Discriminator so the frontend can render the right edit affordances
    /// (no body textarea for JSON) and so the backend can re-emit the file
    /// in its original format on write.
    pub format: AgentFileFormat,
}

/// `CommandFile` mirrors `AgentFile` exactly so the frontend can use the
/// same merge/diff machinery for both kinds.
#[derive(Debug, Serialize)]
pub struct CommandFile {
    pub path: PathBuf,
    pub name: String,
    pub frontmatter: JsonValue,
    pub body: String,
    pub raw: String,
    pub revision: Option<String>,
    pub mtime_ms: Option<u128>,
}

/// Result of [`write_agent_file`] / [`write_command_file`]. Used for both
/// kinds since the on-disk semantics are identical.
#[derive(Debug, Serialize)]
pub struct WriteDefinitionResult {
    pub path: PathBuf,
    pub revision: String,
    pub mtime_ms: Option<u128>,
    pub backup_path: Option<PathBuf>,
}

/// Backwards-compatible alias for tests / callers that still reference the
/// pre-refactor name.
#[allow(dead_code)]
pub type WriteAgentResult = WriteDefinitionResult;

fn map_io(path: PathBuf) -> impl FnOnce(std::io::Error) -> DefinitionsError {
    move |source| DefinitionsError::Io { path, source }
}

fn metadata_mtime_ms(metadata: &fs::Metadata) -> Option<u128> {
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis())
}

fn revision_for(raw: &[u8], metadata: &fs::Metadata) -> (String, Option<u128>) {
    let mtime_ms = metadata_mtime_ms(metadata);
    let checksum = raw.iter().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    (
        format!(
            "mtime:{}:len:{}:fnv64:{:016x}",
            mtime_ms.unwrap_or_default(),
            metadata.len(),
            checksum
        ),
        mtime_ms,
    )
}

/// Resolve the root directory under which `.opencode/{agent[s]|command[s]}/`
/// lives for the given target.
///
/// - Global: the XDG opencode dir itself, e.g. `~/.config/opencode`. The
///   files live directly in `<that>/{agent[s]|command[s]}/*.md`.
/// - Project: the project root. Files live in
///   `<project>/.opencode/{agent[s]|command[s]}/*.md`.
pub fn scope_root(target: ConfigTarget, cwd: Option<&PathBuf>) -> Option<PathBuf> {
    match target {
        ConfigTarget::Global => xdg_config_home().map(|base| base.join(CONFIG_DIR_NAME)),
        ConfigTarget::Project => cwd.cloned(),
    }
}

/// Where `.opencode` lives for a given target. For project scope this is
/// `<cwd>/.opencode`. For global scope we treat the XDG opencode dir as the
/// `.opencode` analog (no nested `.opencode`).
pub fn opencode_dir(target: ConfigTarget, cwd: Option<&PathBuf>) -> Option<PathBuf> {
    match target {
        ConfigTarget::Global => scope_root(target, cwd),
        ConfigTarget::Project => scope_root(target, cwd).map(|p| p.join(PROJECT_OPENCODE_DIR)),
    }
}

/// Generic validator for definition files (agents or commands). Validates
/// that `path` is a permissible location:
///   - filename has an allowed extension for this kind (agents: `.md` or
///     `.json`; commands: `.md`) and the stem is a non-empty plain
///     identifier
///   - parent directory is one of the allowed dirs for `kind`
///     (agent[s] or command[s]) under either the XDG opencode root or a
///     managed project root
///   - no part of the path between root and the file is a symlink
pub fn ensure_allowed_definition_file(
    path: &Path,
    project_roots: &[PathBuf],
    kind: DefinitionKind,
) -> Result<(), DefinitionsError> {
    let file_stem_ok = path
        .file_stem()
        .and_then(|name| name.to_str())
        .map(|stem| !stem.is_empty() && !stem.starts_with('.'))
        .unwrap_or(false);
    let extension_ok = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            kind.allowed_extensions().contains(&lower.as_str())
        })
        .unwrap_or(false);
    if !file_stem_ok || !extension_ok {
        return Err(DefinitionsError::PathNotAllowed {
            path: path.to_path_buf(),
            reason: kind.extension_reason(),
        });
    }

    let parent = path.parent().ok_or(DefinitionsError::PathNotAllowed {
        path: path.to_path_buf(),
        reason: "path has no parent directory",
    })?;
    let parent_dir_name = parent
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    if !kind.dirs().contains(&parent_dir_name) {
        return Err(DefinitionsError::PathNotAllowed {
            path: path.to_path_buf(),
            reason: kind.parent_reason(),
        });
    }

    let canonical_path = canonicalize_with_missing_tail(path);
    let canonical_roots = canonical_allowed_roots(project_roots);

    let inside_root = canonical_roots
        .iter()
        .find(|root| canonical_path.starts_with(root))
        .ok_or(DefinitionsError::PathNotAllowed {
            path: path.to_path_buf(),
            reason: "path is outside allowed roots",
        })?;

    // Walk the path between the (canonical) root and the file itself,
    // rejecting any directory that is a symlink. This catches things like
    // `<root>/.opencode/agent` being a symlink that points elsewhere — the
    // file would still resolve under the canonical root via the symlink
    // target, which is exactly the redirection we want to refuse.
    reject_symlinks_up_to_root(parent, inside_root).map_err(|reason| {
        DefinitionsError::PathNotAllowed {
            path: path.to_path_buf(),
            reason,
        }
    })?;

    Ok(())
}

/// Backwards-compatible wrapper kept for callers that only deal with agent
/// files. Not used outside tests today, but exposed to keep the symmetry
/// with `ensure_allowed_command_file` and to give external callers a stable
/// kind-specific entry point.
#[allow(dead_code)]
pub fn ensure_allowed_agent_file(
    path: &Path,
    project_roots: &[PathBuf],
) -> Result<(), DefinitionsError> {
    ensure_allowed_definition_file(path, project_roots, DefinitionKind::Agent)
}

/// Mirror of [`ensure_allowed_agent_file`] for command files.
#[allow(dead_code)]
pub fn ensure_allowed_command_file(
    path: &Path,
    project_roots: &[PathBuf],
) -> Result<(), DefinitionsError> {
    ensure_allowed_definition_file(path, project_roots, DefinitionKind::Command)
}

/// Generic Markdown-with-YAML-frontmatter parser. Returns `(frontmatter,
/// body)` where the frontmatter is a YAML mapping (possibly empty) and the
/// body is the Markdown text that follows the closing `---` (or the whole
/// file if no frontmatter delimiter is present).
pub fn parse_md_with_frontmatter(raw: &str) -> Result<(YamlValue, String), String> {
    // Empty file -> empty mapping + empty body.
    if raw.is_empty() {
        return Ok((
            YamlValue::Mapping(serde_yaml_ng::Mapping::new()),
            String::new(),
        ));
    }

    // The frontmatter delimiter must be the very first line, optionally
    // preceded by a UTF-8 BOM. We tolerate trailing CR (\r) for CRLF files.
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut lines = trimmed.split_inclusive('\n');
    let first = lines.next().unwrap_or("");
    let first_trim = first.trim_end_matches(['\r', '\n']);
    if first_trim != "---" {
        // No frontmatter: whole file is body.
        return Ok((
            YamlValue::Mapping(serde_yaml_ng::Mapping::new()),
            trimmed.to_string(),
        ));
    }

    let mut yaml_raw = String::new();
    let mut found_close = false;
    let mut consumed = first.len();
    for line in lines {
        consumed += line.len();
        let line_trim = line.trim_end_matches(['\r', '\n']);
        if line_trim == "---" || line_trim == "..." {
            found_close = true;
            break;
        }
        yaml_raw.push_str(line);
    }
    if !found_close {
        return Err("frontmatter is missing its closing `---` delimiter".to_string());
    }

    let body = trimmed[consumed..].to_string();

    let yaml: YamlValue = if yaml_raw.trim().is_empty() {
        YamlValue::Mapping(serde_yaml_ng::Mapping::new())
    } else {
        serde_yaml_ng::from_str(&yaml_raw).map_err(|e| format!("invalid YAML frontmatter: {e}"))?
    };

    if !yaml.is_mapping() {
        return Err("frontmatter must be a YAML mapping".to_string());
    }

    Ok((yaml, body))
}

fn yaml_to_json(value: YamlValue) -> JsonValue {
    serde_json::to_value(&value).unwrap_or(JsonValue::Null)
}

fn json_to_yaml(value: &JsonValue) -> Result<YamlValue, String> {
    serde_yaml_ng::to_value(value).map_err(|e| format!("could not encode frontmatter as YAML: {e}"))
}

/// Generic Markdown-with-YAML-frontmatter emitter. Always produces a
/// canonical `---\n<yaml>\n---\n\n<body>` shape.
pub fn emit_md_with_frontmatter(frontmatter: &YamlValue, body: &str) -> Result<String, String> {
    if !frontmatter.is_mapping() {
        return Err("frontmatter must be a YAML mapping".to_string());
    }
    let yaml_str = serde_yaml_ng::to_string(frontmatter)
        .map_err(|e| format!("could not serialize frontmatter: {e}"))?;
    let mut out = String::with_capacity(yaml_str.len() + body.len() + 8);
    out.push_str("---\n");
    // serde_yaml_ng emits a trailing newline already; drop redundant blank line.
    out.push_str(yaml_str.trim_end_matches('\n'));
    out.push('\n');
    out.push_str("---\n");
    if !body.is_empty() {
        // Preserve a single newline gap if body doesn't already start with one.
        if !body.starts_with('\n') {
            out.push('\n');
        }
        out.push_str(body);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(out)
}

/// Read a definition file and return the parsed pieces. The struct shape is
/// the same for agents and commands, so callers re-pack it into either
/// `AgentFile` or `CommandFile`.
struct ParsedDefinition {
    path: PathBuf,
    name: String,
    frontmatter: JsonValue,
    body: String,
    raw: String,
    revision: Option<String>,
    mtime_ms: Option<u128>,
}

fn read_definition_at(path: &Path) -> Result<ParsedDefinition, DefinitionsError> {
    let raw_bytes = fs::read(path).map_err(map_io(path.to_path_buf()))?;
    let metadata = fs::metadata(path).map_err(map_io(path.to_path_buf()))?;
    let raw = String::from_utf8(raw_bytes.clone()).map_err(|source| DefinitionsError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
    })?;
    let (rev, mtime) = revision_for(&raw_bytes, &metadata);
    let (frontmatter_yaml, body) =
        parse_md_with_frontmatter(&raw).map_err(|message| DefinitionsError::Frontmatter {
            path: path.to_path_buf(),
            message,
        })?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    Ok(ParsedDefinition {
        path: path.to_path_buf(),
        name,
        frontmatter: yaml_to_json(frontmatter_yaml),
        body,
        raw,
        revision: Some(rev),
        mtime_ms: mtime,
    })
}

/// Parse a JSON-format agent file. The whole file is a single JSON object
/// matching the shape of an entry in `opencode.json`'s `agent` map; the
/// `body` of the resulting `AgentFile` is always empty since `prompt`
/// lives inside the JSON object itself.
fn read_agent_json_at(path: &Path) -> Result<AgentFile, DefinitionsError> {
    let raw_bytes = fs::read(path).map_err(map_io(path.to_path_buf()))?;
    let metadata = fs::metadata(path).map_err(map_io(path.to_path_buf()))?;
    let raw = String::from_utf8(raw_bytes.clone()).map_err(|source| DefinitionsError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
    })?;
    let (rev, mtime) = revision_for(&raw_bytes, &metadata);
    // Empty file is treated as an empty object so a freshly-touched file
    // is editable rather than blocking on a parse error.
    let frontmatter: JsonValue = if raw.trim().is_empty() {
        JsonValue::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(&raw).map_err(|e| DefinitionsError::Frontmatter {
            path: path.to_path_buf(),
            message: format!("invalid JSON: {e}"),
        })?
    };
    if !frontmatter.is_object() {
        return Err(DefinitionsError::Frontmatter {
            path: path.to_path_buf(),
            message: "agent JSON file must contain a single JSON object at the top level"
                .to_string(),
        });
    }
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    Ok(AgentFile {
        path: path.to_path_buf(),
        name,
        frontmatter,
        body: String::new(),
        raw,
        revision: Some(rev),
        mtime_ms: mtime,
        format: AgentFileFormat::Json,
    })
}

fn read_agent_at(path: &Path) -> Result<AgentFile, DefinitionsError> {
    match AgentFileFormat::from_path(path)? {
        AgentFileFormat::Json => read_agent_json_at(path),
        AgentFileFormat::Md => {
            let p = read_definition_at(path)?;
            Ok(AgentFile {
                path: p.path,
                name: p.name,
                frontmatter: p.frontmatter,
                body: p.body,
                raw: p.raw,
                revision: p.revision,
                mtime_ms: p.mtime_ms,
                format: AgentFileFormat::Md,
            })
        }
    }
}

fn read_command_at(path: &Path) -> Result<CommandFile, DefinitionsError> {
    let p = read_definition_at(path)?;
    Ok(CommandFile {
        path: p.path,
        name: p.name,
        frontmatter: p.frontmatter,
        body: p.body,
        raw: p.raw,
        revision: p.revision,
        mtime_ms: p.mtime_ms,
    })
}

/// Generic directory scan for definition files. Used by both
/// [`list_agent_files`] and [`list_command_files`].
fn list_definition_files<T, F>(
    target: ConfigTarget,
    cwd: Option<&PathBuf>,
    project_roots: &[PathBuf],
    kind: DefinitionKind,
    mut read: F,
) -> Result<Vec<T>, DefinitionsError>
where
    F: FnMut(&Path) -> Result<T, DefinitionsError>,
    T: NamedDefinition,
{
    let opencode = opencode_dir(target, cwd).ok_or(DefinitionsError::ScopeRootUnresolved)?;
    let mut results: Vec<T> = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    for dir_name in kind.dirs() {
        let dir = opencode.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n,
                None => continue,
            };
            if name.starts_with('.') {
                continue;
            }
            let extension_ok = path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| {
                    let lower = ext.to_ascii_lowercase();
                    kind.allowed_extensions().contains(&lower.as_str())
                })
                .unwrap_or(false);
            if !extension_ok {
                continue;
            }
            // Validate before reading so a hostile symlink can't escape.
            if ensure_allowed_definition_file(&path, project_roots, kind).is_err() {
                continue;
            }
            let canonical = canonicalize_with_missing_tail(&path);
            if !seen_paths.insert(canonical) {
                continue;
            }
            match read(&path) {
                Ok(parsed) => results.push(parsed),
                Err(_) => continue,
            }
        }
    }

    results.sort_by(|a, b| a.def_name().cmp(b.def_name()));
    Ok(results)
}

/// Tiny trait so the generic `list_definition_files` can sort by `name`.
trait NamedDefinition {
    fn def_name(&self) -> &str;
}

impl NamedDefinition for AgentFile {
    fn def_name(&self) -> &str {
        &self.name
    }
}

impl NamedDefinition for CommandFile {
    fn def_name(&self) -> &str {
        &self.name
    }
}

/// Scan `<scope_root>/.opencode/agent[s]/*.md` (project) or
/// `<xdg>/opencode/agent[s]/*.md` (global) and return the parsed agents.
/// Hidden files (leading `.`) and non-`.md` files are skipped.
pub fn list_agent_files(
    target: ConfigTarget,
    cwd: Option<&PathBuf>,
    project_roots: &[PathBuf],
) -> Result<Vec<AgentFile>, DefinitionsError> {
    list_definition_files(
        target,
        cwd,
        project_roots,
        DefinitionKind::Agent,
        read_agent_at,
    )
}

/// Scan `<scope_root>/.opencode/command[s]/*.md` (project) or
/// `<xdg>/opencode/command[s]/*.md` (global) and return the parsed commands.
/// Hidden files (leading `.`) and non-`.md` files are skipped.
pub fn list_command_files(
    target: ConfigTarget,
    cwd: Option<&PathBuf>,
    project_roots: &[PathBuf],
) -> Result<Vec<CommandFile>, DefinitionsError> {
    list_definition_files(
        target,
        cwd,
        project_roots,
        DefinitionKind::Command,
        read_command_at,
    )
}

pub fn read_agent_file(
    path: PathBuf,
    project_roots: &[PathBuf],
) -> Result<AgentFile, DefinitionsError> {
    ensure_allowed_definition_file(&path, project_roots, DefinitionKind::Agent)?;
    if !path.exists() {
        return Err(DefinitionsError::Io {
            path: path.clone(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "file does not exist"),
        });
    }
    read_agent_at(&path)
}

pub fn read_command_file(
    path: PathBuf,
    project_roots: &[PathBuf],
) -> Result<CommandFile, DefinitionsError> {
    ensure_allowed_definition_file(&path, project_roots, DefinitionKind::Command)?;
    if !path.exists() {
        return Err(DefinitionsError::Io {
            path: path.clone(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "file does not exist"),
        });
    }
    read_command_at(&path)
}

fn current_revision(path: &Path) -> Result<(Option<String>, Option<u128>), DefinitionsError> {
    if !path.exists() {
        return Ok((None, None));
    }
    let raw = fs::read(path).map_err(map_io(path.to_path_buf()))?;
    let metadata = fs::metadata(path).map_err(map_io(path.to_path_buf()))?;
    let (rev, mtime) = revision_for(&raw, &metadata);
    Ok((Some(rev), mtime))
}

/// Atomically write `serialized` to `path`, observing the optimistic
/// concurrency contract (`expected_revision` must match the file's current
/// revision) and keeping a `.bak` copy of any previous version.
///
/// `tmp_extension` is appended to the existing extension (e.g.
/// `"md"` + `"tmp"` -> `"md.tmp"`) so the temp file lives next to the
/// destination on the same filesystem. `fallback_filename` is only used
/// to construct the backup path on the (very unlikely) edge case that
/// `path.file_name()` is non-UTF-8.
fn atomic_write_with_revision_check(
    path: &Path,
    serialized: &[u8],
    expected_revision: Option<String>,
    fallback_filename: &str,
) -> Result<(WriteDefinitionResult, ()), DefinitionsError> {
    let (current_rev, current_mtime) = current_revision(path)?;
    if current_rev != expected_revision {
        return Err(DefinitionsError::RevisionConflict {
            path: path.to_path_buf(),
            expected_revision,
            actual_revision: current_rev,
            actual_mtime_ms: current_mtime,
        });
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(map_io(parent.to_path_buf()))?;
    }

    let backup_path = if path.exists() {
        let backup = path.with_file_name(format!(
            "{}.bak",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(fallback_filename)
        ));
        fs::copy(path, &backup).map_err(map_io(backup.clone()))?;
        Some(backup)
    } else {
        None
    };

    // Append `.tmp` to whatever extension the destination already has so
    // the temp file lives on the same filesystem and the original
    // extension (`.md` vs `.json`) is preserved on rename.
    let existing_ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let tmp = if existing_ext.is_empty() {
        path.with_extension("tmp")
    } else {
        path.with_extension(format!("{existing_ext}.tmp"))
    };
    {
        let mut file = fs::File::create(&tmp).map_err(map_io(tmp.clone()))?;
        file.write_all(serialized).map_err(map_io(tmp.clone()))?;
        file.sync_all().map_err(map_io(tmp.clone()))?;
    }
    fs::rename(&tmp, path).map_err(map_io(path.to_path_buf()))?;

    let (rev, mtime) = current_revision(path)?;
    Ok((
        WriteDefinitionResult {
            path: path.to_path_buf(),
            revision: rev.unwrap_or_default(),
            mtime_ms: mtime,
            backup_path,
        },
        (),
    ))
}

/// Shared Markdown writer for both agents and commands. Validates the
/// path, ensures the frontmatter is an object, then atomically writes the
/// rendered Markdown.
fn write_definition_md_file(
    path: PathBuf,
    frontmatter: &JsonValue,
    body: &str,
    expected_revision: Option<String>,
    project_roots: &[PathBuf],
    kind: DefinitionKind,
    fallback_filename: &str,
) -> Result<WriteDefinitionResult, DefinitionsError> {
    ensure_allowed_definition_file(&path, project_roots, kind)?;

    if !frontmatter.is_object() {
        return Err(DefinitionsError::Frontmatter {
            path: path.clone(),
            message: "frontmatter must be an object/mapping".to_string(),
        });
    }

    let yaml = json_to_yaml(frontmatter).map_err(|message| DefinitionsError::Frontmatter {
        path: path.clone(),
        message,
    })?;
    let serialized =
        emit_md_with_frontmatter(&yaml, body).map_err(|message| DefinitionsError::Frontmatter {
            path: path.clone(),
            message,
        })?;

    let (result, _) = atomic_write_with_revision_check(
        &path,
        serialized.as_bytes(),
        expected_revision,
        fallback_filename,
    )?;
    Ok(result)
}

/// Write a JSON-format agent file. Serializes `frontmatter` as pretty
/// JSON (2-space indent, trailing newline) and re-uses the same atomic
/// write + revision-check + `.bak` backup machinery as the Markdown
/// writer. Unknown fields round-trip cleanly because we serialize the
/// `serde_json::Value` we received without any field-list filtering.
fn write_agent_json_file(
    path: PathBuf,
    frontmatter: &JsonValue,
    expected_revision: Option<String>,
    project_roots: &[PathBuf],
) -> Result<WriteDefinitionResult, DefinitionsError> {
    ensure_allowed_definition_file(&path, project_roots, DefinitionKind::Agent)?;

    if !frontmatter.is_object() {
        return Err(DefinitionsError::Frontmatter {
            path: path.clone(),
            message: "agent JSON file body must be a JSON object".to_string(),
        });
    }

    let mut serialized =
        serde_json::to_string_pretty(frontmatter).map_err(|e| DefinitionsError::Frontmatter {
            path: path.clone(),
            message: format!("could not serialize agent JSON: {e}"),
        })?;
    if !serialized.ends_with('\n') {
        serialized.push('\n');
    }

    let (result, _) = atomic_write_with_revision_check(
        &path,
        serialized.as_bytes(),
        expected_revision,
        "agent.json",
    )?;
    Ok(result)
}

/// Write an agent file. Format is inferred from the path's extension
/// (`.md` -> Markdown with YAML frontmatter, `.json` -> JSON object).
/// Inferring from the extension means there's a single source of truth
/// (the path the caller already chose) and no way for the format flag
/// and the on-disk filename to drift apart.
///
/// Markdown writes use `frontmatter` for the YAML block and `body` for
/// the prompt. JSON writes ignore `body` (the prompt lives inside
/// `frontmatter.prompt` for this format); a non-empty `body` is
/// rejected with a `Frontmatter` error so the frontend doesn't silently
/// drop user input.
pub fn write_agent_file(
    path: PathBuf,
    frontmatter: &JsonValue,
    body: &str,
    expected_revision: Option<String>,
    project_roots: &[PathBuf],
) -> Result<WriteDefinitionResult, DefinitionsError> {
    let format = AgentFileFormat::from_path(&path)?;
    match format {
        AgentFileFormat::Md => write_definition_md_file(
            path,
            frontmatter,
            body,
            expected_revision,
            project_roots,
            DefinitionKind::Agent,
            "agent.md",
        ),
        AgentFileFormat::Json => {
            if !body.is_empty() {
                return Err(DefinitionsError::Frontmatter {
                    path,
                    message: "JSON agent files have no separate body — set `prompt` inside the JSON object instead"
                        .to_string(),
                });
            }
            write_agent_json_file(path, frontmatter, expected_revision, project_roots)
        }
    }
}

pub fn write_command_file(
    path: PathBuf,
    frontmatter: &JsonValue,
    body: &str,
    expected_revision: Option<String>,
    project_roots: &[PathBuf],
) -> Result<WriteDefinitionResult, DefinitionsError> {
    write_definition_md_file(
        path,
        frontmatter,
        body,
        expected_revision,
        project_roots,
        DefinitionKind::Command,
        "command.md",
    )
}

fn delete_definition_file(
    path: PathBuf,
    project_roots: &[PathBuf],
    kind: DefinitionKind,
    fallback_filename: &str,
) -> Result<(), DefinitionsError> {
    ensure_allowed_definition_file(&path, project_roots, kind)?;
    if !path.exists() {
        return Ok(());
    }
    // Save a backup before unlinking so accidental deletes are recoverable.
    let backup = path.with_file_name(format!(
        "{}.bak",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(fallback_filename)
    ));
    let _ = fs::copy(&path, &backup);
    fs::remove_file(&path).map_err(map_io(path.clone()))?;
    Ok(())
}

pub fn delete_agent_file(path: PathBuf, project_roots: &[PathBuf]) -> Result<(), DefinitionsError> {
    delete_definition_file(path, project_roots, DefinitionKind::Agent, "agent.md")
}

pub fn delete_command_file(
    path: PathBuf,
    project_roots: &[PathBuf],
) -> Result<(), DefinitionsError> {
    delete_definition_file(path, project_roots, DefinitionKind::Command, "command.md")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn agent_dir(dir: &TempDir) -> PathBuf {
        dir.path().join(".opencode").join("agent")
    }

    fn agents_dir(dir: &TempDir) -> PathBuf {
        dir.path().join(".opencode").join("agents")
    }

    fn command_dir(dir: &TempDir) -> PathBuf {
        dir.path().join(".opencode").join("command")
    }

    fn commands_dir(dir: &TempDir) -> PathBuf {
        dir.path().join(".opencode").join("commands")
    }

    fn project_roots(dir: &TempDir) -> Vec<PathBuf> {
        vec![dir.path().to_path_buf()]
    }

    fn agent_file(dir: &TempDir, name: &str) -> PathBuf {
        agent_dir(dir).join(format!("{name}.md"))
    }

    fn command_file(dir: &TempDir, name: &str) -> PathBuf {
        command_dir(dir).join(format!("{name}.md"))
    }

    #[test]
    fn split_frontmatter_separates_yaml_and_body() {
        let raw = "---\nfoo: bar\nlist:\n  - 1\n  - 2\n---\nHello body\n";
        let (front, body) = parse_md_with_frontmatter(raw).unwrap();
        assert!(front.is_mapping());
        assert_eq!(body, "Hello body\n");
    }

    #[test]
    fn split_frontmatter_handles_missing_close() {
        let raw = "---\nfoo: bar\n";
        let err = parse_md_with_frontmatter(raw).unwrap_err();
        assert!(err.contains("missing its closing"));
    }

    #[test]
    fn split_frontmatter_treats_no_delimiter_as_pure_body() {
        let raw = "no frontmatter here\n";
        let (front, body) = parse_md_with_frontmatter(raw).unwrap();
        assert!(front.as_mapping().unwrap().is_empty());
        assert_eq!(body, raw);
    }

    #[test]
    fn render_round_trip_preserves_unknown_fields() {
        let raw = "---\ndescription: x\nweird_unknown: 42\nnested:\n  a: 1\n  b: [1, 2]\n---\nbody text\n";
        let (front, body) = parse_md_with_frontmatter(raw).unwrap();
        let rendered = emit_md_with_frontmatter(&front, &body).unwrap();
        let (front2, body2) = parse_md_with_frontmatter(&rendered).unwrap();
        assert_eq!(front, front2);
        assert_eq!(body2.trim(), "body text");
    }

    fn write_initial_agent(dir: &TempDir, name: &str, raw: &str) -> PathBuf {
        let path = agent_file(dir, name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, raw).unwrap();
        path
    }

    fn write_initial_command(dir: &TempDir, name: &str, raw: &str) -> PathBuf {
        let path = command_file(dir, name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, raw).unwrap();
        path
    }

    #[test]
    fn list_agent_files_finds_singular_dir() {
        let dir = TempDir::new().unwrap();
        write_initial_agent(
            &dir,
            "review",
            "---\ndescription: Reviewer\nmode: subagent\n---\nYou are a reviewer.\n",
        );
        let agents = list_agent_files(
            ConfigTarget::Project,
            Some(&dir.path().to_path_buf()),
            &project_roots(&dir),
        )
        .unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].name, "review");
        assert_eq!(agents[0].body.trim(), "You are a reviewer.");
        assert_eq!(
            agents[0].frontmatter.get("description").unwrap().as_str(),
            Some("Reviewer")
        );
    }

    #[test]
    fn list_agent_files_finds_plural_dir() {
        let dir = TempDir::new().unwrap();
        let path = agents_dir(&dir).join("planner.md");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "---\ndescription: Planner\n---\nPlan things.\n").unwrap();
        let agents = list_agent_files(
            ConfigTarget::Project,
            Some(&dir.path().to_path_buf()),
            &project_roots(&dir),
        )
        .unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].name, "planner");
    }

    #[test]
    fn list_agent_files_skips_dotfiles_and_non_md() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(agent_dir(&dir)).unwrap();
        fs::write(agent_dir(&dir).join(".hidden.md"), "---\n---\nx").unwrap();
        fs::write(agent_dir(&dir).join("notes.txt"), "no").unwrap();
        write_initial_agent(&dir, "ok", "---\n---\nbody\n");
        let agents = list_agent_files(
            ConfigTarget::Project,
            Some(&dir.path().to_path_buf()),
            &project_roots(&dir),
        )
        .unwrap();
        let names: Vec<_> = agents.iter().map(|a| a.name.clone()).collect();
        assert_eq!(names, vec!["ok"]);
    }

    #[test]
    fn write_then_read_round_trip_preserves_unknown_fields() {
        let dir = TempDir::new().unwrap();
        let path = agent_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let frontmatter = json!({
            "description": "Reviews PRs",
            "mode": "subagent",
            "weird_unknown": [1, 2, "three"],
            "nested": { "a": 1, "b": "two" }
        });
        write_agent_file(
            path.clone(),
            &frontmatter,
            "Body content here.\n",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        let loaded = read_agent_file(path.clone(), &project_roots(&dir)).unwrap();
        assert_eq!(loaded.frontmatter, frontmatter);
        assert_eq!(loaded.body.trim(), "Body content here.");
    }

    #[test]
    fn write_with_stale_revision_returns_conflict() {
        let dir = TempDir::new().unwrap();
        let path = agent_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_agent_file(
            path.clone(),
            &json!({"description": "v1"}),
            "first",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        let stale: Option<String> = Some("not-the-real-revision".into());
        let err = write_agent_file(
            path.clone(),
            &json!({"description": "v2"}),
            "second",
            stale,
            &project_roots(&dir),
        )
        .unwrap_err();
        assert!(matches!(err, DefinitionsError::RevisionConflict { .. }));
    }

    #[test]
    fn write_existing_agent_creates_backup() {
        let dir = TempDir::new().unwrap();
        let path = agent_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_agent_file(
            path.clone(),
            &json!({"description": "v1"}),
            "first",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        let revision = read_agent_file(path.clone(), &project_roots(&dir))
            .unwrap()
            .revision;
        let result = write_agent_file(
            path.clone(),
            &json!({"description": "v2"}),
            "second",
            revision,
            &project_roots(&dir),
        )
        .unwrap();
        let backup = result.backup_path.expect("backup should exist");
        assert!(backup.exists());
        assert!(fs::read_to_string(&backup).unwrap().contains("v1"));
    }

    #[test]
    fn write_rejects_path_outside_agent_dir() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("evil.md");
        let err = write_agent_file(path, &json!({}), "x", None, &project_roots(&dir)).unwrap_err();
        match err {
            DefinitionsError::PathNotAllowed { reason, .. } => {
                assert!(reason.contains("agent"));
            }
            other => panic!("expected PathNotAllowed, got {other:?}"),
        }
    }

    #[test]
    fn write_rejects_nested_subdir_inside_agent_dir() {
        let dir = TempDir::new().unwrap();
        // The parent must be exactly ".opencode/agent" or "agents", not a
        // grandchild like ".opencode/agent/sub/foo.md".
        let path = agent_dir(&dir).join("sub").join("evil.md");
        let err = write_agent_file(path, &json!({}), "x", None, &project_roots(&dir)).unwrap_err();
        assert!(matches!(err, DefinitionsError::PathNotAllowed { .. }));
    }

    #[test]
    fn write_rejects_dotfile_stem() {
        let dir = TempDir::new().unwrap();
        let path = agent_dir(&dir).join(".secret.md");
        let err = write_agent_file(path, &json!({}), "x", None, &project_roots(&dir)).unwrap_err();
        assert!(matches!(err, DefinitionsError::PathNotAllowed { .. }));
    }

    #[test]
    fn write_rejects_non_object_frontmatter() {
        let dir = TempDir::new().unwrap();
        let path = agent_file(&dir, "broken");
        let err =
            write_agent_file(path, &json!([1, 2, 3]), "x", None, &project_roots(&dir)).unwrap_err();
        assert!(matches!(err, DefinitionsError::Frontmatter { .. }));
    }

    #[test]
    #[cfg(unix)]
    fn ensure_allowed_rejects_symlinked_agent_dir() {
        let dir = TempDir::new().unwrap();
        let real = dir.path().join("real_agents");
        fs::create_dir_all(&real).unwrap();
        let opencode = dir.path().join(".opencode");
        fs::create_dir_all(&opencode).unwrap();
        let link = opencode.join("agent");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let path = link.join("foo.md");
        let err = ensure_allowed_agent_file(&path, &project_roots(&dir)).unwrap_err();
        assert!(matches!(err, DefinitionsError::PathNotAllowed { .. }));
    }

    #[test]
    fn delete_agent_removes_file() {
        let dir = TempDir::new().unwrap();
        let path = agent_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_agent_file(
            path.clone(),
            &json!({"description": "v1"}),
            "first",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        delete_agent_file(path.clone(), &project_roots(&dir)).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn delete_missing_agent_is_ok() {
        let dir = TempDir::new().unwrap();
        let path = agent_file(&dir, "absent");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        delete_agent_file(path, &project_roots(&dir)).unwrap();
    }

    #[test]
    fn descendant_path_under_managed_root_is_allowed() {
        // Regression test: ensure_allowed_agent_file accepts files at
        // <managed_root>/.opencode/agent/foo.md — i.e. the descendant case
        // that the original opencode.json validator did not need.
        let dir = TempDir::new().unwrap();
        let path = agent_file(&dir, "ok");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        ensure_allowed_agent_file(&path, &project_roots(&dir)).unwrap();
    }

    // -- Command-file tests ---------------------------------------------------

    #[test]
    fn list_command_files_finds_singular_dir() {
        let dir = TempDir::new().unwrap();
        write_initial_command(
            &dir,
            "build",
            "---\ndescription: Run the build\nagent: build\n---\nRun pnpm build.\n",
        );
        let commands = list_command_files(
            ConfigTarget::Project,
            Some(&dir.path().to_path_buf()),
            &project_roots(&dir),
        )
        .unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].name, "build");
        assert_eq!(commands[0].body.trim(), "Run pnpm build.");
        assert_eq!(
            commands[0].frontmatter.get("agent").unwrap().as_str(),
            Some("build"),
        );
    }

    #[test]
    fn list_command_files_finds_plural_dir() {
        let dir = TempDir::new().unwrap();
        let path = commands_dir(&dir).join("test.md");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "---\ndescription: Run tests\n---\nRun pnpm test.\n").unwrap();
        let commands = list_command_files(
            ConfigTarget::Project,
            Some(&dir.path().to_path_buf()),
            &project_roots(&dir),
        )
        .unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].name, "test");
    }

    #[test]
    fn write_then_read_command_round_trip_preserves_unknown_fields() {
        let dir = TempDir::new().unwrap();
        let path = command_file(&dir, "deploy");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let frontmatter = json!({
            "description": "Deploy the app",
            "agent": "build",
            "subtask": false,
            "weird_unknown": ["a", "b"],
            "nested": { "x": 1 }
        });
        write_command_file(
            path.clone(),
            &frontmatter,
            "pnpm deploy && smoke-test\n",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        let loaded = read_command_file(path.clone(), &project_roots(&dir)).unwrap();
        assert_eq!(loaded.frontmatter, frontmatter);
        assert_eq!(loaded.body.trim(), "pnpm deploy && smoke-test");
    }

    #[test]
    fn write_command_rejects_path_outside_command_dir() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("evil.md");
        let err =
            write_command_file(path, &json!({}), "x", None, &project_roots(&dir)).unwrap_err();
        match err {
            DefinitionsError::PathNotAllowed { reason, .. } => {
                assert!(reason.contains("command"));
            }
            other => panic!("expected PathNotAllowed, got {other:?}"),
        }
    }

    #[test]
    fn write_command_rejects_nested_subdir() {
        let dir = TempDir::new().unwrap();
        let path = command_dir(&dir).join("sub").join("evil.md");
        let err =
            write_command_file(path, &json!({}), "x", None, &project_roots(&dir)).unwrap_err();
        assert!(matches!(err, DefinitionsError::PathNotAllowed { .. }));
    }

    #[test]
    fn descendant_command_path_under_managed_root_is_allowed() {
        let dir = TempDir::new().unwrap();
        let path = command_file(&dir, "ok");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        ensure_allowed_command_file(&path, &project_roots(&dir)).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn ensure_allowed_rejects_symlinked_command_dir() {
        let dir = TempDir::new().unwrap();
        let real = dir.path().join("real_commands");
        fs::create_dir_all(&real).unwrap();
        let opencode = dir.path().join(".opencode");
        fs::create_dir_all(&opencode).unwrap();
        let link = opencode.join("command");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let path = link.join("foo.md");
        let err = ensure_allowed_command_file(&path, &project_roots(&dir)).unwrap_err();
        assert!(matches!(err, DefinitionsError::PathNotAllowed { .. }));
    }

    #[test]
    fn write_command_with_stale_revision_returns_conflict() {
        let dir = TempDir::new().unwrap();
        let path = command_file(&dir, "build");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_command_file(
            path.clone(),
            &json!({"description": "v1"}),
            "first",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        let stale: Option<String> = Some("not-the-real-revision".into());
        let err = write_command_file(
            path.clone(),
            &json!({"description": "v2"}),
            "second",
            stale,
            &project_roots(&dir),
        )
        .unwrap_err();
        assert!(matches!(err, DefinitionsError::RevisionConflict { .. }));
    }

    #[test]
    fn delete_command_removes_file() {
        let dir = TempDir::new().unwrap();
        let path = command_file(&dir, "build");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_command_file(
            path.clone(),
            &json!({"description": "v1"}),
            "first",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        delete_command_file(path.clone(), &project_roots(&dir)).unwrap();
        assert!(!path.exists());
    }

    // -- JSON-format agent files ---------------------------------------------

    fn agent_json_file(dir: &TempDir, name: &str) -> PathBuf {
        agent_dir(dir).join(format!("{name}.json"))
    }

    #[test]
    fn write_then_read_json_agent_round_trip_preserves_unknown_fields() {
        let dir = TempDir::new().unwrap();
        let path = agent_json_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let frontmatter = json!({
            "description": "Reviews PRs",
            "mode": "subagent",
            "model": "anthropic/claude-sonnet-4-5",
            "tools": { "bash": false },
            "prompt": "You are a security reviewer.",
            "weird_unknown": [1, "two", { "deep": true }],
        });
        let result =
            write_agent_file(path.clone(), &frontmatter, "", None, &project_roots(&dir)).unwrap();
        // The destination path's extension stays `.json` even though the
        // shared writer keeps a temp file next to it.
        assert!(result.path.extension().and_then(|e| e.to_str()) == Some("json"));

        let loaded = read_agent_file(path.clone(), &project_roots(&dir)).unwrap();
        assert_eq!(loaded.format, AgentFileFormat::Json);
        assert_eq!(loaded.body, "");
        assert_eq!(loaded.frontmatter, frontmatter);
        // The raw bytes should be a parseable JSON object on their own.
        let reparsed: serde_json::Value = serde_json::from_str(&loaded.raw).unwrap();
        assert_eq!(reparsed, frontmatter);
    }

    #[test]
    fn list_agent_files_returns_mixed_md_and_json() {
        let dir = TempDir::new().unwrap();
        // Markdown agent.
        write_initial_agent(
            &dir,
            "foo",
            "---\ndescription: md agent\nmode: subagent\n---\nMD body.\n",
        );
        // JSON agent.
        let json_path = agent_json_file(&dir, "bar");
        fs::create_dir_all(json_path.parent().unwrap()).unwrap();
        fs::write(
            &json_path,
            "{\n  \"description\": \"json agent\",\n  \"mode\": \"primary\",\n  \"prompt\": \"hi\"\n}\n",
        )
        .unwrap();

        let agents = list_agent_files(
            ConfigTarget::Project,
            Some(&dir.path().to_path_buf()),
            &project_roots(&dir),
        )
        .unwrap();
        let by_name: std::collections::HashMap<&str, &AgentFile> =
            agents.iter().map(|a| (a.name.as_str(), a)).collect();
        let foo = by_name.get("foo").expect("md agent should be returned");
        let bar = by_name.get("bar").expect("json agent should be returned");
        assert_eq!(foo.format, AgentFileFormat::Md);
        assert_eq!(foo.body.trim(), "MD body.");
        assert_eq!(bar.format, AgentFileFormat::Json);
        assert_eq!(bar.body, "");
        assert_eq!(
            bar.frontmatter.get("description").and_then(|v| v.as_str()),
            Some("json agent")
        );
    }

    #[test]
    fn list_agent_files_surfaces_md_and_json_with_same_name_as_separate_rows() {
        let dir = TempDir::new().unwrap();
        write_initial_agent(&dir, "foo", "---\ndescription: md\n---\nMD body.\n");
        let json_path = agent_json_file(&dir, "foo");
        fs::create_dir_all(json_path.parent().unwrap()).unwrap();
        fs::write(&json_path, "{\"description\": \"json\"}\n").unwrap();

        let agents = list_agent_files(
            ConfigTarget::Project,
            Some(&dir.path().to_path_buf()),
            &project_roots(&dir),
        )
        .unwrap();
        // Both rows are returned; the frontend is responsible for surfacing
        // the conflict to the user.
        assert_eq!(agents.len(), 2);
        let formats: std::collections::HashSet<_> = agents.iter().map(|a| a.format).collect();
        assert!(formats.contains(&AgentFileFormat::Md));
        assert!(formats.contains(&AgentFileFormat::Json));
        for a in &agents {
            assert_eq!(a.name, "foo");
        }
    }

    #[test]
    fn write_json_agent_with_non_object_top_level_is_rejected() {
        let dir = TempDir::new().unwrap();
        let path = agent_json_file(&dir, "broken");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let err =
            write_agent_file(path, &json!([1, 2, 3]), "", None, &project_roots(&dir)).unwrap_err();
        assert!(matches!(err, DefinitionsError::Frontmatter { .. }));
    }

    #[test]
    fn write_json_agent_rejects_non_empty_body() {
        let dir = TempDir::new().unwrap();
        let path = agent_json_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let err = write_agent_file(
            path,
            &json!({ "description": "x" }),
            "this body is invalid for json",
            None,
            &project_roots(&dir),
        )
        .unwrap_err();
        match err {
            DefinitionsError::Frontmatter { message, .. } => {
                assert!(message.contains("no separate body"));
            }
            other => panic!("expected Frontmatter error, got {other:?}"),
        }
    }

    #[test]
    fn write_json_agent_with_stale_revision_returns_conflict() {
        let dir = TempDir::new().unwrap();
        let path = agent_json_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_agent_file(
            path.clone(),
            &json!({"description": "v1"}),
            "",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        let err = write_agent_file(
            path,
            &json!({"description": "v2"}),
            "",
            Some("not-the-real-revision".into()),
            &project_roots(&dir),
        )
        .unwrap_err();
        assert!(matches!(err, DefinitionsError::RevisionConflict { .. }));
    }

    #[test]
    fn write_json_agent_creates_backup_on_overwrite() {
        let dir = TempDir::new().unwrap();
        let path = agent_json_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_agent_file(
            path.clone(),
            &json!({"description": "v1"}),
            "",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        let revision = read_agent_file(path.clone(), &project_roots(&dir))
            .unwrap()
            .revision;
        let result = write_agent_file(
            path.clone(),
            &json!({"description": "v2"}),
            "",
            revision,
            &project_roots(&dir),
        )
        .unwrap();
        let backup = result.backup_path.expect("backup should exist");
        assert!(backup.exists());
        // The backup retains the original `.json` extension (with `.bak`
        // suffix) so it's obvious which format the original used.
        assert!(backup
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.ends_with(".json.bak"))
            .unwrap_or(false));
        assert!(fs::read_to_string(&backup).unwrap().contains("v1"));
    }

    #[test]
    fn delete_json_agent_removes_file() {
        let dir = TempDir::new().unwrap();
        let path = agent_json_file(&dir, "review");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_agent_file(
            path.clone(),
            &json!({"description": "v1"}),
            "",
            None,
            &project_roots(&dir),
        )
        .unwrap();
        delete_agent_file(path.clone(), &project_roots(&dir)).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn ensure_allowed_command_file_rejects_json_extension() {
        // Commands are Markdown-only. A `.opencode/command/foo.json` path
        // must be rejected so we don't half-implement an undocumented
        // variant. (See the OpenCode docs at https://opencode.ai/docs/commands/
        // — only `.md` is mentioned.)
        let dir = TempDir::new().unwrap();
        let path = command_dir(&dir).join("foo.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let err = ensure_allowed_command_file(&path, &project_roots(&dir)).unwrap_err();
        match err {
            DefinitionsError::PathNotAllowed { reason, .. } => {
                assert!(reason.contains(".md"));
            }
            other => panic!("expected PathNotAllowed, got {other:?}"),
        }
    }

    #[test]
    fn read_md_agent_reports_md_format() {
        let dir = TempDir::new().unwrap();
        let path = write_initial_agent(&dir, "review", "---\ndescription: r\n---\nbody\n");
        let loaded = read_agent_file(path, &project_roots(&dir)).unwrap();
        assert_eq!(loaded.format, AgentFileFormat::Md);
    }
}
