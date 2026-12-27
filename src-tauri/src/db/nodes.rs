use super::*;
use super::languages::{normalize_lang, DEFAULT_LANG};
use crate::models::{validate_layout_columns, BatchCreateNodesInput, BatchCreateNodesResult, CreateNodeInput, MoveNodeInput, NodeKind, NodeSummary, UpdateNodeInput};
use crate::rtf::PARSER_VERSION;
use rusqlite::params;
use std::collections::{hash_map::Entry, HashMap, HashSet};

const PARALLEL_ROOT_ERROR: &str = "Root chapters cannot be parallel child chapters";

pub(super) fn migrate_nodes(conn: &Connection) -> Result<()> {
    let tx = Mutation::new(conn, rusqlite::TransactionBehavior::Immediate)?;
    if !tx.prepare("SELECT 1 FROM pragma_table_info('nodes') WHERE name = 'kind'")?.exists([])? {
        tx.execute_batch(
            "ALTER TABLE nodes ADD COLUMN kind TEXT NOT NULL DEFAULT 'normal'
             CHECK(kind IN ('normal','parallel'))",
        )?;
    }
    if !tx.prepare("SELECT 1 FROM pragma_table_info('nodes') WHERE name = 'layout_columns'")?.exists([])? {
        tx.execute_batch(
            "ALTER TABLE nodes ADD COLUMN layout_columns INTEGER NOT NULL DEFAULT 1
             CHECK (layout_columns IN (1, 2))",
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn check_tree(conn: &Connection) -> Result<()> {
    // A self-referencing cycle satisfies foreign_key_check but is unreachable
    // from any root and unsafe for recursive subtree operations.
    let disconnected: bool = conn.query_row(
        "WITH RECURSIVE tree(id) AS (
            SELECT id FROM nodes WHERE parent_id IS NULL
            UNION SELECT n.id FROM nodes n JOIN tree t ON n.parent_id = t.id
         ) SELECT (SELECT count(*) FROM tree) <> (SELECT count(*) FROM nodes)",
        [], |row| row.get(0),
    )?;
    if disconnected {
        return Err(AppError::new("NODE_CYCLE", "存在循环章节或无法连接至根目录的章节。"));
    }
    Ok(())
}

pub(crate) fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.iter()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty() && seen.insert(*tag))
        .map(str::to_owned)
        .collect()
}

const NODE_SELECT: &str = "
SELECT n.id, n.parent_id, n.sort_order, n.title, n.condition_note, n.tags_json,
       f.id IS NOT NULL,
       (SELECT count(*) FROM variable_bindings b WHERE b.fragment_id = f.id AND b.mode = 'exact_occurrence'),
       (SELECT count(*) FROM variable_bindings b WHERE b.fragment_id = f.id
          AND b.mode = 'exact_occurrence'
          AND CASE WHEN json_valid(b.locator_json) THEN
              json_extract(b.locator_json, '$.fragmentContentHash') IS NOT f.content_hash OR
              json_extract(b.locator_json, '$.parserVersion') IS NOT ?1 OR
              json_extract(f.rtf_meta_json, '$.editable') IS NOT 1
              ELSE 1 END),
       substr(coalesce(f.plain_text, ''), 1, 160), n.created_at, n.updated_at, n.kind,
       (SELECT count(*) FROM node_parallel_images p WHERE p.node_id = n.id),
       coalesce(f.global_decoupled, 0),
       CASE WHEN f.global_decoupled = 0 THEN (
           SELECT count(*) FROM fragment_global_matches m
           WHERE m.fragment_id = f.id AND m.match_count > 0 AND NOT EXISTS (
               SELECT 1 FROM fragment_global_exclusions e
               WHERE e.fragment_id = m.fragment_id AND e.binding_id = m.binding_id
           )
       ) ELSE 0 END,
       CASE WHEN f.global_decoupled = 0 THEN coalesce((
           SELECT sum(m.match_count) FROM fragment_global_matches m
           WHERE m.fragment_id = f.id AND NOT EXISTS (
               SELECT 1 FROM fragment_global_exclusions e
               WHERE e.fragment_id = m.fragment_id AND e.binding_id = m.binding_id
           )
       ), 0) ELSE 0 END,
       coalesce((SELECT sum(m.match_count) FROM fragment_global_matches m WHERE m.fragment_id = f.id), 0),
       (SELECT count(*) FROM fragment_global_exclusions e JOIN fragment_global_matches m
          ON m.fragment_id = e.fragment_id AND m.binding_id = e.binding_id
        WHERE e.fragment_id = f.id AND m.match_count > 0),
       n.layout_columns, n.platform_id
