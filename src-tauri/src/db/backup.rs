use super::*;
use crate::models::BackupResult;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::OpenFlags;
use std::fs::{File, OpenOptions};
use std::io;
use crate::files::Scratch;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const DB_ENTRY: &str = "tmanual.db";

// One SQLite transaction. An unfinished Backup rolls back on drop, leaving
// the destination connection usable after contention or a failed disk write.
fn copy_database(source: &Connection, destination: &mut Connection) -> Result<()> {
    let backup = Backup::new(source, destination)?;
    match backup.step(-1)? {
        StepResult::Done => Ok(()),
        _ => Err(AppError::new("DATABASE_BUSY", "数据库正在使用，请关闭其他写入程序后重试。")),
    }
}

fn snapshot(source: &Connection, target: &Path) -> Result<u64> {
    let mut destination = open_connection(target)?;
    copy_database(source, &mut destination)?;
    destination.close().map_err(|(_, error)| error)?;
    let file = OpenOptions::new().write(true).open(target)?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}

fn invalid_backup(reason: impl Into<String>) -> AppError {
    AppError::new("INVALID_BACKUP", reason)
}

fn validate_table(conn: &Connection, table: &str, required_columns: &str) -> Result<()> {
    let sql: Option<String> = conn.query_row(
        "SELECT sql FROM sqlite_schema WHERE name = ?1 AND type = 'table'",
        [table], |row| row.get(0),
    ).optional()?;
    let columns = collect(conn, "SELECT name FROM pragma_table_info(?1) ORDER BY cid", [table],
        |row| row.get::<_, String>(0))?;
    if !sql.is_some_and(|sql| sql.to_ascii_uppercase().starts_with("CREATE TABLE ")) ||
        !columns.iter().map(String::as_str).eq(required_columns.split(','))
    {
        return Err(invalid_backup(format!("Invalid T-Manual table {table}")));
    }
    Ok(())
}

