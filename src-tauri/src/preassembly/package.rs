use super::{new_id, sha256};
use crate::db::{collect, json_column, now, preassembly, storage, Database};
use crate::db::languages::{register_fragment_languages, DEFAULT_LANG};
use crate::error::{AppError, Result};
use crate::models::*;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const FORMAT: &str = "tmanual.preassembly";
const VERSION: u32 = 1;
const MANIFEST: &str = "manifest.json";
const DOCUMENT: &str = "preassembly.json";
const MAX_ENTRIES: usize = 50_000;
const MAX_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    pub(crate) format: String,
    pub(crate) format_version: u32,
    pub(crate) min_reader_version: u32,
    pub(crate) project_id: String,
    pub(crate) package_id: String,
    pub(crate) revision: i64,
    pub(crate) title: String,
    pub(crate) created_at: String,
    pub(crate) producer_version: String,
    pub(crate) stats: Stats,
    pub(crate) entries: Vec<Entry>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stats {
    pub(crate) node_count: i64,
    pub(crate) fragment_count: i64,
    pub(crate) parallel_node_count: i64,
    pub(crate) variable_count: i64,
    pub(crate) preset_count: i64,
    pub(crate) note_count: i64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
}

#[derive(Debug, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Document {
    project_id: String,
    package_id: String,
    revision: i64,
    title: String,
    created_at: String,
    active_preset_id: Option<i64>,
    overrides: BTreeMap<String,String>,
    nodes: Vec<PackNode>,
    #[serde(default)]
    platforms: Vec<PackPlatform>,
    fragments: Vec<PackFragment>,
    #[serde(default)]
    languages: Vec<PackLanguage>,
    preview_assets: Vec<PackPreviewAsset>,
    parallel_images: Vec<PackParallelImage>,
    variables: Vec<PackVariable>,
    presets: Vec<PackPreset>,
    bindings: Vec<PackBinding>,
    global_exclusions: Vec<PackExclusion>,
    notes: Vec<PreassemblyNoteDto>,
    node_tasks: Vec<PreassemblyNodeTaskDto>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackNode {
    id: i64,
    parent_id: Option<i64>,
    sort_order: i64,
    title: String,
    condition_note: String,
    tags: Vec<String>,
    kind: String,
    #[serde(default = "default_layout_columns")]
    layout_columns: i64,
    created_at: String,
    updated_at: String,
    #[serde(default)]
    platform_id: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackPlatform { id: i64, name: String, code: String, description: String, color: String, sort_order: i64, is_default: bool, created_at: String, updated_at: String }

fn default_layout_columns() -> i64 {
    1
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackFragment {
    id: i64,
    node_id: i64,
    #[serde(default = "default_pack_lang")]
    lang: String,
    content_hash: String,
    parser_version: i64,
    plain_text: String,
    preview_html: Option<String>,
    rtf_meta_json: String,
    global_decoupled: bool,
    created_at: String,
    updated_at: String,
    asset_hashes: Vec<String>,
}

fn default_pack_lang() -> String {
    DEFAULT_LANG.to_owned()
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackLanguage {
    code: String,
    name: String,
    short_label: String,
    sort_order: i64,
    is_default: bool,
    is_builtin: bool,
    created_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackPreviewAsset {
    content_hash: String,
    mime_type: String,
    asset_path: String,
    sha256: String,
    created_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackParallelImage {
    id: i64,
    node_id: i64,
    content_hash: String,
    mime_type: String,
    width: Option<u32>,
    height: Option<u32>,
    bytes_len: i64,
    asset_path: String,
    sha256: String,
    note: String,
    sort_order: i64,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackVariable {
    id: i64,
    key: String,
    label: String,
    default_value: String,
    category: String,
    description: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackPreset {
    id: i64,
    name: String,
    description: String,
    values: BTreeMap<String,String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackBinding {
    id: i64,
    fragment_id: Option<i64>,
    variable_id: i64,
    mode: String,
    source_text: String,
    scope: String,
    locator_json: Option<String>,
    created_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PackExclusion {
    fragment_id: i64,
    binding_id: i64,
    created_at: String,
}

pub(crate) struct Package {
    document: Document,
    payloads: BTreeMap<String, Vec<u8>>,
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::new("INVALID_PREASSEMBLY_PACKAGE", message)
}

fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn blob_path(hash: &str) -> String {
    format!("blobs/{hash}.rtf")
}

fn asset_path(hash: &str) -> String {
    format!("assets/{hash}.bin")
}

fn path_hash(path: &str) -> Option<&str> {
    path.strip_prefix("blobs/").and_then(|hash| hash.strip_suffix(".rtf"))
        .or_else(|| path.strip_prefix("assets/").and_then(|hash| hash.strip_suffix(".bin")))
        .filter(|hash| is_hex(hash, 64))
}

fn allowed_path(path: &str) -> bool {
    matches!(path, MANIFEST | DOCUMENT) || path_hash(path).is_some()
}

impl Document {
    fn stats(&self) -> Stats {
        Stats {
            node_count: self.nodes.len() as i64,
            fragment_count: self.fragments.len() as i64,
            parallel_node_count: self.nodes.iter().filter(|node| node.kind == "parallel").count() as i64,
            variable_count: self.variables.len() as i64,
            preset_count: self.presets.len() as i64,
            note_count: self.notes.len() as i64,
        }
    }

    fn validate_manifest(&self, manifest: &Manifest) -> Result<()> {
        if self.project_id != manifest.project_id || self.package_id != manifest.package_id
            || self.revision != manifest.revision || self.title != manifest.title
            || self.created_at != manifest.created_at || self.stats() != manifest.stats
        {
            return Err(invalid("Document metadata does not match its manifest"));
        }
        Ok(())
    }
}

fn parent_first(nodes: &[PackNode]) -> Result<Vec<&PackNode>> {
    let mut ids = HashSet::new();
    let mut children = HashMap::<Option<i64>, Vec<&PackNode>>::new();
    for node in nodes {
        if !ids.insert(node.id)
            || !matches!(node.kind.as_str(), "normal" | "parallel")
            || (node.parent_id.is_none() && node.kind == "parallel")
        {
            return Err(invalid("Invalid or duplicate chapter"));
        }
        children.entry(node.parent_id).or_default().push(node);
    }
    let mut queue = VecDeque::from(children.remove(&None).unwrap_or_default());
    let mut ordered = Vec::with_capacity(nodes.len());
    while let Some(node) = queue.pop_front() {
        ordered.push(node);
        if let Some(children) = children.remove(&Some(node.id)) {
            queue.extend(children);
        }
    }
    if ordered.len() != nodes.len() {
        return Err(invalid("Chapter tree contains a cycle or a missing parent"));
    }
    Ok(ordered)
}

fn add_asset(payloads: &mut BTreeMap<String, Vec<u8>>, raw: Vec<u8>) -> (String, String) {
    let hash = sha256(&raw);
    let path = asset_path(&hash);
    payloads.entry(path.clone()).or_insert(raw);
    (path, hash)
}

fn snapshot(
    db: &Database, mut document: Document, selected: Option<&HashSet<i64>>,
) -> Result<Package> {
    let conn = db.connection()?;
    let mut payloads = BTreeMap::new();
    document.nodes = collect(conn,
        "SELECT id, parent_id, sort_order, title, condition_note, tags_json, kind, created_at, updated_at, layout_columns, platform_id
         FROM nodes ORDER BY id", [], |row| Ok(PackNode {
            id: row.get(0)?, parent_id: row.get(1)?, sort_order: row.get(2)?, title: row.get(3)?,
            condition_note: row.get(4)?, tags: json_column(row, 5)?, kind: row.get(6)?,
            created_at: row.get(7)?, updated_at: row.get(8)?, layout_columns: row.get(9)?, platform_id: row.get(10)?,
        }))?;
    let content_ids = if let Some(selected) = selected {
        let parents: HashMap<_, _> = document.nodes.iter().map(|node| (node.id, node.parent_id)).collect();
        let mut closure = HashSet::new();
        for &id in selected {
            let mut current = Some(id);
            while let Some(id) = current {
                current = *parents.get(&id).ok_or_else(|| AppError::missing("Node", id))?;
                if !closure.insert(id) {
                    break;
                }
            }
        }
        document.nodes.retain(|node| closure.contains(&node.id));
        selected.iter().copied().collect::<BTreeSet<_>>()
    } else {
        document.nodes.iter().map(|node| node.id).collect()
    };
    parent_first(&document.nodes)?;
    let platform_filter = if selected.is_some() { Some(document.nodes.iter().filter_map(|n| n.platform_id).collect::<HashSet<_>>()) } else { None };
    document.platforms = collect(conn, "SELECT id,name,code,description,color,sort_order,is_default,created_at,updated_at FROM platforms ORDER BY sort_order,id", [], |row| Ok(PackPlatform { id:row.get(0)?, name:row.get(1)?, code:row.get(2)?, description:row.get(3)?, color:row.get(4)?, sort_order:row.get(5)?, is_default:row.get(6)?, created_at:row.get(7)?, updated_at:row.get(8)? }))?;
    if let Some(ids) = platform_filter { document.platforms.retain(|p| ids.contains(&p.id)); }
    let node_ids = serde_json::to_string(&content_ids)?;

    document.languages = collect(conn,
        "SELECT code, name, short_label, sort_order, is_default, is_builtin, created_at
         FROM languages ORDER BY sort_order, code", [], |row| Ok(PackLanguage {
            code: row.get(0)?, name: row.get(1)?, short_label: row.get(2)?, sort_order: row.get(3)?,
            is_default: row.get(4)?, is_builtin: row.get(5)?, created_at: row.get(6)?,
        }))?;
    let mut fragments = conn.prepare(
        "SELECT id, node_id, content_hash, parser_version, plain_text, preview_html, rtf_meta_json,
                global_decoupled, created_at, updated_at, lang
         FROM fragments WHERE node_id IN (SELECT value FROM json_each(?1)) ORDER BY id",
    )?;
    let mut rows = fragments.query([&node_ids])?;
    let mut assets = BTreeSet::new();
    while let Some(row) = rows.next()? {
        let node_id = row.get(1)?;
        let hash: String = row.get(2)?;
        let id = row.get(0)?;
        let raw = db.raw_fragment_by_id(id)?;
        if sha256(&raw) != hash {
            return Err(invalid("Stored RTF hash does not match its bytes"));
        }
        payloads.entry(blob_path(&hash)).or_insert(raw);
        let asset_hashes: Vec<String> = collect(conn,
            "SELECT asset_hash FROM fragment_assets WHERE fragment_id = ?1 ORDER BY asset_hash",
            [id], |row| row.get(0),
        )?;
        assets.extend(asset_hashes.iter().cloned());
        document.fragments.push(PackFragment {
            id, node_id, lang: row.get(10)?, content_hash: hash, parser_version: row.get(3)?, plain_text: row.get(4)?,
            preview_html: row.get(5)?, rtf_meta_json: row.get(6)?, global_decoupled: row.get(7)?,
            created_at: row.get(8)?, updated_at: row.get(9)?, asset_hashes,
        });
    }
    let mut preview = conn.prepare(
        "SELECT mime_type, data, created_at FROM preview_assets WHERE content_hash = ?1",
    )?;
    for hash in assets {
        let (mime_type, data, created_at) = preview.query_row([&hash], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        let (asset_path, sha256) = add_asset(&mut payloads, storage::decode_preview_asset(data)?);
        document.preview_assets.push(PackPreviewAsset { content_hash: hash, mime_type, asset_path, sha256, created_at });
    }

    let mut images = conn.prepare(
        "SELECT id, node_id, content_hash, mime_type, width, height, bytes_len, note, sort_order,
                created_at, updated_at, data
         FROM node_parallel_images WHERE node_id IN (SELECT value FROM json_each(?1)) ORDER BY id",
    )?;
    let mut rows = images.query([&node_ids])?;
    while let Some(row) = rows.next()? {
        let raw = storage::decode_asset_with_limit(row.get(11)?, crate::db::parallel_images::PARALLEL_IMAGE_LIMIT as u64)?;
        let (asset_path, sha256) = add_asset(&mut payloads, raw);
        document.parallel_images.push(PackParallelImage {
            id: row.get(0)?, node_id: row.get(1)?, content_hash: row.get(2)?, mime_type: row.get(3)?,
            width: row.get(4)?, height: row.get(5)?, bytes_len: row.get(6)?, asset_path, sha256,
            note: row.get(7)?, sort_order: row.get(8)?, created_at: row.get(9)?, updated_at: row.get(10)?,
        });
    }

    document.variables = collect(conn,
        "SELECT id, key, label, default_value, category, description, created_at, updated_at
         FROM variable_defs ORDER BY id", [], |row| Ok(PackVariable {
            id: row.get(0)?, key: row.get(1)?, label: row.get(2)?, default_value: row.get(3)?,
            category: row.get(4)?, description: row.get(5)?, created_at: row.get(6)?, updated_at: row.get(7)?,
        }))?;
    document.presets = collect(conn,
        "SELECT id, name, description, created_at, updated_at FROM presets ORDER BY id",
        [], |row| Ok(PackPreset {
            id: row.get(0)?, name: row.get(1)?, description: row.get(2)?, created_at: row.get(3)?,
            updated_at: row.get(4)?, values: BTreeMap::new(),
        }))?;
    for preset in &mut document.presets {
        preset.values = collect(conn,
            "SELECT CAST(variable_id AS TEXT), value FROM preset_values WHERE preset_id = ?1",
            [preset.id], |row| Ok((row.get(0)?, row.get(1)?)),
        )?.into_iter().collect();
    }
    document.bindings = collect(conn,
        "SELECT id, fragment_id, variable_id, mode, source_text, scope, locator_json, created_at
         FROM variable_bindings WHERE mode = 'global_text' OR fragment_id IN (
             SELECT id FROM fragments WHERE node_id IN (SELECT value FROM json_each(?1))
         ) ORDER BY id", [&node_ids], |row| Ok(PackBinding {
            id: row.get(0)?, fragment_id: row.get(1)?, variable_id: row.get(2)?, mode: row.get(3)?,
            source_text: row.get(4)?, scope: row.get(5)?, locator_json: row.get(6)?, created_at: row.get(7)?,
        }))?;
    document.global_exclusions = collect(conn,
        "SELECT fragment_id, binding_id, created_at FROM fragment_global_exclusions
         WHERE fragment_id IN (SELECT id FROM fragments WHERE node_id IN (SELECT value FROM json_each(?1)))
         ORDER BY fragment_id, binding_id", [&node_ids], |row| Ok(PackExclusion {
            fragment_id: row.get(0)?, binding_id: row.get(1)?, created_at: row.get(2)?,
        }))?;

    if document.active_preset_id.is_some_and(|id| !document.presets.iter().any(|preset| preset.id == id)) {
        return Err(AppError::invalid("Invalid active preassembly preset"));
    }
    let variable_ids: HashSet<_> = document.variables.iter().map(|var| var.id).collect();
    for key in document.overrides.keys() {
        if !variable_ids.contains(&preassembly::variable_id(key)?) {
            return Err(AppError::invalid(format!("Unknown override variable {key}")));
        }
    }
    Ok(Package { document, payloads })
}

