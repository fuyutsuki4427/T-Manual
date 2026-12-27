use super::*;
use crate::models::{PresetDto, UpsertVariableInput, VariableDefDto, VariableValues};
use rusqlite::params;
use std::collections::HashMap;

const VARIABLE_SELECT: &str = "
SELECT v.id, v.key, v.label, v.default_value, v.category, v.description,
       (SELECT count(*) FROM variable_bindings b WHERE b.variable_id = v.id)
FROM variable_defs v";

fn variable_row(row: &Row<'_>) -> rusqlite::Result<VariableDefDto> {
    Ok(VariableDefDto {
        id: row.get(0)?, key: row.get(1)?, label: row.get(2)?, default_value: row.get(3)?,
        category: row.get(4)?, description: row.get(5)?, binding_count: row.get(6)?,
    })
}

pub(super) fn ensure_variable(conn: &Connection, id: i64) -> Result<()> {
    require_row(conn.query_row("SELECT 1 FROM variable_defs WHERE id = ?1", [id], |_| Ok(())), "Variable", id)
}

fn ensure_preset(conn: &Connection, id: i64) -> Result<()> {
    require_row(conn.query_row("SELECT 1 FROM presets WHERE id = ?1", [id], |_| Ok(())), "Preset", id)
}

fn preset_row(row: &Row<'_>) -> rusqlite::Result<PresetDto> {
    Ok(PresetDto {
        id: row.get(0)?, name: row.get(1)?, description: row.get(2)?,
        updated_at: row.get(3)?, values: VariableValues::new(),
    })
}

fn preset_values(conn: &Connection, id: i64) -> Result<VariableValues> {
    Ok(collect(conn, "SELECT CAST(variable_id AS TEXT), value FROM preset_values WHERE preset_id = ?1",
        [id], |row| Ok((row.get(0)?, row.get(1)?)))?.into_iter().collect())
}

pub(crate) fn all_preset_values(conn: &Connection) -> Result<HashMap<i64, VariableValues>> {
    let mut query = conn.prepare(
        "SELECT preset_id, CAST(variable_id AS TEXT), value FROM preset_values",
    )?;
    let mut rows = query.query([])?;
    let mut values = HashMap::<i64, VariableValues>::new();
    while let Some(row) = rows.next()? {
        values.entry(row.get(0)?).or_default().insert(row.get(1)?, row.get(2)?);
    }
    Ok(values)
}

pub(super) fn apply_parameters(
    conn: &Connection,
    values: &mut VariableValues,
    preset_id: Option<i64>,
    overrides: Option<&VariableValues>,
) -> Result<()> {
    if let Some(id) = preset_id {
        ensure_preset(conn, id)?;
        values.extend(preset_values(conn, id)?);
    }
    if let Some(overrides) = overrides {
        values.extend(overrides.iter().map(|(key, value)| (key.clone(), value.clone())));
    }
    Ok(())
}

pub(super) fn preset(conn: &Connection, id: i64) -> Result<PresetDto> {
    let mut preset = require_row(conn.query_row(
        "SELECT id, name, description, updated_at FROM presets WHERE id = ?1", [id], preset_row,
    ), "Preset", id)?;
    preset.values = preset_values(conn, id)?;
    Ok(preset)
}

impl Database {
    pub fn list_variables(&self) -> Result<Vec<VariableDefDto>> {
        Ok(collect(self.connection()?, &format!("{VARIABLE_SELECT} ORDER BY v.id"), [], variable_row)?)
    }