FROM nodes n LEFT JOIN fragments f ON f.node_id = n.id AND f.lang = ?2";

fn node_row(row: &Row<'_>) -> rusqlite::Result<NodeSummary> {
    let kind = match row.get::<_, String>(12)?.as_str() {
        "normal" => NodeKind::Normal,
        "parallel" => NodeKind::Parallel,
        value => return Err(rusqlite::Error::FromSqlConversionFailure(
            12,
            rusqlite::types::Type::Text,
            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("Unknown node kind {value:?}")).into(),
        )),
    };
    let local_binding_count: i64 = row.get(7)?;
    let global_binding_count: i64 = row.get(15)?;
    Ok(NodeSummary {
        id: row.get(0)?, parent_id: row.get(1)?, sort_order: row.get(2)?, title: row.get(3)?,
        available_langs: Vec::new(), condition_note: row.get(4)?, tags: json_column(row, 5)?, has_fragment: row.get(6)?,
        parallel_image_count: row.get(13)?,
        binding_count: local_binding_count + global_binding_count, local_binding_count, global_binding_count,
        global_decoupled: row.get(14)?, global_affected_count: row.get(16)?,
        global_potential_count: row.get(17)?, decoupled_global_binding_count: row.get(18)?,
        stale_binding_count: row.get(8)?, plain_preview: row.get(9)?,
        created_at: row.get(10)?, updated_at: row.get(11)?, kind, layout_columns: row.get(19)?,
        platform_id: row.get(20)?,
    })
}

pub(super) fn node(conn: &Connection, id: i64) -> Result<NodeSummary> {
    let mut summary = require_row(conn.query_row(
        &format!("{NODE_SELECT} WHERE n.id = ?3"), params![PARSER_VERSION, DEFAULT_LANG, id], node_row,
    ), "Node", id)?;
    summary.available_langs = available_langs(conn, Some(id))?.remove(&id).unwrap_or_default();
    Ok(summary)
}

fn available_langs(conn: &Connection, node_id: Option<i64>) -> Result<HashMap<i64, Vec<String>>> {
    let sql = "SELECT f.node_id, f.lang FROM fragments f LEFT JOIN languages l ON l.code = f.lang";
    let order = "ORDER BY coalesce(l.sort_order, 9999), f.lang";
    let mut statement = conn.prepare_cached(&if node_id.is_some() {
        format!("{sql} WHERE f.node_id = ? {order}")
    } else {
        format!("{sql} {order}")
    })?;
    let mut rows = statement.query(rusqlite::params_from_iter(node_id))?;
    let mut langs = HashMap::<i64, Vec<String>>::new();
    while let Some(row) = rows.next()? {
        langs.entry(row.get(0)?).or_default().push(row.get(1)?);
    }
    Ok(langs)
}

pub(crate) fn ensure_node(conn: &Connection, id: i64) -> Result<()> {
    require_row(conn.query_row("SELECT 1 FROM nodes WHERE id = ?1", [id], |_| Ok(())), "Node", id)
}

pub(super) fn siblings_in_platform(
    conn: &Connection, parent: Option<i64>, platform_id: i64,
) -> rusqlite::Result<Vec<i64>> {
    collect(
        conn,
        "SELECT id FROM nodes WHERE parent_id IS ?1 AND platform_id = ?2 ORDER BY sort_order, id",
        params![parent, platform_id],
        |row| row.get(0),
    )
}

// Child chapters always inherit the destination parent's platform. For a root
// the caller supplies a destination, the previous platform, or the default.
fn destination_platform(
    conn: &Connection, parent: Option<i64>, requested: Option<i64>,
) -> Result<i64> {
    if let Some(parent_id) = parent {
        let inherited = require_row(conn.query_row(
            "SELECT platform_id FROM nodes WHERE id = ?1", [parent_id], |row| row.get(0),
        ), "Node", parent_id)?;
        if requested.is_some_and(|id| id != inherited) {
            return Err(AppError::invalid("Child node must use its parent platform"));
        }
        return Ok(inherited);
    }
    if let Some(id) = requested {
        platforms::ensure_platform(conn, id)?;
        return Ok(id);
    }
    Ok(conn.query_row("SELECT id FROM platforms WHERE is_default = 1", [], |row| row.get(0))?)
}