fn validate(conn: &Connection) -> Result<()> {
    if conn.prepare(
        "SELECT 1 FROM sqlite_schema WHERE type = 'trigger' OR name IN ('preassembly_meta','capture_draft_items')",
    )?.exists([])? {
        return Err(invalid_backup("备份中含有工作区、暂存库或非标准触发器，请选择主模板库备份。"));
    }
    if conn.prepare("SELECT 1 FROM sqlite_schema WHERE name = 'library_state'")?.exists([])? {
        validate_table(conn, "library_state", "id,restore_token,match_version")?;
    }
    let results = collect(conn, "PRAGMA integrity_check", [], |row| row.get::<_, String>(0))?;
    if results.as_slice() != ["ok"] {
        return Err(invalid_backup(format!("SQLite integrity check failed: {}", results.join("; "))));
    }
    let has_kind = conn.prepare("SELECT 1 FROM pragma_table_info('nodes') WHERE name = 'kind'")?.exists([])?;
    let has_layout_columns = conn.prepare(
        "SELECT 1 FROM pragma_table_info('nodes') WHERE name = 'layout_columns'",
    )?.exists([])?;
    let has_platform_id = conn.prepare("SELECT 1 FROM pragma_table_info('nodes') WHERE name = 'platform_id'")?.exists([])?;
    let columns = collect(conn, "SELECT name FROM pragma_table_info('nodes') ORDER BY cid", [], |row| row.get::<_, String>(0))?;
    let mut accepted = vec!["id","parent_id","sort_order","title","condition_note","tags_json","created_at","updated_at"];
    if has_kind { accepted.push("kind"); }
    if has_layout_columns { accepted.push("layout_columns"); }
    if has_platform_id { accepted.push("platform_id"); }
    let matches_layout = columns.iter().map(String::as_str).eq(accepted.iter().copied())
        || (has_platform_id && columns.iter().filter(|c| c.as_str() != "platform_id").map(String::as_str)
            .eq(accepted.iter().filter(|c| **c != "platform_id").copied()));
    if !matches_layout { return Err(invalid_backup("Invalid T-Manual table nodes")); }
    if conn.prepare(
        "SELECT 1 FROM nodes WHERE CASE WHEN json_valid(tags_json)
             THEN json_type(tags_json) <> 'array'
               OR EXISTS(SELECT 1 FROM json_each(tags_json) WHERE type <> 'text')
             ELSE 1 END",
    )?.exists([])? {
        return Err(invalid_backup("章节标签数据损坏。"));
    }
    if has_kind && conn.prepare(
        "SELECT 1 FROM nodes WHERE kind IS NULL OR kind COLLATE BINARY NOT IN ('normal', 'parallel')
         OR (parent_id IS NULL AND kind = 'parallel')",
    )?.exists([])? {
        return Err(invalid_backup("Invalid chapter kind"));
    }
    if has_layout_columns && conn.prepare(
        "SELECT 1 FROM nodes WHERE typeof(layout_columns) <> 'integer' OR layout_columns NOT IN (1, 2)",
    )?.exists([])? {
        return Err(invalid_backup("Invalid chapter layout columns"));
    }
    if conn.prepare("SELECT 1 FROM sqlite_schema WHERE name='platforms' AND type='table'")?.exists([])? {
        validate_table(conn, "platforms", "id,name,code,description,color,sort_order,is_default,created_at,updated_at")?;
        if conn.prepare("SELECT 1 FROM platforms WHERE trim(name)='' OR is_default NOT IN (0,1) OR color NOT IN ('blue','indigo','violet','emerald','teal','amber','rose','slate')")?.exists([])? {
            return Err(invalid_backup("Invalid platform"));
        }
        if has_platform_id && conn.prepare("SELECT 1 FROM nodes WHERE platform_id IS NULL OR (parent_id IS NOT NULL AND platform_id <> (SELECT p.platform_id FROM nodes p WHERE p.id=nodes.parent_id))")?.exists([])? {
            return Err(invalid_backup("Invalid node platform"));
        }
    }
    let has_decoupled = conn.prepare(
        "SELECT 1 FROM pragma_table_info('fragments') WHERE name = 'global_decoupled'",
    )?.exists([])?;
    let mut fragment_columns = String::from(
        "id,node_id,raw_rtf,content_hash,parser_version,plain_text,preview_html,rtf_meta_json,created_at,updated_at",
    );
    if has_decoupled {
        fragment_columns.push_str(",global_decoupled");
    }
    let has_lang = conn.prepare(
        "SELECT 1 FROM pragma_table_info('fragments') WHERE name = 'lang'",
    )?.exists([])?;
    if has_lang {
        fragment_columns.insert_str("id,node_id,".len(), "lang,");
    }
    validate_table(conn, "fragments", &fragment_columns)?;
    if has_lang && conn.prepare(
        "SELECT 1 FROM fragments WHERE typeof(lang) <> 'text' OR lang = ''
         OR lang <> lower(trim(lang, char(9,10,11,12,13,32)))",
    )?.exists([])? {
        return Err(invalid_backup("Invalid fragment language"));
    }
    if conn.prepare("SELECT 1 FROM sqlite_schema WHERE name = 'languages' AND type = 'table'")?.exists([])? {
        validate_table(conn, "languages", "code,name,short_label,sort_order,is_default,is_builtin,created_at")?;
        if conn.prepare(
            "SELECT 1 FROM languages WHERE typeof(code) <> 'text' OR typeof(name) <> 'text'
             OR code = '' OR code <> lower(trim(code, char(9,10,11,12,13,32)))
             OR (code <> 'zh' AND is_default = 1) OR trim(name, char(9,10,11,12,13,32)) = ''",
        )?.exists([])? {
            return Err(invalid_backup("Invalid language code or name"));
        }
    }
    if has_decoupled && conn.prepare(
        "SELECT 1 FROM fragments WHERE global_decoupled IS NULL OR global_decoupled NOT IN (0, 1)",
    )?.exists([])? {
        return Err(invalid_backup("Invalid fragment global decouple status"));
    }
    const REQUIRED: [(&str, &str); 6] = [
        ("preview_assets", "content_hash,mime_type,data,created_at"),
        ("fragment_assets", "fragment_id,asset_hash"),
        ("variable_defs", "id,key,label,default_value,category,description,created_at,updated_at"),
        ("variable_bindings", "id,fragment_id,variable_id,mode,source_text,scope,locator_json,created_at"),
        ("presets", "id,name,description,created_at,updated_at"),
        ("preset_values", "preset_id,variable_id,value"),
    ];
    for (table, required_columns) in REQUIRED {
        validate_table(conn, table, required_columns)?;
    }
    if conn.prepare(
        "SELECT 1 FROM variable_bindings WHERE mode = 'exact_occurrence' AND fragment_id IS NULL",
    )?.exists([])? {
        return Err(invalid_backup("An exact occurrence binding has no fragment"));
    }
    for (table, columns) in [
        ("fragment_global_exclusions", "fragment_id,binding_id,created_at"),
        ("fragment_global_matches", "fragment_id,binding_id,match_count"),
    ] {
        if conn.prepare("SELECT 1 FROM sqlite_schema WHERE name = ?1")?.exists([table])? {
            validate_table(conn, table, columns)?;
        }
    }
    let has_blobs = conn.prepare("SELECT 1 FROM sqlite_schema WHERE name = 'rtf_blobs'")?.exists([])?;
    let missing_blob_sql = if has_blobs {
        validate_table(conn, "rtf_blobs", "content_hash,encoding,raw_size,data,created_at")?;
        if conn.prepare(
            "SELECT 1 FROM rtf_blobs WHERE encoding IS NULL OR encoding NOT IN ('raw', 'deflate')
             OR typeof(raw_size) <> 'integer' OR raw_size < 0",
        )?.exists([])? {
            return Err(invalid_backup("Invalid stored RTF encoding or size"));
        }
        "SELECT 1 FROM fragments f WHERE length(f.raw_rtf) = 0 AND NOT EXISTS
            (SELECT 1 FROM rtf_blobs b WHERE b.content_hash = f.content_hash)"
    } else {
        "SELECT 1 FROM fragments WHERE length(raw_rtf) = 0"
    };
    if conn.prepare(missing_blob_sql)?.exists([])? {
        return Err(invalid_backup("A fragment has no stored RTF bytes"));
    }
    let has_parallel_images = conn
        .prepare("SELECT 1 FROM sqlite_schema WHERE name = 'node_parallel_images' AND type = 'table'")?
        .exists([])?;
    if has_parallel_images {
        validate_table(
            conn,
            "node_parallel_images",
            "id,node_id,content_hash,mime_type,width,height,bytes_len,data,note,sort_order,created_at,updated_at",
        )?;
        let max_bytes = parallel_images::PARALLEL_IMAGE_LIMIT as i64;
        let max_blob = max_bytes + storage::ASSET_DEFLATE_MAGIC.len() as i64;
        if conn.prepare(
            "SELECT 1 FROM node_parallel_images
             WHERE typeof(bytes_len) <> 'integer' OR bytes_len <= 0 OR bytes_len > ?1
                OR typeof(data) <> 'blob' OR length(data) <= 0 OR length(data) > ?2
                OR mime_type NOT IN ('image/png', 'image/jpeg', 'image/webp', 'image/gif')",
        )?.exists(rusqlite::params![max_bytes, max_blob])? {
            return Err(invalid_backup("Invalid stored parallel image metadata or size"));
        }
        let mut stmt = conn.prepare("SELECT bytes_len, data, content_hash FROM node_parallel_images")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let declared_len: i64 = row.get(0)?;
            let blob: Vec<u8> = row.get(1)?;
            let decoded = storage::decode_asset_with_limit(
                blob,
                parallel_images::PARALLEL_IMAGE_LIMIT as u64,
            )
            .map_err(|e| invalid_backup(format!("Corrupted parallel image data: {}", e.message)))?;
            storage::verify_hash(&decoded, &row.get::<_, String>(2)?)?;
            if decoded.len() as i64 != declared_len {
                return Err(invalid_backup("Parallel image length does not match stored content"));
            }
        }
    }
    fragments::check_foreign_keys(conn)?;
    Ok(())
}