pub(crate) fn snapshot_master(db: &Database, input: ExportPreassemblyFromMasterInput) -> Result<(Package, String)> {
    let selected: HashSet<_> = input.selected_node_ids.into_iter().collect();
    if selected.is_empty() || input.title.trim().is_empty() {
        return Err(AppError::invalid("A preassembly title and at least one selected chapter are required"));
    }
    let tx = db.connection()?.unchecked_transaction()?;
    let timestamp = now();
    let mut package = snapshot(db, Document {
        project_id: new_id(), package_id: new_id(), revision: 1, title: input.title,
        created_at: timestamp.clone(), active_preset_id: input.active_preset_id,
        overrides: input.overrides.into_iter().collect(), ..Document::default()
    }, Some(&selected))?;
    let doc = &mut package.document;
    let packaged: HashSet<_> = doc.nodes.iter().map(|node| node.id).collect();
    let valid = |id: Option<i64>| id.filter(|id| packaged.contains(id));
    let mut note_ids = HashSet::new();
    for input in input.notes {
        let mut note = PreassemblyNoteDto {
            id: input.id.filter(|id| !id.is_empty()).unwrap_or_else(new_id), kind: input.kind,
            node_id: valid(input.node_id), parent_id: valid(input.parent_id),
            after_node_id: valid(input.after_node_id), before_node_id: valid(input.before_node_id),
            anchor_preference: input.anchor_preference.unwrap_or_else(|| "before".into()),
            sort_order: input.sort_order.unwrap_or(0), body: input.body, status: "pending".into(),
            reply: String::new(), created_at: timestamp.clone(), updated_at: timestamp.clone(),
        };
        preassembly::validate_note(&note)?;
        match note.kind.as_str() {
            "global" => {
                note.node_id = None;
                note.parent_id = None;
                note.after_node_id = None;
                note.before_node_id = None;
            }
            "chapter" if note.node_id.is_none() => continue,
            "gap" if note.parent_id.is_none() && note.after_node_id.is_none() && note.before_node_id.is_none()
                && (input.parent_id.is_some() || input.after_node_id.is_some() || input.before_node_id.is_some()) => continue,
            _ => {}
        }
        if !note_ids.insert(note.id.clone()) {
            return Err(AppError::invalid("Duplicate preassembly note ID"));
        }
        doc.notes.push(note);
    }
    doc.node_tasks = doc.nodes.iter().map(|node| PreassemblyNodeTaskDto {
        node_id: node.id, included: selected.contains(&node.id), status: "pending".into(),
        completed_at: None, updated_at: timestamp.clone(),
    }).collect();
    tx.commit()?;
    Ok((package, input.target_path))
}

