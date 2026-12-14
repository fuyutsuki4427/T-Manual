# T-Manual v1.0 Engineering SPEC & IPC Contract

## 1. Product Goal & Hard Constraints
- Target environment: **Windows 10 21H2 (pure offline intranet)**, **WPS Commercial 12.1.0.24665**, corporate transparent file encryption (DLP), **WebView2 Runtime installed**.
- Delivery: Portable green desktop executable built with **Tauri 2 (Rust backend)** + **Vue 3 + TypeScript + Tailwind CSS (frontend)** + **embedded SQLite**.
- Core workflow: Copy manual section from WPS (`Ctrl+C`) -> Paste into nested chapter tree node -> Manually highlight & bind variables (global or exact occurrence) -> Switch model preset -> One-click copy replaced RTF back to Windows Clipboard -> `Ctrl+V` into WPS with **100% native format preservation** (floating tables, borders, fonts, grouped annotated images with editable callout numbers).
- Multi-chapter workflow in v1.0: **Ordered Chapter Copy Queue** (NO native multi-RTF merging in v1.0).

## 2. Non-Negotiable Backend Invariants
1. **Byte-Preserving RTF Engine (`&[u8]`)**:
   - Operate on immutable `&[u8]` throughout. NEVER convert an entire RTF payload into UTF-8/ASCII `String` and re-encode it.
   - Every original byte outside explicitly edited text spans MUST remain byte-for-byte identical (protects `\binN`, raw bytes, `\pict`, `\shpgrp`, `\trowd`).
2. **Explicit Segment Model**:
   - Parse visible text into isolated segments (`SegmentKind::Body`, `SegmentKind::TableCell`, `SegmentKind::ShapeText`).
   - Matching NEVER crosses segment boundaries.
   - Each `\shptxt` gets its own `ShapeText` segment. `\shptxt` MUST NOT blindly clear `skip` if an ancestor destination is excluded (e.g. `\shprslt`, `\nonshppict`, `\pict`, `\object`, `\fonttbl`, `\stylesheet`).
   - Do not treat arbitrary text inside `\shpinst` (outside `\shptxt`) as editable text.
   - Respect `\ansicpg` via `encoding_rs` (default GBK / 936 for Chinese WPS); properly decode multi-byte sequences without dropping decoded characters; decode signed 16-bit `\uN` UTF-16 code units, combine valid surrogate pairs, preserve both source spans, never split surrogate pairs; handle `\ucN` fallback skipping accurately; use checked arithmetic for `\binN`; detect unmatched braces/malformed RTF and mark `editable = false`.
3. **Single-Pass, Non-Cascading Replacement & Safe Encoding**:
   - Resolve all bindings against the original immutable RTF in ONE pass. Never reprocess replacement values as source text.
   - Detect overlapping source byte spans across bindings and return an explicit conflict error (never corrupt RTF).
   - Emit replacements inside a self-contained group with explicit control-word delimiter: `{\uc1 <encoded>}` (note the mandatory space after `\uc1 `; if `<encoded>` begins with `' '`, emit `{\uc1  ...}` so the leading space is preserved). Encode non-ASCII chars as signed 16-bit `\uN?` (two escapes for supplementary UTF-16 surrogate pairs). Restrict v1.0 replacement values to single-line (normalize `\r`/`\n` to spaces).
   - If a match spans multiple formatting runs, inherit the first atom's formatting, delete only the subsequent matched atoms' byte spans (keeping intervening braces/control words balanced), and attach a non-blocking warning.
4. **Exact-Occurrence Locator**:
   - Stored in `variable_bindings.locator_json`:
     `{ fragmentContentHash, parserVersion, segmentId, sourceByteStart, sourceByteEnd, expectedText, prefixContext, suffixContext }`.
   - When a node's fragment is re-captured with a different `contentHash`, existing `exact_occurrence` bindings whose hash differs are flagged stale (never silently re-anchored by occurrence count alone).
   - Copying is blocked if unresolved required bindings exist (unless `allowUnresolved == true`) or if any overlapping span conflict exists (always blocked).
5. **Win32 Clipboard Safety**:
   - Capture `Rich Text Format` (mandatory) and `HTML Format` (optional) using Win32 `OpenClipboard` + `RegisterClipboardFormat` + `GetClipboardData` + `GlobalLock` + `GlobalSize`.
   - Trim only trailing padding NULs *after* the closing RTF brace (preserve any NULs inside `\binN`).
   - Publish **RTF-only** by default: prepare `GlobalAlloc(GMEM_MOVEABLE, len + 1)` with single trailing NUL BEFORE calling `EmptyClipboard()`, verify every Win32 return code, retry briefly (up to 5 attempts, 30ms backoff) on clipboard contention.