// Verify each shared payload once. SQLite's page checks cannot detect a
// syntactically valid same-length change to an engineering parameter.
fn verify_originals(conn: &Connection) -> Result<()> {
    let mut blobs = conn.prepare(
        "SELECT content_hash, encoding, raw_size, data FROM rtf_blobs b
         WHERE EXISTS (SELECT 1 FROM fragments f WHERE f.content_hash = b.content_hash)",
    )?;
    let mut rows = blobs.query([])?;
    while let Some(row) = rows.next()? {
        let raw = storage::decode_blob(&row.get::<_, String>(1)?, row.get(2)?, row.get(3)?)?;
        storage::verify_hash(&raw, &row.get::<_, String>(0)?)?;
    }
    Ok(())
}

fn prepare_restore(path: &Path) -> Result<Connection> {
    let conn = open_existing(path)?;
    validate(&conn)?;
    migrations::run(&conn)?;
    verify_originals(&conn)?;
    conn.execute("UPDATE library_state SET restore_token = lower(hex(randomblob(16))) WHERE id = 1", [])?;
    Ok(conn)
}

fn keep_snapshot(path: &Path, snapshot: &Path) -> Result<PathBuf> {
    let mut index = 0;
    loop {
        let mut name = path.as_os_str().to_owned();
        if index > 0 {
            name.push(format!(".{index}"));
        }
        name.push(".bak");
        let target = PathBuf::from(name);
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(reserved) => {
                drop(reserved);
                if let Err(error) = fs::rename(snapshot, &target) {
                    let _ = fs::remove_file(&target);
                    return Err(error.into());
                }
                return Ok(target);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => index += 1,
            Err(error) => return Err(error.into()),
        }
    }
}