pub(crate) fn snapshot_workspace(db: &Database) -> Result<(Package, PreassemblyWorkspaceSummary)> {
    let tx = db.connection()?.unchecked_transaction()?;
    let state = db.preassembly_state(false)?;
    let summary = state.summary;
    let revision = summary.revision.checked_add(1).ok_or_else(|| AppError::invalid("Package revision overflow"))?;
    let package = snapshot(db, Document {
        project_id: summary.project_id.clone(), package_id: new_id(), revision, title: summary.title.clone(),
        created_at: summary.created_at.clone(), active_preset_id: summary.active_preset_id,
        overrides: state.overrides.into_iter().collect(), notes: state.notes, node_tasks: state.node_tasks,
        ..Document::default()
    }, None)?;
    tx.commit()?;
    Ok((package, summary))
}

impl Package {
    fn asset(&self, path: &str, hash: &str) -> Result<&[u8]> {
        if !is_hex(hash, 64) || path != asset_path(hash) {
            return Err(invalid("Invalid asset reference"));
        }
        self.payloads.get(path).map(Vec::as_slice)
            .ok_or_else(|| invalid(format!("Missing asset {path}")))
    }

    fn validate_references(&self) -> Result<()> {
        let doc = &self.document;
        parent_first(&doc.nodes)?;
        for node in &doc.nodes {
            validate_layout_columns(node.layout_columns).map_err(|error| invalid(error.message))?;
            if let Some(pid) = node.platform_id {
                if !doc.platforms.iter().any(|p| p.id == pid) {
                    return Err(invalid("Invalid node platform reference"));
                }
            }
        }
        if !doc.platforms.is_empty() {
            let mut seen_ids = HashSet::new();
            let mut seen_names = HashSet::new();
            for p in &doc.platforms {
                let name = p.name.trim();
                if name.is_empty()
                    || !seen_ids.insert(p.id)
                    || !seen_names.insert(name.to_owned())
                    || !crate::db::platforms::ALLOWED_PLATFORM_COLORS.contains(&p.color.as_str())
                {
                    return Err(invalid("Invalid platform metadata"));
                }
            }
        }
        for node in &doc.nodes { if let (Some(pid), Some(parent)) = (node.platform_id, node.parent_id) { if let Some(parent_node)=doc.nodes.iter().find(|n|n.id==parent) { if parent_node.platform_id.is_some_and(|p|p!=pid) { return Err(invalid("Parent and child platforms differ")); } } } }
        let preview_hashes: HashSet<_> = doc.preview_assets.iter().map(|asset| &asset.content_hash).collect();
        let mut language_codes = HashSet::new();
        for language in &doc.languages {
            if language.code.trim().is_empty() || language.name.trim().is_empty()
                || !language_codes.insert(&language.code)
            {
                return Err(invalid("Invalid or duplicate language definition"));
            }
        }
        let mut referenced = HashSet::new();
        let mut fragment_keys = HashSet::new();
        for fragment in &doc.fragments {
            if fragment.lang.trim().is_empty() || !fragment_keys.insert((fragment.node_id, &fragment.lang)) {
                return Err(invalid("Invalid or duplicate fragment language for chapter"));
            }
            let path = blob_path(&fragment.content_hash);
            if !is_hex(&fragment.content_hash, 64) || !self.payloads.contains_key(&path) {
                return Err(invalid(format!("Missing or invalid RTF blob {path}")));
            }
            referenced.insert(path);
            serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&fragment.rtf_meta_json)
                .map_err(|error| invalid(format!("Invalid RTF metadata: {error}")))?;
            if fragment.asset_hashes.iter().any(|hash| !preview_hashes.contains(hash)) {
                return Err(invalid("Missing fragment preview asset"));
            }
        }
        for asset in &doc.preview_assets {
            let bytes = self.asset(&asset.asset_path, &asset.sha256)?;
            if !is_hex(&asset.content_hash, 64)
                || bytes.len() > crate::html_preview::IMAGE_LIMIT
                || !matches!(asset.mime_type.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp")
            {
                return Err(invalid("Invalid preview asset"));
            }
            referenced.insert(asset.asset_path.clone());
        }
        for image in &doc.parallel_images {
            let bytes = self.asset(&image.asset_path, &image.sha256)?;
            if !is_hex(&image.content_hash, 64)
                || bytes.is_empty() || bytes.len() as i64 != image.bytes_len
                || bytes.len() > crate::db::parallel_images::PARALLEL_IMAGE_LIMIT
                || !matches!(image.mime_type.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp")
            {
                return Err(invalid("Invalid parallel image"));
            }
            referenced.insert(image.asset_path.clone());
        }
        if referenced.len() != self.payloads.len() {
            return Err(invalid("Package contains unreferenced blobs or assets"));
        }
        Ok(())
    }

    pub(crate) fn install(&self, db: &Database, id: &str, source: &str) -> Result<()> {
        let doc = &self.document;
        let tx = db.connection()?.unchecked_transaction()?;
        if !doc.platforms.is_empty() {
            tx.execute(
                "DELETE FROM platforms WHERE NOT EXISTS (SELECT 1 FROM nodes WHERE nodes.platform_id = platforms.id)",
                [],
            )?;
            for platform in &doc.platforms {
                tx.execute(
                    "INSERT OR REPLACE INTO platforms(id, name, code, description, color, sort_order, is_default, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        platform.id,
                        platform.name,
                        platform.code,
                        platform.description,
                        platform.color,
                        platform.sort_order,
                        platform.is_default,
                        platform.created_at,
                        platform.updated_at
                    ],
                )?;
            }
            let has_default: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM platforms WHERE is_default = 1)",
                [],
                |r| r.get(0),
            )?;
            if !has_default {
                let first_id: i64 = tx.query_row(
                    "SELECT id FROM platforms ORDER BY sort_order, id LIMIT 1",
                    [],
                    |r| r.get(0),
                )?;
                tx.execute("UPDATE platforms SET is_default = 1 WHERE id = ?1", [first_id])?;
            }
        }
        let default_platform_id: i64 = tx.query_row(
            "SELECT id FROM platforms WHERE is_default = 1 ORDER BY sort_order, id LIMIT 1",
            [],
            |r| r.get(0),
        )?;
        for node in parent_first(&doc.nodes)? {
            tx.execute(
                "INSERT INTO nodes(id, parent_id, sort_order, title, condition_note, tags_json, kind, created_at, updated_at, layout_columns, platform_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![node.id, node.parent_id, node.sort_order, node.title, node.condition_note,
                    serde_json::to_string(&node.tags)?, node.kind, node.created_at, node.updated_at, node.layout_columns, node.platform_id.unwrap_or(default_platform_id)],
            )?;
        }
        for language in &doc.languages {
            tx.execute(
                "INSERT INTO languages(code, name, short_label, sort_order, is_default, is_builtin, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(code) DO UPDATE SET name = excluded.name, short_label = excluded.short_label,
                     sort_order = excluded.sort_order, is_default = excluded.is_default,
                     is_builtin = excluded.is_builtin, created_at = excluded.created_at",
                params![language.code, language.name, language.short_label, language.sort_order,
                    language.is_default || language.code == DEFAULT_LANG, language.is_builtin, language.created_at],
            )?;
        }
        let mut inserted_blobs = HashSet::new();
        for fragment in &doc.fragments {
            if inserted_blobs.insert(&fragment.content_hash) {
                storage::insert_blob(&tx, &fragment.content_hash,
                    &self.payloads[&blob_path(&fragment.content_hash)], &fragment.created_at)?;
            }
            tx.execute(
                "INSERT INTO fragments(id, node_id, lang, raw_rtf, content_hash, parser_version, plain_text,
                    preview_html, rtf_meta_json, global_decoupled, created_at, updated_at)
                 VALUES (?1, ?2, ?11, x'', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![fragment.id, fragment.node_id, fragment.content_hash, fragment.parser_version,
                    fragment.plain_text, fragment.preview_html, fragment.rtf_meta_json,
                    fragment.global_decoupled, fragment.created_at, fragment.updated_at, fragment.lang],
            )?;
        }
        register_fragment_languages(&tx)?;
        for asset in &doc.preview_assets {
            let data = storage::encode_asset(self.asset(&asset.asset_path, &asset.sha256)?.to_vec())?;
            tx.execute("INSERT INTO preview_assets(content_hash, mime_type, data, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![asset.content_hash, asset.mime_type, data, asset.created_at])?;
        }
        for fragment in &doc.fragments {
            for asset in &fragment.asset_hashes {
                tx.execute("INSERT INTO fragment_assets(fragment_id, asset_hash) VALUES (?1, ?2)",
                    params![fragment.id, asset])?;
            }
        }
        for image in &doc.parallel_images {
            let data = storage::encode_asset(self.asset(&image.asset_path, &image.sha256)?.to_vec())?;
            tx.execute(
                "INSERT INTO node_parallel_images(id, node_id, content_hash, mime_type, width, height,
                    bytes_len, data, note, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![image.id, image.node_id, image.content_hash, image.mime_type, image.width,
                    image.height, image.bytes_len, data, image.note, image.sort_order, image.created_at, image.updated_at],
            )?;
        }
        for var in &doc.variables {
            tx.execute(
                "INSERT INTO variable_defs(id, key, label, default_value, category, description, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![var.id, var.key, var.label, var.default_value, var.category, var.description,
                    var.created_at, var.updated_at],
            )?;
        }
        for preset in &doc.presets {
            tx.execute("INSERT INTO presets(id, name, description, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![preset.id, preset.name, preset.description, preset.created_at, preset.updated_at])?;
            for (key, value) in &preset.values {
                tx.execute("INSERT INTO preset_values(preset_id, variable_id, value) VALUES (?1, ?2, ?3)",
                    params![preset.id, preassembly::variable_id(key)?, value])?;
            }
        }
        for binding in &doc.bindings {
            tx.execute(
                "INSERT INTO variable_bindings(id, fragment_id, variable_id, mode, source_text, scope, locator_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![binding.id, binding.fragment_id, binding.variable_id, binding.mode, binding.source_text,
                    binding.scope, binding.locator_json, binding.created_at],
            )?;
        }
        for exclusion in &doc.global_exclusions {
            let count = tx.execute(
                "INSERT INTO fragment_global_exclusions(fragment_id, binding_id, created_at)
                 SELECT ?1, id, ?3 FROM variable_bindings WHERE id = ?2 AND mode = 'global_text'",
                params![exclusion.fragment_id, exclusion.binding_id, exclusion.created_at],
            )?;
            if count != 1 {
                return Err(invalid("Exclusion must reference a global binding"));
            }
        }

        let timestamp = now();
        tx.execute(
            "INSERT INTO preassembly_meta(id, workspace_id, project_id, package_id, revision, title,
                source_file_path, active_preset_id, created_at, updated_at, last_opened_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![id, doc.project_id, doc.package_id, doc.revision, doc.title, source,
                doc.active_preset_id, doc.created_at, timestamp],
        )?;
        for (key, value) in &doc.overrides {
            tx.execute("INSERT INTO preassembly_overrides(variable_id, value, updated_at) VALUES (?1, ?2, ?3)",
                params![preassembly::variable_id(key)?, value, timestamp])?;
        }
        let mut note_ids = HashSet::new();
        for note in &doc.notes {
            if !note_ids.insert(&note.id) {
                return Err(invalid("Duplicate note ID"));
            }
            preassembly::insert_note(&tx, note)?;
        }
        for task in &doc.node_tasks {
            tx.execute(
                "INSERT INTO preassembly_node_tasks(node_id, included, status, completed_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![task.node_id, task.included, task.status, task.completed_at, task.updated_at],
            )?;
        }
        db.ensure_preassembly_node_tasks()?;
        db.rebuild_all_global_matches()?;
        check_integrity(&tx)?;
        tx.commit()?;
        Ok(())
    }
}

