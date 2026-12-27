use super::*;
use crate::models::*;
use crate::preassembly::new_id;
use rusqlite::params;

pub(crate) const PREASSEMBLY_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS preassembly_meta(
    id INTEGER PRIMARY KEY CHECK(id = 1),
    workspace_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    package_id TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1,
    title TEXT NOT NULL,
    source_file_path TEXT NULL,
    active_preset_id INTEGER NULL REFERENCES presets(id) ON DELETE SET NULL,
    local_revision INTEGER NOT NULL DEFAULT 1,
    last_packaged_revision INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    last_opened_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS preassembly_overrides(
    variable_id INTEGER PRIMARY KEY REFERENCES variable_defs(id) ON DELETE CASCADE,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS preassembly_notes(
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('global', 'chapter', 'gap')),
    node_id INTEGER NULL REFERENCES nodes(id) ON DELETE SET NULL,
    parent_id INTEGER NULL REFERENCES nodes(id) ON DELETE SET NULL,
    after_node_id INTEGER NULL REFERENCES nodes(id) ON DELETE SET NULL,
    before_node_id INTEGER NULL REFERENCES nodes(id) ON DELETE SET NULL,
    anchor_preference TEXT NOT NULL DEFAULT 'before' CHECK(anchor_preference IN ('before', 'after')),
    sort_order INTEGER NOT NULL DEFAULT 0,
    body TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending', 'done')),
    reply TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS preassembly_node_tasks(
    node_id INTEGER PRIMARY KEY REFERENCES nodes(id) ON DELETE CASCADE,
    included INTEGER NOT NULL DEFAULT 1 CHECK(included IN (0, 1)),
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending', 'done')),
    completed_at TEXT NULL,
    updated_at TEXT NOT NULL
);
"#;

const NOTE_COLUMNS: &str = "id, kind, node_id, parent_id, after_node_id, before_node_id,
    anchor_preference, sort_order, body, status, reply, created_at, updated_at";
const TASK_COLUMNS: &str = "node_id, included, status, completed_at, updated_at";

fn note_row(row: &Row<'_>) -> rusqlite::Result<PreassemblyNoteDto> {
    Ok(PreassemblyNoteDto {
        id: row.get(0)?, kind: row.get(1)?, node_id: row.get(2)?, parent_id: row.get(3)?,
        after_node_id: row.get(4)?, before_node_id: row.get(5)?, anchor_preference: row.get(6)?,
        sort_order: row.get(7)?, body: row.get(8)?, status: row.get(9)?, reply: row.get(10)?,
        created_at: row.get(11)?, updated_at: row.get(12)?,
    })
}

fn task_row(row: &Row<'_>) -> rusqlite::Result<PreassemblyNodeTaskDto> {
    Ok(PreassemblyNodeTaskDto {
        node_id: row.get(0)?, included: row.get(1)?, status: row.get(2)?,
        completed_at: row.get(3)?, updated_at: row.get(4)?,
    })
}

fn note(conn: &Connection, id: &str) -> Result<Option<PreassemblyNoteDto>> {
    Ok(conn.query_row(
        &format!("SELECT {NOTE_COLUMNS} FROM preassembly_notes WHERE id = ?1"), [id], note_row,
    ).optional()?)
}

fn missing_note(id: &str) -> AppError {
    AppError::new("NOT_FOUND", format!("Preassembly note {id} was not found"))
}

pub(crate) fn validate_note(note: &PreassemblyNoteDto) -> Result<()> {
    ensure_named(&note.id, "Note ID")?;
    if !matches!(note.kind.as_str(), "global" | "chapter" | "gap") {
        return Err(AppError::invalid("Invalid preassembly note kind"));
    }
    validate_status(&note.status)?;
    if !matches!(note.anchor_preference.as_str(), "before" | "after") {
        return Err(AppError::invalid("Invalid preassembly note anchor preference"));
    }
    Ok(())
}

fn validate_status(status: &str) -> Result<()> {
    if !matches!(status, "pending" | "done") {
        return Err(AppError::invalid("Invalid preassembly status"));
    }
    Ok(())
}

pub(crate) fn insert_note(conn: &Connection, note: &PreassemblyNoteDto) -> Result<()> {
    validate_note(note)?;
    conn.execute(
        &format!("INSERT INTO preassembly_notes({NOTE_COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, node_id=excluded.node_id,
         parent_id=excluded.parent_id, after_node_id=excluded.after_node_id,
         before_node_id=excluded.before_node_id, anchor_preference=excluded.anchor_preference,
         sort_order=excluded.sort_order, body=excluded.body, status=excluded.status,
         reply=excluded.reply, updated_at=excluded.updated_at"),
        params![note.id, note.kind, note.node_id, note.parent_id, note.after_node_id,
            note.before_node_id, note.anchor_preference, note.sort_order, note.body,
            note.status, note.reply, note.created_at, note.updated_at],
    )?;
    Ok(())
}

pub(crate) fn variable_id(key: &str) -> Result<i64> {
    key.parse::<i64>().ok().filter(|id| id.to_string() == key)
        .ok_or_else(|| AppError::invalid(format!("Invalid decimal variable ID {key:?}")))
}

fn anchored_parent(conn: &Connection, node_id: Option<i64>) -> Result<Option<Option<i64>>> {
    match node_id {
        Some(id) => Ok(conn.query_row("SELECT parent_id FROM nodes WHERE id = ?1", [id],
            |row| row.get(0)).optional()?),
        None => Ok(None),
    }
}

impl Database {
    pub(crate) fn open_existing_preassembly(path: &Path, id: &str) -> Result<Self> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let actual: String = conn.query_row(
            "SELECT workspace_id FROM preassembly_meta WHERE id = 1", [], |row| row.get(0),
        )?;
        if actual != id {
            return Err(AppError::new("WORKSPACE_NOT_FOUND", "Workspace identity does not match its directory"));
        }
        configure(&conn)?;
        migrations::run(&conn)?;
        Ok(Self { conn: Some(conn), capture_staging_attached: Default::default(), path: path.to_owned() })
    }

    pub(crate) fn open_preassembly(path: &Path) -> Result<Self> {
        let db = Self::open(path)?;
        db.ensure_preassembly_schema()?;
        Ok(db)
    }

    pub(crate) fn is_preassembly_open(&self) -> bool {
        self.conn.is_some()
    }

    pub(crate) fn close_preassembly(&mut self) -> Result<()> {
        if let Some(conn) = self.conn.take() {
            if let Err((conn, error)) = conn.close() {
                self.conn = Some(conn);
                return Err(error.into());
            }
        }
        Ok(())
    }

    pub(crate) fn ensure_preassembly_schema(&self) -> Result<()> {
        self.connection()?.execute_batch(PREASSEMBLY_SCHEMA)?;
        Ok(())
    }

    pub(crate) fn preassembly_write<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let tx = rusqlite::Transaction::new_unchecked(self.connection()?, rusqlite::TransactionBehavior::Immediate)?;
        let result = f(self)?;
        self.bump_preassembly_revision()?;
        tx.commit()?;
        Ok(result)
    }

    pub(crate) fn bump_preassembly_revision(&self) -> Result<()> {
        let updated = self.connection()?.execute(
            "UPDATE preassembly_meta SET local_revision = local_revision + 1, updated_at = ?1
             WHERE id = 1 AND local_revision < 9223372036854775807",
            [now()],
        )?;
        if updated != 1 {
            return Err(AppError::new("DATABASE_ERROR", "Cannot increment preassembly revision"));
        }
        Ok(())
    }

    pub(crate) fn preassembly_summary(&self) -> Result<PreassemblyWorkspaceSummary> {
        Ok(self.connection()?.query_row(
            "SELECT workspace_id, project_id, package_id, revision, title, source_file_path,
                    active_preset_id, local_revision, last_packaged_revision, created_at, updated_at,
                    last_opened_at, (SELECT count(*) FROM nodes), (SELECT count(*) FROM fragments),
                    (SELECT count(*) FROM preassembly_node_tasks WHERE status = 'done'),
                    (SELECT count(*) FROM preassembly_notes WHERE status = 'pending'),
                    (SELECT count(*) FROM preassembly_notes)
             FROM preassembly_meta WHERE id = 1",
            [], |row| {
                let local_revision = row.get(7)?;
                let last_packaged_revision = row.get(8)?;
                Ok(PreassemblyWorkspaceSummary {
                    workspace_id: row.get(0)?, project_id: row.get(1)?, package_id: row.get(2)?,
                    revision: row.get(3)?, title: row.get(4)?, source_file_path: row.get(5)?,
                    active_preset_id: row.get(6)?, local_revision, last_packaged_revision,
                    has_unpackaged_changes: local_revision > last_packaged_revision,
                    created_at: row.get(9)?, updated_at: row.get(10)?, last_opened_at: row.get(11)?,
                    total_node_count: row.get(12)?, fragment_node_count: row.get(13)?,
                    done_node_count: row.get(14)?, pending_note_count: row.get(15)?,
                    total_note_count: row.get(16)?,
                })
            },
        )?)
    }

    pub(crate) fn touch_preassembly_opened(&self) -> Result<PreassemblyWorkspaceSummary> {
        self.connection()?.execute("UPDATE preassembly_meta SET last_opened_at = ?1 WHERE id = 1", [now()])?;
        self.preassembly_summary()
    }

    pub(crate) fn preassembly_state(&self, touch_opened: bool) -> Result<PreassemblyWorkspaceState> {
        self.preassembly_state_for_lang(touch_opened, None)
    }

    pub(crate) fn preassembly_state_for_lang(
        &self, touch_opened: bool, lang: Option<&str>,
    ) -> Result<PreassemblyWorkspaceState> {
        let mut state = self.preassembly_details(touch_opened)?;
        state.nodes = self.list_nodes_for_lang(lang)?;
        Ok(state)
    }

    // The editor already owns the language-specific tree. Package snapshots
    // query nodes separately because they need every language and raw asset.
    pub(crate) fn preassembly_details(&self, touch_opened: bool) -> Result<PreassemblyWorkspaceState> {
        let summary = if touch_opened { self.touch_preassembly_opened()? } else { self.preassembly_summary()? };
        let conn = self.connection()?;
        let overrides = collect(conn,
            "SELECT CAST(variable_id AS TEXT), value FROM preassembly_overrides",
            [], |row| Ok((row.get(0)?, row.get(1)?)),
        )?.into_iter().collect();
        let notes = collect(conn,
            &format!("SELECT {NOTE_COLUMNS} FROM preassembly_notes ORDER BY sort_order, id"), [], note_row)?;
        let node_tasks = collect(conn,
            &format!("SELECT {TASK_COLUMNS} FROM preassembly_node_tasks ORDER BY node_id"), [], task_row)?;
        Ok(PreassemblyWorkspaceState { summary, overrides, notes, node_tasks, nodes: Vec::new() })
    }

    pub(crate) fn update_preassembly_meta(&self, input: UpdatePreassemblyMetaInput) -> Result<PreassemblyWorkspaceSummary> {
        self.preassembly_write(|db| {
            if let Some(title) = &input.title {
                ensure_named(title, "Title")?;
            }
            db.connection()?.execute(
                "UPDATE preassembly_meta SET title = coalesce(?1, title),
                 active_preset_id = CASE WHEN ?2 THEN ?3 ELSE active_preset_id END WHERE id = 1",
                params![input.title, input.update_active_preset, input.active_preset_id],
            )?;
            if let Some(overrides) = input.overrides {
                let conn = db.connection()?;
                conn.execute("DELETE FROM preassembly_overrides", [])?;
                let timestamp = now();
                let mut insert = conn.prepare(
                    "INSERT INTO preassembly_overrides(variable_id, value, updated_at) VALUES (?1, ?2, ?3)",
                )?;
                for (key, value) in overrides {
                    insert.execute(params![variable_id(&key)?, value, timestamp])?;
                }
            }
            Ok(())
        })?;
        self.preassembly_summary()
    }

    // Run inside the workspace write transaction, before ON DELETE SET NULL
    // removes the link between the active preset and its temporary values.
    pub(crate) fn delete_preassembly_preset(&self, id: i64) -> Result<()> {
        self.connection()?.execute(
            "DELETE FROM preassembly_overrides
             WHERE EXISTS (SELECT 1 FROM preassembly_meta WHERE active_preset_id = ?1)",
            [id],
        )?;
        self.delete_preset(id)
    }

    pub(crate) fn set_preassembly_overrides(&self, overrides: VariableValues) -> Result<PreassemblyWorkspaceSummary> {
        self.update_preassembly_meta(UpdatePreassemblyMetaInput {
            title: None, active_preset_id: None, update_active_preset: false, overrides: Some(overrides),
        })
    }

    pub(crate) fn upsert_preassembly_note(&self, input: UpsertPreassemblyNoteInput) -> Result<PreassemblyNoteMutationResult> {
        let note = self.preassembly_write(|db| {
            let conn = db.connection()?;
            let id = input.id.filter(|id| !id.is_empty()).unwrap_or_else(new_id);
            let previous = note(conn, &id)?;
            let timestamp = now();
            let note = PreassemblyNoteDto {
                id, kind: input.kind, node_id: input.node_id, parent_id: input.parent_id,
                after_node_id: input.after_node_id, before_node_id: input.before_node_id,
                anchor_preference: input.anchor_preference
                    .or_else(|| previous.as_ref().map(|note| note.anchor_preference.clone()))
                    .unwrap_or_else(|| "before".into()),
                sort_order: input.sort_order.or_else(|| previous.as_ref().map(|note| note.sort_order)).unwrap_or(0),
                body: input.body,
                status: input.status.or_else(|| previous.as_ref().map(|note| note.status.clone()))
                    .unwrap_or_else(|| "pending".into()),
                reply: input.reply.or_else(|| previous.as_ref().map(|note| note.reply.clone())).unwrap_or_default(),
                created_at: previous.map_or_else(|| timestamp.clone(), |note| note.created_at),
                updated_at: timestamp,
            };
            insert_note(conn, &note)?;
            Ok(note)
        })?;
        Ok(PreassemblyNoteMutationResult { note, summary: self.preassembly_summary()? })
    }

    pub(crate) fn delete_preassembly_note(&self, note_id: &str) -> Result<PreassemblyWorkspaceSummary> {
        self.preassembly_write(|db| {
            if db.connection()?.execute("DELETE FROM preassembly_notes WHERE id = ?1", [note_id])? == 0 {
                return Err(missing_note(note_id));
            }
            Ok(())
        })?;
        self.preassembly_summary()
    }

    pub(crate) fn set_preassembly_node_task(&self, node_id: i64, included: Option<bool>, status: Option<String>) -> Result<PreassemblyNodeTaskMutationResult> {
        let task = self.preassembly_write(|db| {
            if let Some(status) = &status {
                validate_status(status)?;
            }
            let conn = db.connection()?;
            nodes::ensure_node(conn, node_id)?;
            Ok(conn.query_row(
                &format!("INSERT INTO preassembly_node_tasks(node_id, included, status, completed_at, updated_at)
                 VALUES (?1, coalesce(?2, 1), coalesce(?3, 'pending'),
                         CASE WHEN ?3 = 'done' THEN ?4 END, ?4)
                 ON CONFLICT(node_id) DO UPDATE SET included = coalesce(?2, included),
                 status = coalesce(?3, status), completed_at = CASE coalesce(?3, status)
                     WHEN 'done' THEN coalesce(completed_at, ?4) END, updated_at = ?4
                 RETURNING {TASK_COLUMNS}"),
                params![node_id, included, status, now()], task_row,
            )?)
        })?;
        Ok(PreassemblyNodeTaskMutationResult { task, summary: self.preassembly_summary()? })
    }

    pub(crate) fn ensure_preassembly_node_tasks(&self) -> Result<()> {
        self.connection()?.execute(
            "INSERT INTO preassembly_node_tasks(node_id, updated_at)
             SELECT n.id, ?1 FROM nodes n LEFT JOIN preassembly_node_tasks t ON t.node_id = n.id
             WHERE t.node_id IS NULL", [now()],
        )?;
        Ok(())
    }

    pub(crate) fn create_node_from_gap_note(&self, note_id: &str, title: String) -> Result<CreateNodeFromGapNoteResult> {
        let node = self.preassembly_write(|db| {
            let conn = db.connection()?;
            let gap = note(conn, note_id)?.ok_or_else(|| missing_note(note_id))?;
            if gap.kind != "gap" {
                return Err(AppError::invalid("Only a gap note can create a chapter"));
            }
            let before_parent = anchored_parent(conn, gap.before_node_id)?;
            let after_parent = anchored_parent(conn, gap.after_node_id)?;
            let parent = gap.parent_id.or_else(|| before_parent.or(after_parent).flatten());
            let anchor_platform: Option<i64> = parent
                .or(gap.before_node_id)
                .or(gap.after_node_id)
                .and_then(|anchor_id| {
                    conn.query_row(
                        "SELECT platform_id FROM nodes WHERE id = ?1",
                        [anchor_id],
                        |row| row.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten()
                });
            let target_platform = match anchor_platform {
                Some(pid) => pid,
                None => conn.query_row(
                    "SELECT id FROM platforms WHERE is_default = 1 ORDER BY sort_order, id LIMIT 1",
                    [],
                    |row| row.get(0),
                )?,
            };
            let mut siblings = nodes::siblings_in_platform(conn, parent, target_platform)?;
            let index = siblings.iter().position(|id| Some(*id) == gap.before_node_id)
                .or_else(|| siblings.iter().position(|id| Some(*id) == gap.after_node_id).map(|index| index + 1))
                .unwrap_or(siblings.len());
            let node = db.create_node(CreateNodeInput {
                layout_columns: None,
                parent_id: parent,
                platform_id: if parent.is_none() { Some(target_platform) } else { None },
                kind: Some(NodeKind::Normal),
                title,
                condition_note: None,
                tags: None,
            })?;
            siblings.insert(index, node.id);
            let timestamp = now();
            nodes::order_siblings(conn, &siblings, &timestamp)?;
            conn.execute(
                "UPDATE preassembly_notes SET kind = 'chapter', node_id = ?2, parent_id = NULL,
                 before_node_id = NULL, after_node_id = NULL, updated_at = ?3 WHERE id = ?1",
                params![note_id, node.id, timestamp],
            )?;
            db.ensure_preassembly_node_tasks()?;
            nodes::node(conn, node.id)
        })?;
        let state = self.preassembly_state(false)?;
        Ok(CreateNodeFromGapNoteResult {
            node, nodes: state.nodes, notes: state.notes, node_tasks: state.node_tasks, summary: state.summary,
        })
    }

    pub(crate) fn mark_preassembly_packaged(
        &self, revision: i64, package_id: &str, path: &str, snapshot_local_revision: i64,
    ) -> Result<PreassemblyWorkspaceSummary> {
        self.connection()?.execute(
            "UPDATE preassembly_meta SET revision = ?1, package_id = ?2, source_file_path = ?3,
             last_packaged_revision = ?4 WHERE id = 1",
            params![revision, package_id, path, snapshot_local_revision],
        )?;
        self.preassembly_summary()
    }
}