fn transfer_subtree(conn: &Connection, root: i64, target: i64, timestamp: &str) -> Result<()> {
    conn.execute(
        "WITH RECURSIVE subtree(id) AS (
            SELECT ?1 UNION ALL SELECT n.id FROM nodes n JOIN subtree s ON n.parent_id = s.id
         )
         UPDATE nodes SET platform_id = ?2, updated_at = ?3 WHERE id IN (SELECT id FROM subtree)",
        params![root, target, timestamp],
    )?;
    Ok(())
}

pub(super) fn order_siblings(conn: &Connection, siblings: &[i64], timestamp: &str) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "UPDATE nodes SET sort_order = ?1, updated_at = ?2 WHERE id = ?3 AND sort_order <> ?1",
    )?;
    for (index, id) in siblings.iter().enumerate() {
        stmt.execute(params![index as i64, timestamp, id])?;
    }
    Ok(())
}

fn list_nodes(conn: &Connection) -> Result<Vec<NodeSummary>> {
    list_nodes_for_lang(conn, DEFAULT_LANG)
}

fn list_nodes_for_lang(conn: &Connection, lang: &str) -> Result<Vec<NodeSummary>> {
    let mut nodes = collect(conn, &format!("{NODE_SELECT} ORDER BY n.parent_id, n.sort_order, n.id"),
        params![PARSER_VERSION, lang], node_row)?;
    let mut langs = available_langs(conn, None)?;
    for node in &mut nodes {
        node.available_langs = langs.remove(&node.id).unwrap_or_default();
    }
    Ok(nodes)
}

fn change_node_tags(
    conn: &Connection,
    change: impl Fn(Vec<String>) -> Option<Vec<String>>,
) -> Result<Vec<NodeSummary>> {
    let tx = mutation(conn)?;
    let rows = collect(&tx, "SELECT id, tags_json FROM nodes", [], |row| {
        Ok((row.get::<_, i64>(0)?, json_column::<Vec<String>>(row, 1)?))
    })?;
    let timestamp = now();
    {
        let mut stmt = tx.prepare("UPDATE nodes SET tags_json = ?1, updated_at = ?2 WHERE id = ?3")?;
        for (id, tags) in rows {
            if let Some(tags) = change(tags) {
                stmt.execute(params![serde_json::to_string(&tags)?, timestamp, id])?;
            }
        }
    }
    let summaries = list_nodes(&tx)?;
    tx.commit()?;
    Ok(summaries)
}

fn duplicate_one(conn: &Connection, source: i64, parent: Option<i64>, timestamp: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO nodes(parent_id, sort_order, title, condition_note, tags_json, created_at, updated_at, kind, layout_columns, platform_id)
            SELECT ?2, sort_order, title, condition_note, tags_json, ?3, ?3, kind, layout_columns, platform_id FROM nodes WHERE id = ?1",
        params![source, parent, timestamp],
    )?;
    let id = conn.last_insert_rowid();
    let fragment_ids = collect(conn, "SELECT id FROM fragments WHERE node_id = ?1", [source],
        |row| row.get::<_, i64>(0))?;
    for source_fragment_id in fragment_ids {
        conn.execute(
            "INSERT INTO fragments(node_id, lang, raw_rtf, content_hash, parser_version, plain_text,
                                   preview_html, rtf_meta_json, created_at, updated_at, global_decoupled)
             SELECT ?2, lang, raw_rtf, content_hash, parser_version, plain_text,
                    preview_html, rtf_meta_json, ?3, ?3, global_decoupled FROM fragments WHERE id = ?1",
            params![source_fragment_id, id, timestamp],
        )?;
        let fragment_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO variable_bindings(fragment_id, variable_id, mode, source_text, scope, locator_json, created_at)
                SELECT ?2, variable_id, mode, source_text, scope, locator_json, ?3
                FROM variable_bindings WHERE mode = 'exact_occurrence'
                  AND fragment_id = ?1",
            params![source_fragment_id, fragment_id, timestamp],
        )?;
        conn.execute(
            "INSERT INTO fragment_global_exclusions(fragment_id, binding_id, created_at)
                SELECT ?2, binding_id, ?3 FROM fragment_global_exclusions
                WHERE fragment_id = ?1",
            params![source_fragment_id, fragment_id, timestamp],
        )?;
        conn.execute(
            "INSERT INTO fragment_global_matches(fragment_id, binding_id, match_count)
                SELECT ?2, binding_id, match_count FROM fragment_global_matches
                WHERE fragment_id = ?1",
            params![source_fragment_id, fragment_id],
        )?;
        conn.execute(
            "INSERT INTO fragment_assets(fragment_id, asset_hash)
                SELECT ?2, asset_hash FROM fragment_assets
                WHERE fragment_id = ?1",
            params![source_fragment_id, fragment_id],
        )?;
    }
    conn.execute(
        "INSERT INTO node_parallel_images(
            node_id, content_hash, mime_type, width, height, bytes_len, data, note, sort_order, created_at, updated_at
         )
         SELECT ?2, content_hash, mime_type, width, height, bytes_len, data, note, sort_order, ?3, ?3
         FROM node_parallel_images WHERE node_id = ?1",
        params![source, id, timestamp],
    )?;
    Ok(id)
}