fn check_integrity(conn: &Connection) -> Result<()> {
    if conn.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(invalid("Package contains invalid references"));
    }
    let checks = collect(conn, "PRAGMA integrity_check", [], |row| row.get::<_, String>(0))?;
    if checks.as_slice() != ["ok"] {
        return Err(invalid("Workspace failed its SQLite integrity check"));
    }
    Ok(())
}

struct CheckedZip<'a> {
    archive: ZipArchive<&'a mut BufReader<File>>,
    manifest: Manifest,
}

// zip indexes entries by decoded name, so inspect the raw directory records
// as well to detect duplicate names, including records omitted by that index.
fn check_directory(file: &mut BufReader<File>, offset: u64, count: usize) -> Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    let mut names = HashSet::new();
    loop {
        let mut signature = [0; 4];
        file.read_exact(&mut signature)?;
        if signature != *b"PK\x01\x02" {
            if matches!(&signature, b"PK\x05\x06" | b"PK\x06\x06") && names.len() == count {
                return Ok(());
            }
            return Err(invalid("Invalid ZIP central directory"));
        }
        if names.len() >= count {
            return Err(invalid("Unexpected or duplicate ZIP entries"));
        }
        let mut header = [0; 42];
        file.read_exact(&mut header)?;
        let name_len = u16::from_le_bytes([header[24], header[25]]) as usize;
        let extra_len = u16::from_le_bytes([header[26], header[27]]);
        let comment_len = u16::from_le_bytes([header[28], header[29]]);
        if name_len > 80 {
            return Err(invalid("Invalid ZIP entry path length"));
        }
        let mut name = vec![0; name_len];
        file.read_exact(&mut name)?;
        let name = String::from_utf8(name).map_err(|_| invalid("Invalid ZIP entry path encoding"))?;
        if !allowed_path(&name) || !names.insert(name) {
            return Err(invalid("Invalid or duplicate ZIP entry path"));
        }
        file.seek(SeekFrom::Current(i64::from(extra_len) + i64::from(comment_len)))?;
    }
}

