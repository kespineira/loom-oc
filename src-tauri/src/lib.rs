mod config;
mod paths;
mod projects;

use std::path::PathBuf;

use crate::config::{ConfigError, ReadResult, WriteResult};
use crate::paths::{ConfigPaths, ConfigTarget};
use crate::projects::{ManagedProject, ProjectsError};

use serde_json::Value;
use tauri::AppHandle;

#[tauri::command]
fn config_paths(cwd: Option<PathBuf>) -> ConfigPaths {
    paths::resolve(cwd)
}

#[tauri::command]
fn read_config(
    app: AppHandle,
    target: ConfigTarget,
    cwd: Option<PathBuf>,
) -> Result<ReadResult, ConfigError> {
    let path = paths::target_config_path(target, cwd).ok_or(ConfigError::PathResolutionFailed {
        target: match target {
            ConfigTarget::Global => "global",
            ConfigTarget::Project => "project",
        },
    })?;
    let project_roots = projects::allowed_roots(&app);
    config::read(path, &project_roots)
}

#[tauri::command]
fn write_config(
    app: AppHandle,
    target: ConfigTarget,
    cwd: Option<PathBuf>,
    value: Value,
    expected_revision: Option<String>,
) -> Result<WriteResult, ConfigError> {
    let path = paths::target_config_path(target, cwd).ok_or(ConfigError::PathResolutionFailed {
        target: match target {
            ConfigTarget::Global => "global",
            ConfigTarget::Project => "project",
        },
    })?;
    let project_roots = projects::allowed_roots(&app);
    config::write(path, &value, expected_revision, &project_roots)
}

#[tauri::command]
fn list_projects(app: AppHandle) -> Result<Vec<ManagedProject>, ProjectsError> {
    projects::load(&app)
}

#[tauri::command]
fn add_project(app: AppHandle, path: PathBuf) -> Result<ManagedProject, ProjectsError> {
    projects::add(&app, path)
}

#[tauri::command]
fn remove_project(app: AppHandle, path: PathBuf) -> Result<(), ProjectsError> {
    projects::remove(&app, &path)
}

#[tauri::command]
fn touch_project(app: AppHandle, path: PathBuf) -> Result<(), ProjectsError> {
    projects::touch(&app, &path)
}

#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            config_paths,
            read_config,
            write_config,
            list_projects,
            add_project,
            remove_project,
            touch_project,
            app_version
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