impl Database {
    pub fn node_title(&self, id: i64) -> Result<String> {
        require_row(
            self.connection()?.query_row("SELECT title FROM nodes WHERE id = ?1", [id], |row| row.get(0)),
            "Node",
            id,
        )
    }

    #[cfg(test)]
    pub fn list_nodes(&self) -> Result<Vec<NodeSummary>> {
        self.list_nodes_for_lang(None)
    }

    pub fn node_layout_columns(&self, id: i64) -> Result<u8> {
        let columns = require_row(
            self.connection()?.query_row("SELECT layout_columns FROM nodes WHERE id = ?1", [id], |row| row.get(0)),
            "Node",
            id,
        )?;
        validate_layout_columns(columns)
    }

    pub fn list_nodes_for_lang(&self, lang: Option<&str>) -> Result<Vec<NodeSummary>> {
        list_nodes_for_lang(self.connection()?, &normalize_lang(lang))
    }

    pub fn create_node(&self, input: CreateNodeInput) -> Result<NodeSummary> {
        ensure_named(&input.title, "Title")?;
        let layout_columns = validate_layout_columns(input.layout_columns.unwrap_or(1))?;
        let kind = input.kind.unwrap_or_default();
        if input.parent_id.is_none() && kind == NodeKind::Parallel {
            return Err(AppError::invalid(PARALLEL_ROOT_ERROR));
        }
        let tx = mutation(self.connection()?)?;
        let platform_id = destination_platform(&tx, input.parent_id, input.platform_id)?;
        let timestamp = now();
        let siblings = siblings_in_platform(&tx, input.parent_id, platform_id)?;
        order_siblings(&tx, &siblings, &timestamp)?;
        tx.execute(
            "INSERT INTO nodes(parent_id, sort_order, title, condition_note, tags_json, created_at, updated_at, kind, layout_columns, platform_id)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9)",
            params![input.parent_id, siblings.len() as i64, input.title, input.condition_note.unwrap_or_default(),
                serde_json::to_string(&normalize_tags(input.tags.unwrap_or_default()))?, timestamp, kind.as_str(), layout_columns, platform_id],
        )?;
        let summary = node(&tx, tx.last_insert_rowid())?;
        tx.commit()?;
        Ok(summary)
    }