fn check_local_names(file: &mut BufReader<File>, entries: &[(String, u64)]) -> Result<()> {
    for (name, offset) in entries {
        file.seek(SeekFrom::Start(*offset))?;
        let mut header = [0; 30];
        file.read_exact(&mut header)?;
        let len = u16::from_le_bytes([header[26], header[27]]) as usize;
        if header[..4] != *b"PK\x03\x04" || len != name.len() {
            return Err(invalid("ZIP local header does not match its directory entry"));
        }
        let mut raw_name = vec![0; len];
        file.read_exact(&mut raw_name)?;
        if raw_name != name.as_bytes() {
            return Err(invalid("ZIP local entry name does not match its directory entry"));
        }
    }
    Ok(())
}

fn open_checked(file: &mut BufReader<File>) -> Result<CheckedZip<'_>> {
    let mut archive = ZipArchive::new(&mut *file).map_err(|error| invalid(error.to_string()))?;
    let count = archive.len();
    if !(2..=MAX_ENTRIES).contains(&count) {
        return Err(invalid("Invalid ZIP entry count"));
    }
    let mut sizes = HashMap::with_capacity(count);
    let mut headers = Vec::with_capacity(count);
    let mut total = 0u64;
    for index in 0..count {
        let entry = archive.by_index(index).map_err(|error| invalid(error.to_string()))?;
        let name = entry.name();
        if !allowed_path(name) || entry.name_raw() != name.as_bytes() || !entry.is_file() || entry.is_symlink()
            || !matches!(entry.compression(), CompressionMethod::Stored | CompressionMethod::Deflated)
        {
            return Err(invalid(format!("Invalid ZIP entry {name:?}")));
        }
        total = total.checked_add(entry.size()).filter(|size| *size <= MAX_BYTES)
            .ok_or_else(|| invalid("ZIP exceeds the uncompressed size limit"))?;
        sizes.insert(name.to_owned(), entry.size());
        headers.push((name.to_owned(), entry.header_start()));
    }
    let central_start = archive.central_directory_start();
    drop(archive);
    check_directory(file, central_start, count)?;
    check_local_names(file, &headers)?;
    let mut archive = ZipArchive::new(&mut *file).map_err(|error| invalid(error.to_string()))?;
    let mut manifest_entry = archive.by_name(MANIFEST).map_err(|error| invalid(error.to_string()))?;
    // A manifest lists at most 50,000 short paths, hashes and sizes.
    if manifest_entry.size() > 16 * 1024 * 1024 {
        return Err(invalid("ZIP manifest is too large"));
    }
    let mut bytes = Vec::new();
    let manifest_size = manifest_entry.size();
    (&mut manifest_entry).take(manifest_size + 1).read_to_end(&mut bytes)
        .map_err(|error| invalid(error.to_string()))?;
    if bytes.len() as u64 != manifest_size {
        return Err(invalid("ZIP manifest size mismatch"));
    }
    drop(manifest_entry);
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|error| invalid(error.to_string()))?;
    if manifest.format != FORMAT || manifest.format_version != VERSION
        || !(1..=VERSION).contains(&manifest.min_reader_version)
    {
        return Err(invalid("Unsupported preassembly format version"));
    }
    if !is_hex(&manifest.project_id, 32) || !is_hex(&manifest.package_id, 32)
        || manifest.revision < 1 || manifest.title.trim().is_empty()
    {
        return Err(invalid("Invalid preassembly manifest metadata"));
    }
    if [manifest.stats.node_count, manifest.stats.fragment_count, manifest.stats.parallel_node_count,
        manifest.stats.variable_count, manifest.stats.preset_count, manifest.stats.note_count]
        .into_iter().any(|value| value < 0)
        || manifest.stats.parallel_node_count > manifest.stats.node_count
    {
        return Err(invalid("Invalid preassembly manifest statistics"));
    }
    sizes.remove(MANIFEST);
    for entry in &manifest.entries {
        if sizes.remove(&entry.path) != Some(entry.size) || !is_hex(&entry.sha256, 64)
            || path_hash(&entry.path).is_some_and(|hash| hash != entry.sha256)
        {
            return Err(invalid(format!("Invalid manifest entry {:?}", entry.path)));
        }
    }
    if !sizes.is_empty() || !manifest.entries.iter().any(|entry| entry.path == DOCUMENT) {
        return Err(invalid("Manifest does not cover the archive contents"));
    }
    Ok(CheckedZip { archive, manifest })
}

