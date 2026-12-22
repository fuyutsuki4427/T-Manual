use super::*;
use crate::models::{
    CreatePlatformInput, DeletePlatformInput, PlatformDto, ReorderPlatformsInput,
    UpdatePlatformInput,
};
use rusqlite::params;
use std::collections::HashSet;

pub(crate) const PLATFORMS_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS platforms(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    code TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    color TEXT NOT NULL DEFAULT 'blue',
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK(is_default IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
"#;

pub(crate) const ALLOWED_PLATFORM_COLORS: &[&str] = &[
    "blue", "indigo", "violet", "emerald", "teal", "amber", "rose", "slate",
];

const PLATFORM_SELECT: &str = "
SELECT p.id, p.name, p.code, p.description, p.color, p.sort_order, p.is_default,
       (SELECT count(*) FROM nodes n WHERE n.platform_id = p.id),
       (SELECT count(*) FROM nodes n WHERE n.platform_id = p.id AND n.parent_id IS NULL),
       (SELECT count(DISTINCT f.node_id) FROM fragments f
          JOIN nodes n ON n.id = f.node_id WHERE n.platform_id = p.id),
       p.created_at, p.updated_at
FROM platforms p";

pub(super) fn migrate_platforms(conn: &Connection) -> Result<()> {
    conn.execute_batch(PLATFORMS_SCHEMA)?;
    let tx = conn.unchecked_transaction()?;
    let count: i64 = tx.query_row("SELECT count(*) FROM platforms", [], |row| row.get(0))?;
    if count == 0 {
        let timestamp = now();
        tx.execute(
            "INSERT INTO platforms(name, code, description, color, sort_order, is_default, created_at, updated_at)
             VALUES ('默认平台', '', '', 'blue', 0, 1, ?1, ?1)",
            [&timestamp],
        )?;
    }
    let defaults: Vec<i64> = collect(
        &tx,
        "SELECT id FROM platforms WHERE is_default = 1 ORDER BY sort_order, id",
        [],
        |row| row.get(0),
    )?;
    if defaults.is_empty() {
        let id: i64 = tx.query_row(
            "SELECT id FROM platforms ORDER BY sort_order, id LIMIT 1",
            [],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE platforms SET is_default = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
            [id],
        )?;
    } else if defaults.len() > 1 {
        tx.execute(
            "UPDATE platforms SET is_default = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
            [defaults[0]],
        )?;
    }

    let has_platform_id = tx
        .prepare("SELECT 1 FROM pragma_table_info('nodes') WHERE name = 'platform_id'")?
        .exists([])?;
    if !has_platform_id {
        tx.execute_batch(
            "ALTER TABLE nodes ADD COLUMN platform_id INTEGER NULL REFERENCES platforms(id) ON DELETE CASCADE",
        )?;
    }

    let default_id: i64 = tx.query_row(
        "SELECT id FROM platforms WHERE is_default = 1 LIMIT 1",
        [],
        |row| row.get(0),
    )?;
    tx.execute(
        "UPDATE nodes SET platform_id = ?1
         WHERE platform_id IS NULL OR platform_id NOT IN (SELECT id FROM platforms)",
        [default_id],
    )?;

    let roots: Vec<(i64, i64)> = collect(
        &tx,
        "SELECT id, platform_id FROM nodes WHERE parent_id IS NULL",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    for (root_id, platform_id) in roots {
        tx.execute(
            "WITH RECURSIVE descendants(id) AS (
                 SELECT ?1
                 UNION ALL
                 SELECT n.id FROM nodes n JOIN descendants d ON n.parent_id = d.id
             )
             UPDATE nodes SET platform_id = ?2
             WHERE id IN (SELECT id FROM descendants) AND platform_id <> ?2",
            params![root_id, platform_id],
        )?;
    }

    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_nodes_platform_parent_sort
         ON nodes(platform_id, parent_id, sort_order, id)",
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn validate_platform_color(value: Option<&str>) -> Result<String> {
    let color = value.unwrap_or("blue").trim().to_lowercase();
    if color.is_empty() {
        return Ok("blue".to_owned());
    }
    if ALLOWED_PLATFORM_COLORS.contains(&color.as_str()) {
        Ok(color)
    } else {
        Err(AppError::invalid("Unsupported platform color"))
    }
}

fn dto_row(row: &Row<'_>) -> rusqlite::Result<PlatformDto> {
    Ok(PlatformDto {
        id: row.get(0)?,
        name: row.get(1)?,
        code: row.get(2)?,
        description: row.get(3)?,
        color: row.get(4)?,
        sort_order: row.get(5)?,
        is_default: row.get::<_, i64>(6)? != 0,
        node_count: row.get(7)?,
        root_node_count: row.get(8)?,
        fragment_count: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn list(conn: &Connection) -> Result<Vec<PlatformDto>> {
    Ok(collect(
        conn,
        &format!("{PLATFORM_SELECT} ORDER BY p.sort_order, p.id"),
        [],
        dto_row,
    )?)
}

fn get_by_id(conn: &Connection, id: i64) -> Result<PlatformDto> {
    require_row(
        conn.query_row(&format!("{PLATFORM_SELECT} WHERE p.id = ?1"), [id], dto_row),
        "Platform",
        id,
    )
}

pub(crate) fn ensure_platform(conn: &Connection, id: i64) -> Result<()> {
    require_row(
        conn.query_row("SELECT 1 FROM platforms WHERE id = ?1", [id], |_| Ok(())),
        "Platform",
        id,
    )
}

fn normalize_platform_orders(conn: &Connection) -> rusqlite::Result<()> {
    let ids: Vec<i64> = collect(
        conn,
        "SELECT id FROM platforms ORDER BY sort_order, id",
        [],
        |row| row.get(0),
    )?;
    let mut stmt = conn.prepare("UPDATE platforms SET sort_order = ?1 WHERE id = ?2")?;
    for (index, id) in ids.iter().enumerate() {
        stmt.execute(params![index as i64, id])?;
    }
    Ok(())
}

impl Database {
    pub fn list_platforms(&self) -> Result<Vec<PlatformDto>> {
        list(self.connection()?)
    }

    pub fn create_platform(&self, input: CreatePlatformInput) -> Result<PlatformDto> {
        let name = input.name.trim().to_owned();
        if name.is_empty() {
            return Err(AppError::invalid("Platform name cannot be blank"));
        }
        let code = input.code.unwrap_or_default().trim().to_owned();
        if code.chars().count() > 16 {
            return Err(AppError::invalid("Platform code must be at most 16 characters"));
        }
        let description = input.description.unwrap_or_default().trim().to_owned();
        let color = validate_platform_color(input.color.as_deref())?;
        let timestamp = now();

        let tx = mutation(self.connection()?)?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM platforms WHERE name = ?1)",
            [&name],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(AppError::invalid(format!("平台名称「{name}」已存在")));
        }
        let order: i64 = tx.query_row(
            "SELECT coalesce(max(sort_order), -1) + 1 FROM platforms",
            [],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO platforms(name, code, description, color, sort_order, is_default, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                name,
                code,
                description,
                color,
                order,
                input.is_default.unwrap_or(false) as i64,
                timestamp
            ],
        )?;
        let id = tx.last_insert_rowid();
        if input.is_default == Some(true) {
            tx.execute(
                "UPDATE platforms SET is_default = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
                [id],
            )?;
        }
        let dto = get_by_id(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn update_platform(&self, input: UpdatePlatformInput) -> Result<PlatformDto> {
        let color = input
            .color
            .as_deref()
            .map(|c| validate_platform_color(Some(c)))
            .transpose()?;
        let code = input.code.map(|c| c.trim().to_owned());
        if let Some(ref c) = code {
            if c.chars().count() > 16 {
                return Err(AppError::invalid("Platform code must be at most 16 characters"));
            }
        }
        let name = input.name.map(|n| n.trim().to_owned());
        if let Some(ref n) = name {
            if n.is_empty() {
                return Err(AppError::invalid("Platform name cannot be blank"));
            }
        }
        let description = input.description.map(|d| d.trim().to_owned());

        let tx = mutation(self.connection()?)?;
        let old_default: i64 = require_row(
            tx.query_row(
                "SELECT is_default FROM platforms WHERE id = ?1",
                [input.id],
                |row| row.get(0),
            ),
            "Platform",
            input.id,
        )?;
        if let Some(ref n) = name {
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM platforms WHERE name = ?1 AND id <> ?2)",
                params![n, input.id],
                |row| row.get::<_, bool>(0),
            )? {
                return Err(AppError::invalid(format!("平台名称「{n}」已存在")));
            }
        }
        if input.is_default == Some(false) && old_default != 0 {
            return Err(AppError::invalid("至少需要保留一个默认平台，请直接将其他平台设为默认"));
        }

        let timestamp = now();
        tx.execute(
            "UPDATE platforms
             SET name = coalesce(?2, name),
                 code = coalesce(?3, code),
                 description = coalesce(?4, description),
                 color = coalesce(?5, color),
                 updated_at = ?6
             WHERE id = ?1",
            params![input.id, name, code, description, color, timestamp],
        )?;
        if input.is_default == Some(true) {
            tx.execute(
                "UPDATE platforms SET is_default = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
                [input.id],
            )?;
        }
        let dto = get_by_id(&tx, input.id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn reorder_platforms(&self, input: ReorderPlatformsInput) -> Result<Vec<PlatformDto>> {
        let tx = mutation(self.connection()?)?;
        let all: Vec<i64> = collect(
            &tx,
            "SELECT id FROM platforms ORDER BY sort_order, id",
            [],
            |row| row.get(0),
        )?;
        let mut seen = HashSet::new();
        for id in &input.platform_ids {
            if !all.contains(id) || !seen.insert(*id) {
                return Err(AppError::invalid("Invalid platform order"));
            }
        }
        let mut ids = input.platform_ids;
        ids.extend(all.into_iter().filter(|id| !seen.contains(id)));
        {
            let mut stmt = tx.prepare("UPDATE platforms SET sort_order = ?1 WHERE id = ?2")?;
            for (index, id) in ids.iter().enumerate() {
                stmt.execute(params![index as i64, id])?;
            }
        }
        let out = list(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn delete_platform(&self, input: DeletePlatformInput) -> Result<Vec<PlatformDto>> {
        let conn = self.connection()?;
        let tx = mutation(conn)?;
        let (is_default, node_count): (i64, i64) = require_row(
            tx.query_row(
                "SELECT is_default, (SELECT count(*) FROM nodes WHERE platform_id = platforms.id)
                 FROM platforms WHERE id = ?1",
                [input.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            ),
            "Platform",
            input.id,
        )?;
        let total: i64 = tx.query_row("SELECT count(*) FROM platforms", [], |row| row.get(0))?;
        if total <= 1 {
            return Err(AppError::invalid("至少保留一个平台"));
        }

        let mut deleted_any_nodes = false;
        if let Some(target_id) = input.migrate_to_platform_id {
            if target_id == input.id {
                return Err(AppError::invalid("Cannot migrate to the same platform"));
            }
            ensure_platform(&tx, target_id)?;
            let timestamp = now();
            let mut dst_roots = nodes::siblings_in_platform(&tx, None, target_id)?;
            let src_roots = nodes::siblings_in_platform(&tx, None, input.id)?;
            tx.execute(
                "UPDATE nodes SET platform_id = ?1, updated_at = ?3 WHERE platform_id = ?2",
                params![target_id, input.id, timestamp],
            )?;
            dst_roots.extend(src_roots);
            nodes::order_siblings(&tx, &dst_roots, &timestamp)?;
        } else if node_count > 0 && !input.delete_nodes {
            return Err(AppError::invalid(
                "该平台下仍包含章节，请选择迁移目标平台或确认连同章节一起删除",
            ));
        } else if node_count > 0 {
            let ordered_ids: Vec<i64> = collect(
                &tx,
                "WITH RECURSIVE tree(id, depth) AS (
                     SELECT id, 0 FROM nodes WHERE platform_id = ?1 AND parent_id IS NULL
                     UNION ALL
                     SELECT n.id, t.depth + 1 FROM nodes n JOIN tree t ON n.parent_id = t.id
                 )
                 SELECT id FROM tree ORDER BY depth DESC",
                [input.id],
                |row| row.get(0),
            )?;
            {
                let mut stmt = tx.prepare("DELETE FROM nodes WHERE id = ?1")?;
                for node_id in ordered_ids {
                    stmt.execute([node_id])?;
                }
            }
            tx.execute("DELETE FROM nodes WHERE platform_id = ?1", [input.id])?;
            storage::collect_unused_blobs(&tx)?;
            collect_unused_assets(&tx)?;
            deleted_any_nodes = true;
        }

        tx.execute("DELETE FROM platforms WHERE id = ?1", [input.id])?;
        if is_default != 0 {
            let fallback_default = match input.migrate_to_platform_id {
                Some(target_id) => target_id,
                None => tx.query_row(
                    "SELECT id FROM platforms ORDER BY sort_order, id LIMIT 1",
                    [],
                    |row| row.get(0),
                )?,
            };
            tx.execute(
                "UPDATE platforms SET is_default = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
                [fallback_default],
            )?;
        }
        normalize_platform_orders(&tx)?;
        let out = list(&tx)?;
        tx.commit()?;
        if deleted_any_nodes {
            storage::incremental_vacuum(conn)?;
        }
        Ok(out)
    }
}