6. **Offline HTML Preview**:
   - `CF_HTML` is a disposable visual cache; missing/failing HTML MUST NEVER block RTF storage or copying.
   - Parse `StartHTML`/`EndHTML`/`StartFragment`/`EndFragment` as **byte offsets** before UTF-8 decoding.
   - Immediately capture local `file:///` image sources ONLY if they resolve inside approved local temp roots (`%TEMP%`, `%LOCALAPPDATA%\Temp`, `%LOCALAPPDATA%\Kingsoft`), canonicalize and reject UNC paths (`\\...`), `..` traversal, symlinks/reparse points outside approved roots, and enforce per-image cap (5 MiB) and aggregate cap (20 MiB). Store deduplicated image bytes in `preview_assets` by SHA-256 hash; rewrite `<img src>` to `tmanual-asset://<hash>`.
   - Sanitize HTML via allowlist (`ammonia`): strip `<script>`, event handlers, `<iframe>`, `<object>`, external URLs (`http:`, `https:`), unsafe CSS `url()`.
   - When returning `FragmentDetail.previewHtml`, resolve `tmanual-asset://<hash>` to `data:<mime>;base64,...` on demand so the frontend renders inside `<iframe sandbox="" srcdoc="...">` with strict CSP.
7. **SQLite & Corporate Transparent Encryption**:
   - Portable database path: `<exe_dir>/data/tmanual.db` (fallback to `%LOCALAPPDATA%/T-Manual/data/tmanual.db` if exe dir is not writable).
   - Mandatory pragmas on every connection: `PRAGMA journal_mode = DELETE; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;`.
   - Backup ZIP uses SQLite `backup` API to snapshot into a temp file before zipping. Restore ZIP validates `PRAGMA integrity_check` before swapping and retains a `.bak` copy of the prior database.

