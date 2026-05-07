//! File-based definitions for OpenCode (currently agents).
//!
//! OpenCode supports two ways to declare an agent:
//!   1. As a key inside `opencode.json` under `agent.<name>` (handled by
//!      [`crate::config`]).
//!   2. As a standalone Markdown file with YAML frontmatter at
//!      `<scope_root>/.opencode/agent[s]/<name>.md`. The frontmatter holds
//!      the same fields (description, model, tools, mode, …) and the
//!      Markdown body becomes the system prompt.
//!
//! This module reads, writes, and deletes those files atomically with the
//! same revision/mtime conflict-detection scheme used for `opencode.json`,
//! while preserving any unknown frontmatter keys on round-trip.
//!
//! The OpenCode docs say plural directory names (`agents/`) are canonical
//! and singular names (`agent/`) are accepted for backwards compatibility.
//! We scan **both** when listing and accept either when reading/writing.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::ser::SerializeStruct;
use serde::Serialize;
use serde_json::Value as JsonValue;
use serde_yml::Value as YamlValue;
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

#[derive(Debug, Error)]
pub enum DefinitionsError {
    #[error("path is not allowed: {path:?} (reason: {reason})")]
    PathNotAllowed { path: PathBuf, reason: &'static str },
    #[error("scope root could not be resolved")]
    ScopeRootUnresolved,
    #[error("agent file was modified externally: expected {expected_revision:?}, actual {actual_revision:?}")]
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
    /// natively). YAML scalars/sequences/maps round-trip cleanly through this.
    pub frontmatter: JsonValue,
    pub body: String,
    pub raw: String,
    pub revision: Option<String>,
    pub mtime_ms: Option<u128>,
}

#[derive(Debug, Serialize)]
pub struct WriteAgentResult {
    pub path: PathBuf,
    pub revision: String,
    pub mtime_ms: Option<u128>,
    pub backup_path: Option<PathBuf>,
}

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

/// Resolve the root directory under which `.opencode/agent/` (or `agents/`)
/// lives for the given target.
///
/// - Global: the XDG opencode dir itself, e.g. `~/.config/opencode`. The
///   agent files live directly in `<that>/agent[s]/*.md`.
/// - Project: the project root. Agent files live in
///   `<project>/.opencode/agent[s]/*.md`.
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

/// Validate that `path` is a permissible agent-file location, i.e.:
///   - filename ends with `.md` and the stem is a non-empty plain identifier
///   - parent directory is one of the allowed agent dirs (singular/plural)
///     under either the XDG opencode root or a managed project root
///   - no part of the path between root and the file is a symlink
pub fn ensure_allowed_agent_file(
    path: &Path,
    project_roots: &[PathBuf],
) -> Result<(), DefinitionsError> {
    let file_stem_ok = path
        .file_stem()
        .and_then(|name| name.to_str())
        .map(|stem| !stem.is_empty() && !stem.starts_with('.'))
        .unwrap_or(false);
    let extension_ok = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("md"))
        .unwrap_or(false);
    if !file_stem_ok || !extension_ok {
        return Err(DefinitionsError::PathNotAllowed {
            path: path.to_path_buf(),
            reason: "filename must be <name>.md (no leading dot)",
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
    if !AGENT_DIRS.contains(&parent_dir_name) {
        return Err(DefinitionsError::PathNotAllowed {
            path: path.to_path_buf(),
            reason: "parent must be .opencode/agent or .opencode/agents",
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

fn split_frontmatter(raw: &str) -> Result<(YamlValue, String), String> {
    // Empty file -> empty mapping + empty body.
    if raw.is_empty() {
        return Ok((YamlValue::Mapping(serde_yml::Mapping::new()), String::new()));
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
            YamlValue::Mapping(serde_yml::Mapping::new()),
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
        YamlValue::Mapping(serde_yml::Mapping::new())
    } else {
        serde_yml::from_str(&yaml_raw).map_err(|e| format!("invalid YAML frontmatter: {e}"))?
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
    serde_yml::to_value(value).map_err(|e| format!("could not encode frontmatter as YAML: {e}"))
}

fn render_file(frontmatter: &YamlValue, body: &str) -> Result<String, String> {
    if !frontmatter.is_mapping() {
        return Err("frontmatter must be a YAML mapping".to_string());
    }
    let yaml_str = serde_yml::to_string(frontmatter)
        .map_err(|e| format!("could not serialize frontmatter: {e}"))?;
    let mut out = String::with_capacity(yaml_str.len() + body.len() + 8);
    out.push_str("---\n");
    // serde_yml emits a trailing newline already; drop redundant blank line.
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

fn read_agent_at(path: &Path) -> Result<AgentFile, DefinitionsError> {
    let raw_bytes = fs::read(path).map_err(map_io(path.to_path_buf()))?;
    let metadata = fs::metadata(path).map_err(map_io(path.to_path_buf()))?;
    let raw = String::from_utf8(raw_bytes.clone()).map_err(|source| DefinitionsError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
    })?;
    let (rev, mtime) = revision_for(&raw_bytes, &metadata);
    let (frontmatter_yaml, body) =
        split_frontmatter(&raw).map_err(|message| DefinitionsError::Frontmatter {
            path: path.to_path_buf(),
            message,
        })?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    Ok(AgentFile {
        path: path.to_path_buf(),
        name,
        frontmatter: yaml_to_json(frontmatter_yaml),
        body,
        raw,
        revision: Some(rev),
        mtime_ms: mtime,
    })
}

/// Scan `<scope_root>/.opencode/agent[s]/*.md` (project) or
/// `<xdg>/opencode/agent[s]/*.md` (global) and return the parsed agents.
/// Hidden files (leading `.`) and non-`.md` files are skipped.
pub fn list_agent_files(
    target: ConfigTarget,
    cwd: Option<&PathBuf>,
    project_roots: &[PathBuf],
) -> Result<Vec<AgentFile>, DefinitionsError> {
    let opencode = opencode_dir(target, cwd).ok_or(DefinitionsError::ScopeRootUnresolved)?;
    let mut results: Vec<AgentFile> = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    for dir_name in AGENT_DIRS {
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
                .map(|ext| ext.eq_ignore_ascii_case("md"))
                .unwrap_or(false);
            if !extension_ok {
                continue;
            }
            // Validate before reading so a hostile symlink can't escape.
            if ensure_allowed_agent_file(&path, project_roots).is_err() {
                continue;
            }
            let canonical = canonicalize_with_missing_tail(&path);
            if !seen_paths.insert(canonical) {
                continue;
            }
            match read_agent_at(&path) {
                Ok(agent) => results.push(agent),
                Err(_) => continue,
            }
        }
    }

    results.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(results)
}

pub fn read_agent_file(
    path: PathBuf,
    project_roots: &[PathBuf],
) -> Result<AgentFile, DefinitionsError> {
    ensure_allowed_agent_file(&path, project_roots)?;
    if !path.exists() {
        return Err(DefinitionsError::Io {
            path: path.clone(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "file does not exist"),
        });
    }
    read_agent_at(&path)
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

pub fn write_agent_file(
    path: PathBuf,
    frontmatter: &JsonValue,
    body: &str,
    expected_revision: Option<String>,
    project_roots: &[PathBuf],
) -> Result<WriteAgentResult, DefinitionsError> {
    ensure_allowed_agent_file(&path, project_roots)?;

    if !frontmatter.is_object() {
        return Err(DefinitionsError::Frontmatter {
            path: path.clone(),
            message: "frontmatter must be an object/mapping".to_string(),
        });
    }

    let (current_rev, current_mtime) = current_revision(&path)?;
    if current_rev != expected_revision {
        return Err(DefinitionsError::RevisionConflict {
            path,
            expected_revision,
            actual_revision: current_rev,
            actual_mtime_ms: current_mtime,
        });
    }

    let yaml = json_to_yaml(frontmatter).map_err(|message| DefinitionsError::Frontmatter {
        path: path.clone(),
        message,
    })?;
    let serialized = render_file(&yaml, body).map_err(|message| DefinitionsError::Frontmatter {
        path: path.clone(),
        message,
    })?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(map_io(parent.to_path_buf()))?;
    }

    let backup_path = if path.exists() {
        let backup = path.with_file_name(format!(
            "{}.bak",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("agent.md")
        ));
        fs::copy(&path, &backup).map_err(map_io(backup.clone()))?;
        Some(backup)
    } else {
        None
    };

    let tmp = path.with_extension("md.tmp");
    {
        let mut file = fs::File::create(&tmp).map_err(map_io(tmp.clone()))?;
        file.write_all(serialized.as_bytes())
            .map_err(map_io(tmp.clone()))?;
        file.sync_all().map_err(map_io(tmp.clone()))?;
    }
    fs::rename(&tmp, &path).map_err(map_io(path.clone()))?;

    let (rev, mtime) = current_revision(&path)?;
    Ok(WriteAgentResult {
        path,
        revision: rev.unwrap_or_default(),
        mtime_ms: mtime,
        backup_path,
    })
}

pub fn delete_agent_file(path: PathBuf, project_roots: &[PathBuf]) -> Result<(), DefinitionsError> {
    ensure_allowed_agent_file(&path, project_roots)?;
    if !path.exists() {
        return Ok(());
    }
    // Save a backup before unlinking so accidental deletes are recoverable.
    let backup = path.with_file_name(format!(
        "{}.bak",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("agent.md")
    ));
    let _ = fs::copy(&path, &backup);
    fs::remove_file(&path).map_err(map_io(path.clone()))?;
    Ok(())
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

    fn project_roots(dir: &TempDir) -> Vec<PathBuf> {
        vec![dir.path().to_path_buf()]
    }

    fn agent_file(dir: &TempDir, name: &str) -> PathBuf {
        agent_dir(dir).join(format!("{name}.md"))
    }

    #[test]
    fn split_frontmatter_separates_yaml_and_body() {
        let raw = "---\nfoo: bar\nlist:\n  - 1\n  - 2\n---\nHello body\n";
        let (front, body) = split_frontmatter(raw).unwrap();
        assert!(front.is_mapping());
        assert_eq!(body, "Hello body\n");
    }

    #[test]
    fn split_frontmatter_handles_missing_close() {
        let raw = "---\nfoo: bar\n";
        let err = split_frontmatter(raw).unwrap_err();
        assert!(err.contains("missing its closing"));
    }

    #[test]
    fn split_frontmatter_treats_no_delimiter_as_pure_body() {
        let raw = "no frontmatter here\n";
        let (front, body) = split_frontmatter(raw).unwrap();
        assert!(front.as_mapping().unwrap().is_empty());
        assert_eq!(body, raw);
    }

    #[test]
    fn render_round_trip_preserves_unknown_fields() {
        let raw = "---\ndescription: x\nweird_unknown: 42\nnested:\n  a: 1\n  b: [1, 2]\n---\nbody text\n";
        let (front, body) = split_frontmatter(raw).unwrap();
        let rendered = render_file(&front, &body).unwrap();
        let (front2, body2) = split_frontmatter(&rendered).unwrap();
        assert_eq!(front, front2);
        assert_eq!(body2.trim(), "body text");
    }

    fn write_initial_agent(dir: &TempDir, name: &str, raw: &str) -> PathBuf {
        let path = agent_file(dir, name);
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
}
