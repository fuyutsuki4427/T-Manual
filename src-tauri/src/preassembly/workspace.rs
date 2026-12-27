use super::{new_id, package};
use crate::commands::AppState;
use crate::db::{now, Database};
use crate::error::{AppError, Result};
use crate::models::*;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const WORKSPACE_DB: &str = "workspace.db";
const DRAFT: &str = "pm_draft.json";

fn valid_id(id: &str) -> bool {
    (8..=64).contains(&id.len())
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn missing(id: &str) -> AppError {
    AppError::new("WORKSPACE_NOT_FOUND", format!("Preassembly workspace {id:?} was not found"))
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn directory(path: &Path, create: bool) -> Result<()> {
    if create {
        if let Err(error) = fs::create_dir(path) {
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error.into());
            }
        }
    }
    let metadata = fs::symlink_metadata(path)?;
    if is_link(&metadata) || !metadata.is_dir() {
        return Err(AppError::invalid(format!("Invalid preassembly directory {}", path.display())));
    }
    Ok(())
}

struct StagingDir(PathBuf);

impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl AppState {
    fn workspace_root(&self, create: bool) -> Result<PathBuf> {
        let root = self.data_dir.join("preassemblies");
        directory(&root, create)?;
        Ok(root)
    }

    fn workspace_path(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            return Err(missing(id));
        }
        let path = self.workspace_root(false).map_err(|_| missing(id))?.join(id);
        directory(&path, false).map_err(|_| missing(id))?;
        let db = path.join(WORKSPACE_DB);
        let metadata = fs::symlink_metadata(&db).map_err(|_| missing(id))?;
        if is_link(&metadata) || !metadata.is_file() {
            return Err(missing(id));
        }
        for name in ["workspace.db-journal", "workspace.db-wal", "workspace.db-shm"] {
            match fs::symlink_metadata(path.join(name)) {
                Ok(metadata) if is_link(&metadata) || !metadata.is_file() => return Err(missing(id)),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Err(missing(id)),
            }
        }
        Ok(db)
    }

    pub(crate) fn with_workspace<T>(&self, id: &str, f: impl FnOnce(&Database) -> Result<T>) -> Result<T> {
        let mut workspaces = self.workspaces.lock().map_err(|_| Self::database_lock_error())?;
        let path = self.workspace_path(id)?;
        let workspace = Arc::clone(match workspaces.get(id) {
            Some(db) => db,
            None => {
                let db = Database::open_existing_preassembly(&path, id).map_err(|_| missing(id))?;
                workspaces.entry(id.to_owned()).or_insert_with(|| Arc::new(Mutex::new(db)))
            }
        });
        drop(workspaces);
        let db = workspace.lock().map_err(|_| Self::database_lock_error())?;
        if !db.is_preassembly_open() {
            return Err(missing(id));
        }
        f(&db)
    }

    pub(crate) fn list_preassembly_workspaces(&self) -> Result<Vec<PreassemblyWorkspaceSummary>> {
        let root = self.data_dir.join("preassemblies");
        match fs::symlink_metadata(&root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
            Ok(_) => directory(&root, false)?,
        }
        let mut workspaces = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let id = entry.file_name();
            let Some(id) = id.to_str().filter(|id| valid_id(id)) else { continue };
            match self.with_workspace(id, Database::preassembly_summary) {
                Ok(summary) => workspaces.push(summary),
                Err(error) if error.code == "WORKSPACE_NOT_FOUND" => {}
                Err(error) => return Err(error),
            }
        }
        workspaces.sort_by(|left, right| right.last_opened_at.cmp(&left.last_opened_at)
            .then_with(|| left.workspace_id.cmp(&right.workspace_id)));
        Ok(workspaces)
    }

    pub(crate) fn inspect_preassembly_package(&self, path: &Path) -> Result<PreassemblyPackageInspection> {
        let manifest = package::inspect(path)?;
        let workspaces = self.list_preassembly_workspaces()?;
        let existing_by_package = workspaces.iter().find(|summary| summary.package_id == manifest.package_id).cloned();
        let existing_by_project = workspaces.into_iter().filter(|summary| summary.project_id == manifest.project_id).collect();
        let stats = manifest.stats;
        Ok(PreassemblyPackageInspection {
            path: path.to_string_lossy().into_owned(), format_version: manifest.format_version,
            project_id: manifest.project_id, package_id: manifest.package_id, revision: manifest.revision,
            title: manifest.title, created_at: manifest.created_at, producer_version: manifest.producer_version,
            node_count: stats.node_count, fragment_count: stats.fragment_count, parallel_node_count: stats.parallel_node_count,
            variable_count: stats.variable_count, preset_count: stats.preset_count, note_count: stats.note_count,
            existing_by_package, existing_by_project,
        })
    }

    pub(crate) fn import_preassembly_package(&self, path: &Path, force_new_copy: bool) -> Result<PreassemblyWorkspaceSummary> {
        let path = std::path::absolute(path)?;
        let (manifest, package) = package::read(&path)?;
        let _operation = self.workspace_operations.lock().map_err(|_| Self::database_lock_error())?;
        if !force_new_copy {
            if let Some(existing) = self.list_preassembly_workspaces()?.into_iter()
                .find(|workspace| workspace.package_id == manifest.package_id)
            {
                return self.with_workspace(&existing.workspace_id, Database::touch_preassembly_opened);
            }
        }

        let root = self.workspace_root(true)?;
        let staging = root.join("staging");
        directory(&staging, true)?;
        let id = format!("ws_{}", &new_id()[..24]);
        let dir = staging.join(&id);
        fs::create_dir(&dir)?;
        let staging = StagingDir(dir);
        {
            let db = Database::open_preassembly(&staging.0.join(WORKSPACE_DB))?;
            package.install(&db, &id, &path.to_string_lossy())?;
        }
        let destination = root.join(&id);
        fs::rename(&staging.0, &destination)?;
        match self.with_workspace(&id, Database::preassembly_summary) {
            Ok(summary) => Ok(summary),
            Err(error) => {
                let _ = fs::rename(&destination, &staging.0);
                Err(error)
            }
        }
    }

    pub(crate) fn export_preassembly_from_master(&self, input: ExportPreassemblyFromMasterInput) -> Result<PreassemblyExportResult> {
        let (snapshot, path) = self.with_db_read(&WorkspaceTarget::Master, |db| package::snapshot_master(db, input))?;
        package::write(snapshot, &package::output_path(&path)?)
    }

    pub(crate) fn export_preassembly_workspace(&self, id: &str, target_path: Option<String>) -> Result<PreassemblyExportResult> {
        // Serialize package operations. Workspace editing can continue while the ZIP is written.
        let _operation = self.workspace_operations.lock().map_err(|_| Self::database_lock_error())?;
        let (snapshot, summary) = self.with_workspace(id, package::snapshot_workspace)?;
        let path = target_path.or(summary.source_file_path)
            .ok_or_else(|| AppError::invalid("Missing package output path"))?;
        let mut result = package::write(snapshot, &package::output_path(&path)?)?;
        result.summary = Some(self.with_workspace(id, |db| db.mark_preassembly_packaged(
            result.revision, &result.package_id, &result.path, summary.local_revision,
        ))?);
        Ok(result)
    }

    pub(crate) fn delete_preassembly_workspace(&self, id: &str) -> Result<()> {
        let _operation = self.workspace_operations.lock().map_err(|_| Self::database_lock_error())?;
        self.with_workspace(id, |_| Ok(()))?;
        let root = self.workspace_root(false)?;
        let staging = root.join("staging");
        directory(&staging, true)?;
        let moved = staging.join(format!("deleted_{}", new_id()));
        let mut workspaces = self.workspaces.lock().map_err(|_| Self::database_lock_error())?;
        let path = self.workspace_path(id)?;
        if let Some(db) = workspaces.get(id) {
            db.lock().map_err(|_| Self::database_lock_error())?.close_preassembly()?;
        }
        workspaces.remove(id);
        fs::rename(path.parent().expect("workspace directory"), &moved)?;
        drop(workspaces);
        self.clear_pictures(&WorkspaceTarget::Preassembly { id: id.to_owned() });
        fs::remove_dir_all(moved)?;
        Ok(())
    }

    fn draft_path(&self) -> Result<PathBuf> {
        let key = self.with_db_read(&WorkspaceTarget::Master, Database::master_key)?;
        let name = if key == "master" { DRAFT.into() } else { format!("pm_draft_{key}.json") };
        Ok(self.data_dir.join("preassemblies").join(name))
    }

    pub(crate) fn save_pm_preassembly_draft(&self, mut draft: PmPreassemblyDraft) -> Result<PmPreassemblyDraft> {
        self.workspace_root(true)?;
        let path = self.draft_path()?;
        draft.updated_at = now();
        crate::files::publish(&path, |temp| {
            let mut file = fs::File::create_new(temp)?;
            serde_json::to_writer(&mut file, &draft)?;
            file.flush()?;
            Ok(())
        })?;
        Ok(draft)
    }

    pub(crate) fn load_pm_preassembly_draft(&self) -> Result<Option<PmPreassemblyDraft>> {
        let path = self.draft_path()?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        self.workspace_root(false)?;
        if is_link(&metadata) || !metadata.is_file() {
            return Err(AppError::invalid("Invalid preassembly draft file"));
        }
        Ok(Some(serde_json::from_reader(std::io::BufReader::new(fs::File::open(path)?))?))
    }

    pub(crate) fn clear_pm_preassembly_draft(&self) -> Result<()> {
        let root = self.data_dir.join("preassemblies");
        match fs::symlink_metadata(&root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
            Ok(_) => directory(&root, false)?,
        }
        match fs::remove_file(self.draft_path()?) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}