## 3. SQLite Schema (v1)
- `nodes(id INTEGER PRIMARY KEY AUTOINCREMENT, parent_id INTEGER NULL REFERENCES nodes(id) ON DELETE CASCADE, sort_order INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL, condition_note TEXT NOT NULL DEFAULT '', tags_json TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `fragments(id INTEGER PRIMARY KEY AUTOINCREMENT, node_id INTEGER NOT NULL UNIQUE REFERENCES nodes(id) ON DELETE CASCADE, raw_rtf BLOB NOT NULL, content_hash TEXT NOT NULL, parser_version INTEGER NOT NULL, plain_text TEXT NOT NULL, preview_html TEXT NULL, rtf_meta_json TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `preview_assets(content_hash TEXT PRIMARY KEY, mime_type TEXT NOT NULL, data BLOB NOT NULL, created_at TEXT NOT NULL)`
- `fragment_assets(fragment_id INTEGER NOT NULL REFERENCES fragments(id) ON DELETE CASCADE, asset_hash TEXT NOT NULL REFERENCES preview_assets(content_hash), PRIMARY KEY(fragment_id, asset_hash))`
- `variable_defs(id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT NOT NULL UNIQUE, label TEXT NOT NULL, default_value TEXT NOT NULL DEFAULT '', category TEXT NOT NULL DEFAULT '通用', description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `variable_bindings(id INTEGER PRIMARY KEY AUTOINCREMENT, fragment_id INTEGER NOT NULL REFERENCES fragments(id) ON DELETE CASCADE, variable_id INTEGER NOT NULL REFERENCES variable_defs(id) ON DELETE CASCADE, mode TEXT NOT NULL CHECK(mode IN ('global_text','exact_occurrence')), source_text TEXT NOT NULL, scope TEXT NOT NULL CHECK(scope IN ('all','body_only','shape_only')), locator_json TEXT NULL, created_at TEXT NOT NULL)`
- `presets(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `preset_values(preset_id INTEGER NOT NULL REFERENCES presets(id) ON DELETE CASCADE, variable_id INTEGER NOT NULL REFERENCES variable_defs(id) ON DELETE CASCADE, value TEXT NOT NULL, PRIMARY KEY(preset_id, variable_id))`

## 4. Tauri IPC Contract (JSON camelCase)
All errors serialize as `AppError { code: String, message: String }`.

### Commands
1. `get_app_info() -> AppInfo`
   `{ version, dataDir, dbPath, totalNodes, totalFragments, totalVariables, totalPresets }`
2. `list_nodes() -> Vec<NodeSummary>`
   `{ id, parentId, sortOrder, title, conditionNote, tags, hasFragment, bindingCount, staleBindingCount, plainPreview, createdAt, updatedAt }`
3. `create_node(input: CreateNodeInput) -> NodeSummary`
   `{ parentId?, title, conditionNote?, tags? }`
4. `update_node(input: UpdateNodeInput) -> NodeSummary`
   `{ id, title?, conditionNote?, tags? }`
5. `move_node(input: MoveNodeInput) -> Vec<NodeSummary>`
   `{ id, newParentId?, newSortOrder }` (rejects cycles!)
6. `duplicate_node(id: i64, includeChildren: bool) -> Vec<NodeSummary>`
7. `delete_node(id: i64) -> ()`
8. `get_fragment(nodeId: i64) -> Option<FragmentDetail>`
   `FragmentDetail`: `{ id, nodeId, contentHash, parserVersion, rtfBytesLen, plainText, previewHtml, rtfMeta, segments, bindings, updatedAt }`
   `RtfMeta`: `{ ansiCodePage, hasTables, hasFloatingTables, hasGroupShapes, hasShapeText, hasPictures, parseWarnings, editable }`
   `RtfSegmentDto`: `{ segmentId, kind ("body"|"table_cell"|"shape_text"), label, text, byteStart, byteEnd }`
   `VariableBindingDto`: `{ id, fragmentId, variableId, variableKey, variableLabel, mode, sourceText, scope, locator, stale, staleReason }`
   `ExactLocatorDto`: `{ fragmentContentHash, parserVersion, segmentId, sourceByteStart, sourceByteEnd, expectedText, prefixContext, suffixContext }`
9. `capture_fragment_from_clipboard(nodeId: i64) -> CaptureResult`
   `{ fragment, capturedFormats, staleBindingsCount, warnings }`
10. `delete_fragment(nodeId: i64) -> ()`
11. `preview_rendered_fragment(nodeId: i64, presetId: Option<i64>, overrides: Option<HashMap<i64, String>>) -> RenderPreviewResult`
    `{ ok, replacedCount, shapeReplacedCount, unresolvedBindings, conflicts, warnings, segmentPreviews }`
    `SegmentPreviewDto`: `{ segmentId, kind, label, originalText, renderedText, changedCount }`
    `BindingIssue`: `{ bindingId, variableId, variableLabel, reason }`
    `ConflictIssue`: `{ bindingIdA, bindingIdB, segmentId, description }`
12. `copy_rendered_fragment_to_clipboard(nodeId: i64, presetId: Option<i64>, overrides: Option<HashMap<i64, String>>, allowUnresolved: Option<bool>) -> CopyResult`
    `{ ok, rtfBytesLen, replacedCount, shapeReplacedCount, warnings }`
13. `copy_raw_fragment_to_clipboard(nodeId: i64) -> CopyResult`
14. `list_variables() -> Vec<VariableDefDto>`
    `{ id, key, label, defaultValue, category, description, bindingCount }`
15. `upsert_variable(input: UpsertVariableInput) -> VariableDefDto`
    `{ id?, key, label, defaultValue, category, description }`
16. `delete_variable(id: i64) -> ()`
17. `create_binding(input: CreateBindingInput) -> CreateBindingResult`
    Input: `{ fragmentId, variableId, mode, sourceText, scope, segmentId?, charStart?, charEnd? }`
    Output: `{ binding: VariableBindingDto, matchCount: i32, warnings: Vec<String> }`
18. `delete_binding(bindingId: i64) -> ()`
19. `rebind_stale_binding(bindingId: i64, segmentId: i64, charStart: usize, charEnd: usize) -> VariableBindingDto`
20. `locate_variable_matches(nodeId: i64, variableId: Option<i64>, bindingId: Option<i64>) -> Vec<MatchHighlightDto>`
    `{ bindingId, variableId, segmentId, charStart, charEnd, matchedText, stale }`
21. `list_presets() -> Vec<PresetDto>`
    `{ id, name, description, values, updatedAt }` (Note: `values` is `HashMap<String, String>` keyed by `variableId.to_string()` for clean JSON object keys!)
22. `create_preset(name: String, description: Option<String>, cloneFromPresetId: Option<i64>) -> PresetDto`
23. `update_preset(id: i64, name: String, description: Option<String>) -> PresetDto`
24. `set_preset_values(presetId: i64, values: HashMap<String, String>) -> PresetDto`
25. `delete_preset(id: i64) -> ()`
26. `export_backup_zip(targetPath: String) -> BackupResult`
    `{ path, bytesLen, dbBytesLen }`
27. `import_backup_zip(zipPath: String) -> BackupResult`

*Note on `overrides` parameter in commands 11 & 12*: Use `Option<HashMap<String, String>>` keyed by `variableId.to_string()` (standard JSON object keys!) so serde + JS objects serialize seamlessly without integer-key ambiguity!

## 5. Acceptance Criteria (Rust Backend Tests)
1. Byte-preservation test: RTF with binary `\binN` containing `> 0x7F` and `0x00` bytes; after variable replacement, all untouched bytes (including `\binN`) are bit-for-bit identical.
2. Control-word delimiter test: replacing with `"123型"` and `" 型"` produces valid `{\uc1 123\u22411?}` and `{\uc1  \u22411?}` without corrupting `\uc1`.
3. Non-cascading & conflict tests: `A100 -> A200` + `A200 -> A300` yields `A200 / A300`; overlapping bindings return conflict error.
4. Segment isolation test: matching does not cross `Body` / `TableCell` / `ShapeText` boundaries; `\shptxt` inside `\shprslt` stays skipped; exact callout `"1"` does not touch `"1.1"`.
5. Encoding & surrogate pair test: GBK `\'bb\'fa\'d0\'cd`, negative `\uN`, `\uc2`, and supplementary Unicode scalar (emoji/CJK ext-B) round-trip cleanly.
6. HTML preview sanitizer test: byte-offset `CF_HTML` extraction with Chinese text, `<script>`/`onerror` stripped, non-temp/UNC image paths rejected.
7. SQLite CRUD, cycle-prevention on `move_node`, stale binding flagging on fragment re-capture, and ZIP backup/restore integrity tests all pass via `cargo test --offline`.