fn open_existing(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    configure(&conn)?;
    Ok(conn)
}

fn zip_database(snapshot_path: &Path, zip_path: &Path) -> Result<u64> {
    let zip_file = OpenOptions::new().write(true).create_new(true).open(zip_path)?;
    let mut source = File::open(snapshot_path)?;
    let mut writer = ZipWriter::new(zip_file);
    writer.start_file(
        DB_ENTRY,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
            .large_file(source.metadata()?.len() >= u32::MAX as u64),
    )?;
    io::copy(&mut source, &mut writer)?;
    let file = writer.finish()?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}

fn unpack_database(zip_path: &Path, target: &Path) -> Result<(u64, u64)> {
    let file = File::open(zip_path)?;
    let bytes_len = file.metadata()?.len();
    let mut archive = ZipArchive::new(file)?;
    if archive.len() != 1 {
        return Err(invalid_backup("Expected a single tmanual.db entry"));
    }
    let mut entry = archive.by_index(0)?;
    if entry.name() != DB_ENTRY || !entry.is_file() || entry.is_symlink() {
        return Err(invalid_backup("The ZIP has no regular tmanual.db entry"));
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(target)?;
    let size = entry.size();
    let written = io::copy(&mut std::io::Read::take(&mut entry, size.saturating_add(1)), &mut file)?;
    if written == 0 || written != size {
        return Err(invalid_backup("Invalid database entry length"));
    }
    file.sync_all()?;
    Ok((bytes_len, written))
}

impl Database {
    pub fn export_backup_zip(&self, target: &Path) -> Result<BackupResult> {
        if !target.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip")) {
            return Err(AppError::invalid("备份文件请使用 .zip 扩展名。"));
        }
        let directory = parent_dir(target).canonicalize()?;
        let filename = target.file_name().ok_or_else(|| AppError::invalid("Backup target must name a ZIP file"))?;
        let target = directory.join(filename);
        let db_path = self.path.canonicalize()?;
        let sidecar = ["-journal", "-wal", "-shm"].iter().any(|suffix| {
            let mut name = db_path.as_os_str().to_owned();
            name.push(suffix);
            Path::new(&name) == target
        });
        if db_path == target || target.canonicalize().is_ok_and(|path| path == db_path) || sidecar {
            return Err(AppError::invalid("A backup ZIP cannot replace the active database or its sidecars"));
        }
        let scratch = Scratch::new(&directory)?;
        let snapshot_path = scratch.file(DB_ENTRY);
        let db_bytes_len = snapshot(self.connection()?, &snapshot_path)?;
        {
            let snapshot = open_existing(&snapshot_path)?;
            validate(&snapshot)?;
            nodes::check_tree(&snapshot)?;
            verify_originals(&snapshot)?;
        }
        let zip_path = scratch.file("backup.zip");
        let bytes_len = zip_database(&snapshot_path, &zip_path)?;
        fs::rename(zip_path, &target)?;
        Ok(BackupResult { path: target.to_string_lossy().into_owned(), previous_db_path: None, bytes_len, db_bytes_len })
    }

    pub fn import_backup_zip(&mut self, zip_path: &Path) -> Result<BackupResult> {
        let scratch = Scratch::new(parent_dir(&self.path))?;
        let incoming = scratch.file(DB_ENTRY);
        let (bytes_len, db_bytes_len) = unpack_database(zip_path, &incoming)?;
        let staged = prepare_restore(&incoming).map_err(|error| invalid_backup(error.message))?;
        let previous_snapshot = scratch.file("previous.db");
        snapshot(self.connection()?, &previous_snapshot)?;
        let backup_path = keep_snapshot(&self.path, &previous_snapshot)?;

        let live = self.conn.as_mut().ok_or_else(|| AppError::new("DATABASE_ERROR", "主库连接不可用"))?;
        live.flush_prepared_statement_cache();
        copy_database(&staged, live)?;
        Ok(BackupResult {
            path: zip_path.to_string_lossy().into_owned(),
            previous_db_path: Some(backup_path.to_string_lossy().into_owned()),
            bytes_len,
            db_bytes_len,
        })
    }
}