fn verified_entry(
    archive: &mut ZipArchive<&mut BufReader<File>>, entry: &Entry, output: &mut impl Write,
) -> Result<()> {
    let mut reader = archive.by_name(&entry.path).map_err(|error| invalid(error.to_string()))?.take(entry.size + 1);
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0; 32 * 1024];
    loop {
        let len = reader.read(&mut buffer).map_err(|error| invalid(error.to_string()))?;
        if len == 0 {
            break;
        }
        total += len as u64;
        hash.update(&buffer[..len]);
        output.write_all(&buffer[..len])?;
    }
    if total != entry.size || hex::encode(hash.finalize()) != entry.sha256 {
        return Err(invalid(format!("ZIP entry checksum or size mismatch for {}", entry.path)));
    }
    Ok(())
}

pub(crate) fn inspect(path: &Path) -> Result<Manifest> {
    let mut file = BufReader::new(File::open(path)?);
    Ok(open_checked(&mut file)?.manifest)
}

pub(crate) fn read(path: &Path) -> Result<(Manifest, Package)> {
    let mut file = BufReader::new(File::open(path)?);
    let CheckedZip { mut archive, manifest } = open_checked(&mut file)?;
    let mut document = None;
    let mut payloads = BTreeMap::new();
    for entry in &manifest.entries {
        let mut bytes = Vec::new();
        verified_entry(&mut archive, entry, &mut bytes)?;
        if entry.path == DOCUMENT {
            document = Some(serde_json::from_slice::<Document>(&bytes).map_err(|error| invalid(error.to_string()))?);
        } else {
            payloads.insert(entry.path.clone(), bytes);
        }
    }
    let document = document.ok_or_else(|| invalid("Missing preassembly document"))?;
    document.validate_manifest(&manifest)?;
    let package = Package { document, payloads };
    package.validate_references()?;
    Ok((manifest, package))
}

