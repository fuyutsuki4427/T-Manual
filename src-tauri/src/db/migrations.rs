use super::{fragments, languages, nodes, platforms, storage, SCHEMA};
use crate::error::{AppError, Result};
use rusqlite::{Connection, Transaction, TransactionBehavior};

const SCHEMA_VERSION: i64 = 2;
// A change in eligible spans invalidates aggregate counts, not byte locators.
const MATCH_VERSION: i64 = 1;

pub(super) fn run(conn: &Connection) -> Result<()> {
    // Rebuilding a referenced table requires foreign_keys OFF before BEGIN.
    // Only return a connection after checking the final graph and restoring enforcement.
    conn.pragma_update(None, "foreign_keys", false)?;
    let migrated = upgrade(conn);
    conn.pragma_update(None, "foreign_keys", true)?;
    let migrated = migrated?;

    // SQLite requires VACUUM outside the transaction. The logical upgrade is
    // complete and the file can be compacted again if maintenance is interrupted.
    let mode: i64 = conn.pragma_query_value(None, "auto_vacuum", |row| row.get(0))?;
    if mode != 2 {
        storage::vacuum_incremental_mode(conn)?;
    } else if migrated != 0 {
        conn.execute_batch("VACUUM")?;
    }
    Ok(())
}

fn upgrade(conn: &Connection) -> Result<usize> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if !(0..=SCHEMA_VERSION).contains(&version) {
        return Err(AppError::new(
            "UNSUPPORTED_DATABASE_VERSION",
            format!("数据库版本 {version} 超出本程序支持范围，请使用对应版本打开。"),
        ));
    }
    let rebuild_matches = version < SCHEMA_VERSION || !fragments::has_match_table(&tx)?;
    tx.execute_batch(&SCHEMA.concat())?;
    nodes::migrate_nodes(&tx)?;
    platforms::migrate_platforms(&tx)?;
    languages::migrate_languages(&tx)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS library_state(
             id INTEGER PRIMARY KEY CHECK(id = 1),
             restore_token TEXT,
             match_version INTEGER NOT NULL
         );
         INSERT OR IGNORE INTO library_state(id, match_version) VALUES(1, 0);
         CREATE INDEX IF NOT EXISTS idx_nodes_parent_sort ON nodes(parent_id, sort_order, id);
         CREATE INDEX IF NOT EXISTS idx_fragments_hash ON fragments(content_hash);
         CREATE INDEX IF NOT EXISTS idx_fragment_assets_hash ON fragment_assets(asset_hash);",
    )?;
    let migrated = storage::migrate_storage(&tx)?;
    fragments::refresh_non_editable_metadata(&tx)?;
    let match_version: i64 = tx.query_row(
        "SELECT match_version FROM library_state WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    if match_version > MATCH_VERSION {
        return Err(AppError::new(
            "UNSUPPORTED_DATABASE_VERSION",
            "请使用支持该匹配规则的新版程序。",
        ));
    }
    fragments::migrate_global_bindings(&tx, rebuild_matches || match_version != MATCH_VERSION)?;
    if match_version != MATCH_VERSION {
        tx.execute(
            "UPDATE library_state SET match_version = ?1 WHERE id = 1",
            [MATCH_VERSION],
        )?;
    }
    fragments::check_foreign_keys(&tx)?;
    nodes::check_tree(&tx)?;
    if version != SCHEMA_VERSION {
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    tx.commit()?;
    Ok(migrated)
}