    pub fn batch_create_nodes(&self, input: BatchCreateNodesInput) -> Result<BatchCreateNodesResult> {
        let mut created_node_ids = Vec::with_capacity(input.items.len());
        let mut warnings = Vec::new();
        if input.items.is_empty() {
            return Ok(BatchCreateNodesResult { created_node_ids, created_count: 0, warnings });
        }

        let tx = mutation(self.connection()?)?;
        let base_platform = destination_platform(&tx, input.parent_id, input.platform_id)?;
        let timestamp = now();
        let mut parents: Vec<(i64, i64)> = Vec::new();
        let mut next_sort: HashMap<Option<i64>, i64> = HashMap::new();
        let mut next_sort_order = |parent_id| -> Result<i64> {
            let next = match next_sort.entry(parent_id) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let list = siblings_in_platform(&tx, parent_id, base_platform)?;
                    order_siblings(&tx, &list, &timestamp)?;
                    entry.insert(list.len() as i64)
                }
            };
            let sort_order = *next;
            *next += 1;
            Ok(sort_order)
        };

        for item in input.items {
            let trimmed = item.title.trim();
            ensure_named(trimmed, "Title")?;
            let depth = item.depth.clamp(0, 6);
            while parents.last().is_some_and(|&(previous_depth, _)| previous_depth >= depth) {
                parents.pop();
            }
            let resolved_parent = parents.last().map(|&(_, id)| id).or(input.parent_id);
            let mut kind = item.kind.unwrap_or_default();
            if resolved_parent.is_none() && kind == NodeKind::Parallel {
                kind = NodeKind::Normal;
                warnings.push(format!("「{}」位于根目录，已改为普通章节", trimmed));
            }
            tx.execute(
                "INSERT INTO nodes(parent_id, sort_order, title, condition_note, tags_json, created_at, updated_at, kind, platform_id)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)",
                params![resolved_parent, next_sort_order(resolved_parent)?, trimmed,
                    item.condition_note.unwrap_or_default(),
                    serde_json::to_string(&normalize_tags(item.tags.unwrap_or_default()))?,
                    timestamp, kind.as_str(), base_platform],
            )?;
            let node_id = tx.last_insert_rowid();
            parents.push((depth, node_id));
            created_node_ids.push(node_id);
        }

        tx.commit()?;
        let created_count = created_node_ids.len();
        Ok(BatchCreateNodesResult { created_node_ids, created_count, warnings })
    }

    pub fn update_node(&self, input: UpdateNodeInput) -> Result<NodeSummary> {
        if let Some(title) = &input.title {
            ensure_named(title, "Title")?;
        }
        let layout_columns = input.layout_columns.map(validate_layout_columns).transpose()?;
        let tx = mutation(self.connection()?)?;
        if input.kind == Some(NodeKind::Parallel) {
            let parent_id: Option<i64> = require_row(tx.query_row(
                "SELECT parent_id FROM nodes WHERE id = ?1", [input.id], |row| row.get(0),
            ), "Node", input.id)?;
            if parent_id.is_none() {
                return Err(AppError::invalid(PARALLEL_ROOT_ERROR));
            }
        }
        if let Some(target) = input.platform_id {
            let (parent, current): (Option<i64>, i64) = require_row(tx.query_row(
                "SELECT parent_id, platform_id FROM nodes WHERE id = ?1",
                [input.id], |row| Ok((row.get(0)?, row.get(1)?)),
            ), "Node", input.id)?;
            if target != current {
                if parent.is_some() {
                    return Err(AppError::invalid("Only root chapters can switch platform"));
                }
                platforms::ensure_platform(&tx, target)?;
                let timestamp = now();
                let mut destination = siblings_in_platform(&tx, None, target)?;
                transfer_subtree(&tx, input.id, target, &timestamp)?;
                destination.push(input.id);
                order_siblings(&tx, &siblings_in_platform(&tx, None, current)?, &timestamp)?;
                order_siblings(&tx, &destination, &timestamp)?;
            }
        }
        changed(tx.execute(
            "UPDATE nodes SET title = coalesce(?2, title), condition_note = coalesce(?3, condition_note),
                    tags_json = coalesce(?4, tags_json), kind = coalesce(?5, kind), updated_at = ?6,
                    layout_columns = coalesce(?7, layout_columns) WHERE id = ?1",
            params![input.id, input.title, input.condition_note,
                input.tags.map(|tags| serde_json::to_string(&normalize_tags(tags))).transpose()?,
                input.kind.map(NodeKind::as_str), now(), layout_columns],
        )?, "Node", input.id)?;
        let summary = node(&tx, input.id)?;
        tx.commit()?;
        Ok(summary)
    }

    pub fn rename_node_tag(&self, old_tag: &str, new_tag: &str) -> Result<Vec<NodeSummary>> {
        let old_tag = old_tag.trim();
        let new_tag = new_tag.trim();
        ensure_named(old_tag, "Old tag")?;
        ensure_named(new_tag, "New tag")?;
        let conn = self.connection()?;
        if old_tag == new_tag {
            return list_nodes(conn);
        }
        change_node_tags(conn, |tags| {
            let tags = normalize_tags(tags);
            let renamed = normalize_tags(tags.iter().map(|tag| {
                if tag == old_tag { new_tag.to_owned() } else { tag.clone() }
            }).collect());
            (renamed != tags).then_some(renamed)
        })
    }

    pub fn delete_node_tag(&self, tag: &str) -> Result<Vec<NodeSummary>> {
        let tag = tag.trim();
        ensure_named(tag, "Tag")?;
        change_node_tags(self.connection()?, |mut tags| {
            let count = tags.len();
            tags.retain(|stored_tag| stored_tag.trim() != tag);
            (tags.len() != count).then_some(tags)
        })
    }

    pub fn move_node(&self, input: MoveNodeInput) -> Result<Vec<NodeSummary>> {
        let index = usize::try_from(input.new_sort_order)
            .map_err(|_| AppError::invalid("Sort order must be a nonnegative sibling index"))?;
        let tx = mutation(self.connection()?)?;
        let current = node(&tx, input.id)?;
        let old_parent = current.parent_id;
        let old_platform = current.platform_id;
        if let Some(parent) = input.new_parent_id {
            ensure_node(&tx, parent)?;
            let cycle: bool = tx.query_row(
                "WITH RECURSIVE ancestors(id) AS (
                     SELECT ?1 UNION SELECT n.parent_id FROM nodes n JOIN ancestors a ON n.id = a.id
                     WHERE n.parent_id IS NOT NULL
                 ) SELECT EXISTS(SELECT 1 FROM ancestors WHERE id = ?2)",
                params![parent, input.id], |row| row.get(0),
            )?;
            if cycle {
                return Err(AppError::new("NODE_CYCLE", "A node cannot be moved into its own subtree"));
            }
        }
        let requested = input.new_platform_id.or_else(|| input.new_parent_id.is_none().then_some(old_platform));
        let target_platform = destination_platform(&tx, input.new_parent_id, requested)?;
        let timestamp = now();
        if target_platform != old_platform {
            transfer_subtree(&tx, input.id, target_platform, &timestamp)?;
        }
        let mut destination = siblings_in_platform(&tx, input.new_parent_id, target_platform)?;
        destination.retain(|&id| id != input.id);
        destination.insert(index.min(destination.len()), input.id);
        tx.execute(
            "UPDATE nodes SET parent_id = ?2, updated_at = ?3,
                    kind = CASE WHEN ?2 IS NULL THEN 'normal' ELSE kind END WHERE id = ?1",
            params![input.id, input.new_parent_id, timestamp],
        )?;
        if old_parent != input.new_parent_id || old_platform != target_platform {
            order_siblings(&tx, &siblings_in_platform(&tx, old_parent, old_platform)?, &timestamp)?;
        }
        order_siblings(&tx, &destination, &timestamp)?;
        let summaries = list_nodes(&tx)?;
        tx.commit()?;
        Ok(summaries)
    }

    pub fn duplicate_node(&self, id: i64, include_children: bool) -> Result<Vec<NodeSummary>> {
        let tx = mutation(self.connection()?)?;
        let source = node(&tx, id)?;
        let parent = source.parent_id;
        let platform = source.platform_id;
        let mut peers = siblings_in_platform(&tx, parent, platform)?;
        let timestamp = now();
        let clone = duplicate_one(&tx, id, parent, &timestamp)?;
        let next = peers.iter().position(|&peer| peer == id)
            .ok_or_else(|| AppError::new("DATABASE_ERROR", "章节与所属平台不一致"))? + 1;
        peers.insert(next, clone);
        order_siblings(&tx, &peers, &timestamp)?;
        if include_children {
            let mut pending = vec![(id, clone)];
            while let Some((source, parent)) = pending.pop() {
                for child in siblings_in_platform(&tx, Some(source), platform)? {
                    pending.push((child, duplicate_one(&tx, child, Some(parent), &timestamp)?));
                }
            }
        }
        let summaries = list_nodes(&tx)?;
        tx.commit()?;
        Ok(summaries)
    }

    pub fn delete_node(&self, id: i64) -> Result<()> {
        let conn = self.connection()?;
        let tx = mutation(conn)?;
        let deleted = node(&tx, id)?;
        let parent = deleted.parent_id;
        let descendants = collect(&tx,
            "WITH RECURSIVE subtree(id, depth) AS (
                 SELECT ?1, 0 UNION ALL
                 SELECT n.id, s.depth + 1 FROM nodes n JOIN subtree s ON n.parent_id = s.id
             ) SELECT id FROM subtree ORDER BY depth DESC",
            [id], |row| row.get::<_, i64>(0),
        )?;
        {
            let mut stmt = tx.prepare("DELETE FROM nodes WHERE id = ?1")?;
            for descendant in descendants {
                stmt.execute([descendant])?;
            }
        }
        order_siblings(&tx, &siblings_in_platform(&tx, parent, deleted.platform_id)?, &now())?;
        storage::collect_unused_blobs(&tx)?;
        collect_unused_assets(&tx)?;
        tx.commit()?;
        storage::incremental_vacuum(conn)?;
        Ok(())
    }
}