pub(crate) fn atomic_write<T>(path: &Path, write: impl FnOnce(File, &Path) -> Result<T>) -> Result<T> {
    let name = path.file_name().ok_or_else(|| AppError::invalid("Missing output file name"))?;
    let mut temp_name = name.to_os_string();
    temp_name.push(format!(".tmp.{}", new_id()));
    let temp = path.with_file_name(temp_name);
    let file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let outcome = write(file, &temp).and_then(|value| {
        // std::fs::rename replaces the target in the same directory on both Unix and Windows.
        fs::rename(&temp, path)?;
        Ok(value)
    });
    if outcome.is_err() {
        let _ = fs::remove_file(temp);
    }
    outcome
}

pub(crate) fn output_path(path: &str) -> Result<PathBuf> {
    if path.trim().is_empty() {
        return Err(AppError::invalid("Missing package output path"));
    }
    let path = PathBuf::from(path);
    let name = path.file_name().ok_or_else(|| AppError::invalid("Missing package file name"))?;
    #[cfg(windows)]
    if name.to_string_lossy().contains(':') {
        return Err(AppError::invalid("Package file names cannot contain a colon"));
    }
    let output = std::path::absolute(&path)?;
    if output.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("tmpre")) {
        return Ok(output);
    }
    let mut name = name.to_os_string();
    name.push(".tmpre");
    Ok(output.with_file_name(name))
}

