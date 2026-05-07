use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use thiserror::Error;

const PROJECTS_FILE_NAME: &str = "projects.json";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ManagedProject {
    pub path: PathBuf,
    pub name: String,
    pub last_used: u64,
    pub exists: bool,
}

#[derive(Debug, Error)]
pub enum ProjectsError {
    #[error("could not resolve app data directory")]
    AppDataDir,
    #[error("path is not a directory: {0:?}")]
    NotADirectory(PathBuf),
    #[error("path could not be canonicalized: {0:?}")]
    InvalidPath(PathBuf),
    #[error("project not found: {0:?}")]
    NotFound(PathBuf),
    #[error("io error on {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid projects.json: {source}")]
    Json {
        #[source]
        source: serde_json::Error,
    },
}

impl Serialize for ProjectsError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

fn projects_file(app: &AppHandle) -> Result<PathBuf, ProjectsError> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|_| ProjectsError::AppDataDir)?;
    fs::create_dir_all(&dir).map_err(|source| ProjectsError::Io {
        path: dir.clone(),
        source,
    })?;
    Ok(dir.join(PROJECTS_FILE_NAME))
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn refresh_existence(projects: &mut [ManagedProject]) {
    for project in projects {
        project.exists = project.path.is_dir();
    }
}

pub fn load(app: &AppHandle) -> Result<Vec<ManagedProject>, ProjectsError> {
    let path = projects_file(app)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(&path).map_err(|source| ProjectsError::Io {
        path: path.clone(),
        source,
    })?;
    let mut projects: Vec<ManagedProject> =
        serde_json::from_str(&content).map_err(|source| ProjectsError::Json { source })?;
    projects.sort_by_key(|p| std::cmp::Reverse(p.last_used));
    refresh_existence(&mut projects);
    Ok(projects)
}

fn save(app: &AppHandle, projects: &[ManagedProject]) -> Result<(), ProjectsError> {
    let path = projects_file(app)?;
    let serialized =
        serde_json::to_string_pretty(projects).map_err(|source| ProjectsError::Json { source })?;
    fs::write(&path, serialized).map_err(|source| ProjectsError::Io { path, source })?;
    Ok(())
}

pub fn add(app: &AppHandle, dir: PathBuf) -> Result<ManagedProject, ProjectsError> {
    let canonical = fs::canonicalize(&dir).map_err(|_| ProjectsError::InvalidPath(dir.clone()))?;
    if !canonical.is_dir() {
        return Err(ProjectsError::NotADirectory(canonical));
    }
    let name = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "project".to_string());
    let now = now_seconds();

    let mut projects = load(app)?;
    if let Some(existing) = projects.iter_mut().find(|p| p.path == canonical) {
        existing.last_used = now;
        existing.exists = true;
        let result = existing.clone();
        save(app, &projects)?;
        return Ok(result);
    }

    let project = ManagedProject {
        path: canonical,
        name,
        last_used: now,
        exists: true,
    };
    projects.push(project.clone());
    save(app, &projects)?;
    Ok(project)
}

pub fn remove(app: &AppHandle, dir: &Path) -> Result<(), ProjectsError> {
    let canonical = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut projects = load(app)?;
    let before = projects.len();
    projects.retain(|p| p.path != canonical && p.path != *dir);
    if projects.len() == before {
        return Err(ProjectsError::NotFound(dir.to_path_buf()));
    }
    save(app, &projects)?;
    Ok(())
}

pub fn touch(app: &AppHandle, dir: &Path) -> Result<(), ProjectsError> {
    let canonical = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut projects = load(app)?;
    let mut found = false;
    for project in projects.iter_mut() {
        if project.path == canonical || project.path == *dir {
            project.last_used = now_seconds();
            found = true;
            break;
        }
    }
    if !found {
        return Err(ProjectsError::NotFound(dir.to_path_buf()));
    }
    save(app, &projects)?;
    Ok(())
}

/// Return the canonical paths of all managed projects, regardless of whether
/// the directory currently exists. Callers use this as the project-scope
/// allow-list for `config::ensure_allowed`.
pub fn allowed_roots(app: &AppHandle) -> Vec<PathBuf> {
    load(app)
        .map(|projects| projects.into_iter().map(|p| p.path).collect())
        .unwrap_or_default()
}
