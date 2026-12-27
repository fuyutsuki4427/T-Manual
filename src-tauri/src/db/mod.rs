mod backup;
mod fragments;
pub(crate) mod languages;
mod library;
pub(crate) use library::all_preset_values;
mod migrations;
pub(crate) mod platforms;
pub(crate) mod nodes;
pub(crate) mod parallel_images;
pub(crate) mod preassembly;
pub(crate) mod storage;

use crate::error::{AppError, Result};
use crate::models::{AppInfo, CompactResult, WorkspaceTarget};
use rusqlite::{Connection, OptionalExtension, Params, Row};
use std::fs;
use std::path::{Path, PathBuf};

const FRAGMENTS_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS fragments(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
    lang TEXT NOT NULL DEFAULT 'zh',
    raw_rtf BLOB NOT NULL,
    content_hash TEXT NOT NULL,
    parser_version INTEGER NOT NULL,
    plain_text TEXT NOT NULL,
    preview_html TEXT NULL,
    rtf_meta_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    global_decoupled INTEGER NOT NULL DEFAULT 0 CHECK(global_decoupled IN (0, 1)),
    UNIQUE(node_id, lang)
);
"#;

const LANGUAGES_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS languages(
    code TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    short_label TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK(is_default IN (0, 1)),
    is_builtin INTEGER NOT NULL DEFAULT 0 CHECK(is_builtin IN (0, 1)),
    created_at TEXT NOT NULL
);
"#;