pub(crate) fn write(package: Package, path: &Path) -> Result<PreassemblyExportResult> {
    package.validate_references()?;
    let Package { document, mut payloads } = package;
    payloads.insert(DOCUMENT.into(), serde_json::to_vec(&document)?);
    let stats = document.stats();
    let manifest = Manifest {
        format: FORMAT.into(), format_version: VERSION, min_reader_version: VERSION,
        project_id: document.project_id, package_id: document.package_id, revision: document.revision,
        title: document.title, created_at: document.created_at, producer_version: env!("CARGO_PKG_VERSION").into(),
        stats, entries: payloads.iter().map(|(path, data)| Entry {
            path: path.clone(), size: data.len() as u64, sha256: sha256(data),
        }).collect(),
    };
    let manifest_json = serde_json::to_vec(&manifest)?;
    if payloads.len() >= MAX_ENTRIES
        || payloads.values().map(|value| value.len() as u64).sum::<u64>() + manifest_json.len() as u64 > MAX_BYTES
    {
        return Err(invalid("Package exceeds the ZIP size or entry limit"));
    }
    let bytes_len = atomic_write(path, |file, temp| {
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer.start_file(MANIFEST, options)?;
        writer.write_all(&manifest_json)?;
        for (path, data) in payloads {
            writer.start_file(path, options)?;
            writer.write_all(&data)?;
        }
        let file = writer.finish()?;
        file.sync_all()?;
        let len = file.metadata()?.len();
        drop(file);
        let mut file = BufReader::new(File::open(temp)?);
        let CheckedZip { mut archive, manifest } = open_checked(&mut file)?;
        for entry in &manifest.entries {
            verified_entry(&mut archive, entry, &mut io::sink())?;
        }
        Ok(len)
    })?;
    Ok(PreassemblyExportResult {
        path: path.to_string_lossy().into_owned(), project_id: manifest.project_id, package_id: manifest.package_id,
        revision: manifest.revision, bytes_len, node_count: manifest.stats.node_count,
        fragment_count: manifest.stats.fragment_count, note_count: manifest.stats.note_count,
        variable_count: manifest.stats.variable_count, preset_count: manifest.stats.preset_count, summary: None,
    })
}