    pub fn upsert_variable(&self, input: UpsertVariableInput) -> Result<VariableDefDto> {
        ensure_named(&input.key, "Variable key")?;
        ensure_named(&input.label, "Variable label")?;
        let tx = mutation(self.connection()?)?;
        let timestamp = now();
        let id = if let Some(id) = input.id {
            changed(tx.execute(
                "UPDATE variable_defs SET key = ?1, label = ?2, default_value = ?3,
                           category = ?4, description = ?5, updated_at = ?6 WHERE id = ?7",
                params![input.key, input.label, input.default_value, input.category,
                    input.description, timestamp, id],
            )?, "Variable", id)?;
            id
        } else {
            tx.execute(
                "INSERT INTO variable_defs(key, label, default_value, category, description, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![input.key, input.label, input.default_value, input.category, input.description, timestamp],
            )?;
            tx.last_insert_rowid()
        };
        let dto = tx.query_row(&format!("{VARIABLE_SELECT} WHERE v.id = ?1"), [id], variable_row)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn update_variable_description(&self, id: i64, description: String) -> Result<VariableDefDto> {
        let tx = mutation(self.connection()?)?;
        changed(
            tx.execute(
                "UPDATE variable_defs SET description = ?1, updated_at = ?2 WHERE id = ?3",
                params![description.trim(), now(), id],
            )?,
            "Variable",
            id,
        )?;
        let dto = tx.query_row(&format!("{VARIABLE_SELECT} WHERE v.id = ?1"), [id], variable_row)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn delete_variable(&self, id: i64) -> Result<()> {
        changed(self.connection()?.execute("DELETE FROM variable_defs WHERE id = ?1", [id])?, "Variable", id)
    }

    pub fn list_presets(&self) -> Result<Vec<PresetDto>> {
        let conn = self.connection()?;
        let mut presets = collect(conn, "SELECT id, name, description, updated_at FROM presets ORDER BY id",
            [], preset_row)?;
        let mut values = all_preset_values(conn)?;
        for preset in &mut presets {
            preset.values = values.remove(&preset.id).unwrap_or_default();
        }
        Ok(presets)
    }

    pub fn create_preset(&self, name: String, description: Option<String>, clone_from: Option<i64>) -> Result<PresetDto> {
        ensure_named(&name, "Preset name")?;
        let tx = mutation(self.connection()?)?;
        if let Some(id) = clone_from {
            ensure_preset(&tx, id)?;
        }
        tx.execute("INSERT INTO presets(name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![name, description.unwrap_or_default(), now()])?;
        let id = tx.last_insert_rowid();
        if let Some(source) = clone_from {
            tx.execute(
                "INSERT INTO preset_values(preset_id, variable_id, value)
                 SELECT ?1, variable_id, value FROM preset_values WHERE preset_id = ?2",
                [id, source],
            )?;
        }
        let dto = preset(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn update_preset(&self, id: i64, name: String, description: Option<String>) -> Result<PresetDto> {
        ensure_named(&name, "Preset name")?;
        let tx = mutation(self.connection()?)?;
        changed(tx.execute(
            "UPDATE presets SET name = ?2, description = coalesce(?3, description), updated_at = ?4 WHERE id = ?1",
            params![id, name, description, now()])?, "Preset", id)?;
        let dto = preset(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn set_preset_values(&self, preset_id: i64, values: VariableValues) -> Result<PresetDto> {
        self.save_preset_values(preset_id, values, true)
    }

    pub fn patch_preset_values(&self, preset_id: i64, values: VariableValues) -> Result<PresetDto> {
        self.save_preset_values(preset_id, values, false)
    }

    fn save_preset_values(&self, preset_id: i64, values: VariableValues, replace: bool) -> Result<PresetDto> {
        let tx = mutation(self.connection()?)?;
        ensure_preset(&tx, preset_id)?;
        if replace {
            tx.execute("DELETE FROM preset_values WHERE preset_id = ?1", [preset_id])?;
        }
        {
            let mut insert = tx.prepare(
                "INSERT INTO preset_values(preset_id, variable_id, value) VALUES (?1, ?2, ?3)
                 ON CONFLICT(preset_id, variable_id) DO UPDATE SET value = excluded.value",
            )?;
            for (key, value) in values {
                let id = key.parse::<i64>().ok().filter(|id| id.to_string() == key)
                    .ok_or_else(|| AppError::invalid(format!("Invalid decimal variable ID {key:?}")))?;
                ensure_variable(&tx, id)?;
                insert.execute(params![preset_id, id, value])?;
            }
        }
        tx.execute("UPDATE presets SET updated_at = ?2 WHERE id = ?1", params![preset_id, now()])?;
        let dto = preset(&tx, preset_id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn delete_preset(&self, id: i64) -> Result<()> {
        changed(self.connection()?.execute("DELETE FROM presets WHERE id = ?1", [id])?, "Preset", id)
    }
}