const SCHEMA: &[&str] = &[r#"
CREATE TABLE IF NOT EXISTS nodes(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id INTEGER NULL REFERENCES nodes(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    title TEXT NOT NULL,
    condition_note TEXT NOT NULL DEFAULT '',
    tags_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'normal' CHECK(kind IN ('normal','parallel')),
    layout_columns INTEGER NOT NULL DEFAULT 1 CHECK (layout_columns IN (1, 2)),
    platform_id INTEGER NULL REFERENCES platforms(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS preview_assets(
    content_hash TEXT PRIMARY KEY,
    mime_type TEXT NOT NULL,
    data BLOB NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS fragment_assets(
    fragment_id INTEGER NOT NULL REFERENCES fragments(id) ON DELETE CASCADE,
    asset_hash TEXT NOT NULL REFERENCES preview_assets(content_hash),
    PRIMARY KEY(fragment_id, asset_hash)
);
CREATE TABLE IF NOT EXISTS variable_defs(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    default_value TEXT NOT NULL DEFAULT '',
    category TEXT NOT NULL DEFAULT '通用',
    description TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS variable_bindings(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    fragment_id INTEGER NULL REFERENCES fragments(id) ON DELETE CASCADE,
    variable_id INTEGER NOT NULL REFERENCES variable_defs(id) ON DELETE CASCADE,
    mode TEXT NOT NULL CHECK(mode IN ('global_text','exact_occurrence')),
    source_text TEXT NOT NULL,
    scope TEXT NOT NULL CHECK(scope IN ('all','body_only','shape_only')),
    locator_json TEXT NULL,
    created_at TEXT NOT NULL,
    CHECK((mode = 'global_text' AND fragment_id IS NULL) OR
          (mode = 'exact_occurrence' AND fragment_id IS NOT NULL))
);
CREATE TABLE IF NOT EXISTS presets(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS preset_values(
    preset_id INTEGER NOT NULL REFERENCES presets(id) ON DELETE CASCADE,
    variable_id INTEGER NOT NULL REFERENCES variable_defs(id) ON DELETE CASCADE,
    value TEXT NOT NULL,
    PRIMARY KEY(preset_id, variable_id)
);
"#, FRAGMENTS_SCHEMA, LANGUAGES_SCHEMA, storage::RTF_BLOBS_SCHEMA, parallel_images::PARALLEL_IMAGES_SCHEMA, fragments::GLOBAL_BINDINGS_SCHEMA, platforms::PLATFORMS_SCHEMA];

pub struct Database {
    conn: Option<Connection>,
    capture_staging_attached: std::cell::Cell<bool>,
    pub path: PathBuf,
}

impl Database {
    pub fn portable() -> Result<Self> {
        let exe = std::env::current_exe()?;
        let directory = exe.parent().ok_or_else(|| AppError::new("DATABASE_ERROR", "Executable directory is unavailable"))?;
        let path = directory.join("data").join("tmanual.db");
        match Self::open(&path) {
            Ok(db) => Ok(db),
            Err(error) if matches!(error.code.as_str(), "IO_ERROR" | "DATABASE_NOT_WRITABLE")
                && matches!(path.try_exists(), Ok(false)) => {
                let Some(local) = std::env::var_os("LOCALAPPDATA") else { return Err(error) };
                Self::open(&PathBuf::from(local).join("T-Manual").join("data").join("tmanual.db"))
            }
            Err(error) => Err(error),
        }
    }

    pub fn open(path: &Path) -> Result<Self> {
        let parent = parent_dir(path);
        fs::create_dir_all(parent)?;
        // An existing writable main file still needs a writable directory for the rollback journal.
        let probe = crate::files::Scratch::new(parent)?;
        drop(probe);
        let conn = open_connection(path).map_err(|error| {
            match error.sqlite_error_code() {
                Some(rusqlite::ErrorCode::ReadOnly | rusqlite::ErrorCode::CannotOpen) =>
                    AppError::new("DATABASE_NOT_WRITABLE", error.to_string()),
                _ => error.into(),
            }
        })?;
        if conn.pragma_query_value(None, "page_count", |row| row.get::<_, u64>(0))? == 0 {
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")?;
        }
        migrations::run(&conn)?;
        Ok(Self { conn: Some(conn), capture_staging_attached: Default::default(), path: path.to_owned() })
    }

    pub(crate) fn connection(&self) -> Result<&Connection> {
        self.conn.as_ref().ok_or_else(|| AppError::new("DATABASE_ERROR", "The database connection is unavailable"))
    }

    pub(crate) fn attach_capture_staging(&self, path: &Path) -> Result<()> {
        self.detach_capture_staging()?;
        let path = path.to_str().ok_or_else(|| AppError::invalid("采集暂存数据库路径无效"))?;
        self.connection()?.execute("ATTACH DATABASE ?1 AS capture_staging", [path])?;
        self.capture_staging_attached.set(true);
        Ok(())
    }

    pub(crate) fn detach_capture_staging(&self) -> Result<()> {
        if self.capture_staging_attached.get() {
            self.connection()?.execute_batch("DETACH DATABASE capture_staging")?;
            self.capture_staging_attached.set(false);
        }
        Ok(())
    }

    pub(crate) fn target_key(&self, target: &WorkspaceTarget) -> Result<String> {
        match target {
            WorkspaceTarget::Master => self.master_key(),
            WorkspaceTarget::Preassembly { .. } => Ok(target.cache_key()),
        }
    }

    // Contexts protect local draft references when unrelated backups reuse numeric IDs.
    pub(crate) fn master_key(&self) -> Result<String> {
        let token: Option<String> = self.connection()?
            .query_row("SELECT restore_token FROM library_state WHERE id = 1", [], |row| row.get(0))?;
        match token {
            None => Ok("master".to_owned()),
            Some(id) if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) =>
                Ok(format!("master_{id}")),
            Some(_) => Err(AppError::new("DATABASE_ERROR", "主库恢复标识损坏")),
        }
    }

    pub fn app_info(&self, version: &str, data_dir: &Path, db_path: &Path) -> Result<AppInfo> {
        let conn = self.connection()?;
        let master_key = self.master_key()?;
        let page_size: u64 = conn.pragma_query_value(None, "page_size", |row| row.get(0))?;
        let free_pages: u64 = conn.pragma_query_value(None, "freelist_count", |row| row.get(0))?;
        let db_bytes_len = match fs::metadata(&self.path) {
            Ok(metadata) => metadata.len(),
            Err(_) => {
                let page_count: u64 = conn.pragma_query_value(None, "page_count", |row| row.get(0))?;
                page_count * page_size
            }
        };
        Ok(conn.query_row(
            "SELECT (SELECT count(*) FROM nodes), (SELECT count(*) FROM fragments),
                    (SELECT count(*) FROM variable_defs), (SELECT count(*) FROM presets)",
            [], |row| Ok(AppInfo {
                master_key, version: version.into(), data_dir: data_dir.to_string_lossy().into_owned(),
                db_path: db_path.to_string_lossy().into_owned(), total_nodes: row.get(0)?,
                total_fragments: row.get(1)?, total_variables: row.get(2)?, total_presets: row.get(3)?,
                db_bytes_len, reclaimable_bytes_len: free_pages * page_size,
            }),
        )?)
    }

    pub fn compact_database(&self) -> Result<CompactResult> {
        let conn = self.connection()?;
        let before_bytes_len = fs::metadata(&self.path)?.len();
        let tx = conn.unchecked_transaction()?;
        let migrated_fragments = storage::migrate_storage(&tx)?;
        storage::collect_unused_blobs(&tx)?;
        collect_unused_assets(&tx)?;
        tx.commit()?;
        storage::vacuum_incremental_mode(conn)?;
        let after_bytes_len = fs::metadata(&self.path)?.len();
        Ok(CompactResult {
            before_bytes_len,
            after_bytes_len,
            reclaimed_bytes_len: before_bytes_len.saturating_sub(after_bytes_len),
            migrated_fragments,
        })
    }
}

pub(crate) fn open_connection(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    configure(&conn)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA journal_mode = DELETE;
         PRAGMA synchronous = FULL;
         PRAGMA foreign_keys = ON;",
    )
}

fn parent_dir(path: &Path) -> &Path {
    path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

pub(crate) fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(crate) fn collect<T>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, map)?;
    rows.collect()
}

fn require_row<T>(row: rusqlite::Result<T>, entity: &str, id: i64) -> Result<T> {
    row.optional()?.ok_or_else(|| AppError::missing(entity, id))
}

fn changed(count: usize, entity: &str, id: i64) -> Result<()> {
    if count == 0 {
        Err(AppError::missing(entity, id))
    } else {
        Ok(())
    }
}

fn ensure_named(value: &str, field: &str) -> Result<()> {
    if value.trim().is_empty() {
        Err(AppError::invalid(format!("{field} cannot be blank")))
    } else {
        Ok(())
    }
}

pub(crate) fn json_column<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    let value: String = row.get(column)?;
    serde_json::from_str(&value).map_err(|error| rusqlite::Error::FromSqlConversionFailure(
        column, rusqlite::types::Type::Text, Box::new(error),
    ))
}

fn collect_unused_assets(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM preview_assets WHERE NOT EXISTS
            (SELECT 1 FROM fragment_assets WHERE asset_hash = preview_assets.content_hash)",
        [],
    )
}

// Workspace commands wrap existing mutations and the revision update in one
// transaction. The individual operations keep their rollback boundaries.
struct Mutation<'a> {
    conn: &'a Connection,
    commit_sql: &'static str,
    rollback_sql: &'static str,
    committed: bool,
}

impl<'a> Mutation<'a> {
    fn new(conn: &'a Connection, behavior: rusqlite::TransactionBehavior) -> rusqlite::Result<Self> {
        let (begin, commit_sql, rollback_sql) = if conn.is_autocommit() {
            let begin = match behavior {
                rusqlite::TransactionBehavior::Immediate => "BEGIN IMMEDIATE",
                _ => "BEGIN DEFERRED",
            };
            (begin, "COMMIT", "ROLLBACK")
        } else {
            ("SAVEPOINT tmanual_mutation", "RELEASE tmanual_mutation",
             "ROLLBACK TO tmanual_mutation; RELEASE tmanual_mutation")
        };
        conn.execute_batch(begin)?;
        Ok(Self { conn, commit_sql, rollback_sql, committed: false })
    }

    fn commit(mut self) -> rusqlite::Result<()> {
        self.conn.execute_batch(self.commit_sql)?;
        self.committed = true;
        Ok(())
    }
}

impl std::ops::Deref for Mutation<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Drop for Mutation<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.conn.execute_batch(self.rollback_sql);
        }
    }
}

fn mutation(conn: &Connection) -> rusqlite::Result<Mutation<'_>> {
    Mutation::new(conn, rusqlite::TransactionBehavior::Deferred)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub use tests::TestDir;
