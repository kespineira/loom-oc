mod config;
mod definitions;
mod paths;
mod projects;

use std::path::PathBuf;

use crate::config::{ConfigError, ReadResult, WriteResult};
use crate::definitions::{AgentFile, CommandFile, DefinitionsError, WriteDefinitionResult};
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
fn list_agent_files(
    app: AppHandle,
    target: ConfigTarget,
    cwd: Option<PathBuf>,
) -> Result<Vec<AgentFile>, DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::list_agent_files(target, cwd.as_ref(), &project_roots)
}

#[tauri::command]
fn read_agent_file(app: AppHandle, path: PathBuf) -> Result<AgentFile, DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::read_agent_file(path, &project_roots)
}

#[tauri::command]
fn write_agent_file(
    app: AppHandle,
    path: PathBuf,
    frontmatter: Value,
    body: String,
    expected_revision: Option<String>,
) -> Result<WriteDefinitionResult, DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::write_agent_file(path, &frontmatter, &body, expected_revision, &project_roots)
}

#[tauri::command]
fn delete_agent_file(app: AppHandle, path: PathBuf) -> Result<(), DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::delete_agent_file(path, &project_roots)
}

#[tauri::command]
fn list_command_files(
    app: AppHandle,
    target: ConfigTarget,
    cwd: Option<PathBuf>,
) -> Result<Vec<CommandFile>, DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::list_command_files(target, cwd.as_ref(), &project_roots)
}

#[tauri::command]
fn read_command_file(app: AppHandle, path: PathBuf) -> Result<CommandFile, DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::read_command_file(path, &project_roots)
}

#[tauri::command]
fn write_command_file(
    app: AppHandle,
    path: PathBuf,
    frontmatter: Value,
    body: String,
    expected_revision: Option<String>,
) -> Result<WriteDefinitionResult, DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::write_command_file(path, &frontmatter, &body, expected_revision, &project_roots)
}

#[tauri::command]
fn delete_command_file(app: AppHandle, path: PathBuf) -> Result<(), DefinitionsError> {
    let project_roots = projects::allowed_roots(&app);
    definitions::delete_command_file(path, &project_roots)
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
            list_agent_files,
            read_agent_file,
            write_agent_file,
            delete_agent_file,
            list_command_files,
            read_command_file,
            write_command_file,
            delete_command_file,
            list_projects,
            add_project,
            remove_project,
            touch_project,
            app_version
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
