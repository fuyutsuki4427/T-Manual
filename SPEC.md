# T-Manual Engineering SPEC & IPC Contract

## 1. Product Goal & Hard Constraints
- Target environment: **Windows 10 21H2 (pure offline intranet)**, **WPS Commercial 12.1.x**, corporate transparent file encryption (DLP), **WebView2 Runtime installed**.
- Delivery: Portable green desktop executable (`src-tauri/target/release/t-manual.exe`) built with **Tauri 2 (Rust backend)** + **Vue 3 + TypeScript + Tailwind CSS v4 (frontend)** + **embedded SQLite**.
- Core workflows:
  1. **Template Authoring**: Copy manual section from WPS (`Ctrl+C`) -> Paste into nested chapter tree node (`normal` or `parallel`, with custom tags & condition notes) -> Highlight & bind variables (`global_text` or `exact_occurrence`) -> Switch model preset -> One-click export single chapter to Word (`.docx` / `.doc` / `.rtf`) or copy replaced RTF back to Windows Clipboard -> `Ctrl+V` into WPS with **100% native format preservation** (floating tables, borders, fonts, grouped annotated images with editable/rotated callout numbers).
  2. **Manual Assembly (`说明书组装`)**: Open full-width 3-column assembly workstation (default unchecked + one-click restore last selection) -> Select normal chapters and choose parallel sibling variants (default single-select mutex per group with per-group multi-select switch) while previewing single chapters or the continuous assembled flow -> Review & edit unified variables across all selected chapters -> One-click export merged full Word document (`.docx` / `.doc` via headless WPS/Word COM `InsertFile`, flow-continuous paragraph joining without forced page breaks or injected headings) or send to the Ordered Copy Queue.

## 2. Non-Negotiable Backend Invariants
1. **Byte-Preserving RTF Engine (`&[u8]`)**:
   - Operate on immutable `&[u8]` throughout. NEVER convert an entire RTF payload into UTF-8/ASCII `String` and re-encode it.
   - Every original byte outside explicitly edited text spans MUST remain byte-for-byte identical (protects `\binN`, raw bytes, `\pict`, `\shpgrp`, `\trowd`).
   - Preserve WPS rotated shape labels and explicit insets on clipboard/export preparation (`rtf::prepare_clipboard`), and handle WPS escaped/raw NUL bytes cleanly without breaking editability.
2. **Explicit Segment Model**:
   - Parse visible text into isolated segments (`SegmentKind::Body`, `SegmentKind::TableCell`, `SegmentKind::ShapeText`).
   - Matching NEVER crosses segment boundaries.
   - Each `\shptxt` gets its own `ShapeText` segment. `\shptxt` MUST NOT blindly clear `skip` if an ancestor destination is excluded (e.g. `\shprslt`, `\nonshppict`, `\pict`, `\object`, `\fonttbl`, `\stylesheet`).
   - Do not treat arbitrary text inside `\shpinst` (outside `\shptxt`) as editable text.
   - Respect `\ansicpg` via `encoding_rs` (default GBK / 936 for Chinese WPS; treat `\ansicpg0` gracefully); decode signed/unsigned 16-bit `\uN` UTF-16 code units, combine valid surrogate pairs, preserve both source spans, never split surrogate pairs; handle `\ucN` fallback skipping accurately; use checked arithmetic for `\binN`; detect unmatched braces/malformed RTF and mark `editable = false`.
3. **Single-Pass, Non-Cascading Replacement & Safe Encoding**:
   - Resolve all bindings against the original immutable RTF in ONE pass. Never reprocess replacement values as source text.
   - Detect overlapping source byte spans across bindings and return an explicit conflict error (never corrupt RTF).
   - Emit replacements inside a self-contained group with explicit control-word delimiter: `{\uc1 <encoded>}` (preserving leading spaces). Encode non-ASCII chars as signed 16-bit `\uN?` (two escapes for supplementary UTF-16 surrogate pairs). Normalize `\r`/`\n` in replacement values to spaces.
   - If a match spans multiple formatting runs, inherit the first atom's formatting, delete only the subsequent matched atoms' byte spans (keeping intervening braces/control words balanced), and attach a non-blocking warning.
4. **Exact-Occurrence Locator**:
   - Stored in `variable_bindings.locator_json`:
     `{ fragmentContentHash, parserVersion, segmentId, sourceByteStart, sourceByteEnd, expectedText, prefixContext, suffixContext }`.
   - When a node's fragment is re-captured with a different `contentHash`, existing `exact_occurrence` bindings whose hash differs are flagged stale (never silently re-anchored by occurrence count alone).
   - Copying/exporting is blocked if unresolved required bindings exist (unless `allowUnresolved == true`) or if any overlapping span conflict exists (always blocked).
5. **Win32 Clipboard Safety**:
   - Capture `Rich Text Format` (mandatory) and `HTML Format` (optional) using Win32 `OpenClipboard` + `RegisterClipboardFormat` + `GetClipboardData` + `GlobalLock` + `GlobalSize`.
   - Trim only trailing padding NULs *after* the closing RTF brace (preserve any NULs inside `\binN`).
   - Publish **RTF-only** by default: prepare `GlobalAlloc(GMEM_MOVEABLE, len + 1)` with single trailing NUL BEFORE calling `EmptyClipboard()`, verify every Win32 return code, retry briefly (up to 5 attempts, 30ms backoff) on clipboard contention.
6. **Headless Windows COM Word Export & Multi-Chapter Merge (`word_export`)**:
   - Single-chapter `.rtf` writes prepared RTF bytes directly (zero external dependency).
   - `.docx` (`wdFormatXMLDocument = 12`) and `.doc` (`wdFormatDocument97 = 0`) convert via Windows COM in `tauri::async_runtime::spawn_blocking`, probing `Kwps.Application` -> `KWPS.Application` -> `Word.Application`.
   - Never use OOXML `w:altChunk` with RTF (WPS Commercial renders `altChunk` blocks blank).
   - Multi-chapter assembly (`export_merged_rtfs`) requires `.docx`/`.doc` when `chapters.len() > 1` (single-chapter `.rtf` delegates to direct write). Opens the first temp RTF in a single COM session, then for each subsequent chapter collapses `Document.Content` to `wdCollapseEnd (0)`, calls `InsertParagraphAfter`, re-collapses to end, and calls `InsertFile` so WPS/Word natively merges fonts, styles, floating tables, and grouped shapes without merging a trailing table into the next paragraph.
   - RAII guards (`TempRtfFile`, `ComGuard`, `DocGuard`, `AppSession`) guarantee temp cleanup and never quit a user's already-visible or non-empty WPS/Word instance.
7. **Offline HTML Preview**:
   - `CF_HTML` is a disposable visual cache; missing/failing HTML MUST NEVER block RTF storage, copying, or export.
   - Parse `StartHTML`/`EndHTML`/`StartFragment`/`EndFragment` as **byte offsets** before UTF-8 decoding.
   - Capture local `file:///` image sources ONLY inside approved local temp roots (`%TEMP%`, `%LOCALAPPDATA%\Temp`, `%LOCALAPPDATA%\Kingsoft`), canonicalize and reject UNC paths (`\\...`), `..` traversal, symlinks/reparse points outside approved roots, and enforce per-image cap (5 MiB) and aggregate cap (20 MiB). Store deduplicated (and deflate-compressed when smaller) image bytes in `preview_assets` by SHA-256 hash; rewrite `<img src>` to `tmanual-asset://<hash>`.
   - Sanitize HTML via allowlist (`ammonia`): strip `<script>`, event handlers, `<iframe>`, `<object>`, external URLs (`http:`, `https:`), unsafe CSS `url()`.
   - Resolve `tmanual-asset://<hash>` to `data:<mime>;base64,...` on demand so the frontend renders inside `<iframe sandbox="" srcdoc="...">` with strict CSP.
8. **SQLite, Deduplicated Compression, Migrations & Corporate Transparent Encryption**:
   - Portable database path: `<exe_dir>/data/tmanual.db` (fallback to `%LOCALAPPDATA%/T-Manual/data/tmanual.db` if exe dir is not writable).
   - Mandatory pragmas on every connection: `PRAGMA journal_mode = DELETE; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;` plus `PRAGMA auto_vacuum = INCREMENTAL;` on new databases.
   - Content-addressed `rtf_blobs` stores deduplicated RTF payloads (`raw` or `deflate` via `flate2`); legacy inline `fragments.raw_rtf` remains readable and is migrated during explicit `compact_database`.
   - Backward-compatible schema migrations: `migrate_nodes` adds `nodes.kind` if absent on BOTH `Database::open` and `Database::import_backup_zip`; `backup::validate` accepts both legacy 8-column and upgraded 9-column `nodes` tables while enforcing valid `kind` values and rejecting `parallel` root nodes.
   - Backup ZIP uses SQLite `backup` API to snapshot into a temp file before zipping. Restore ZIP validates `PRAGMA integrity_check` and table schemas before swapping and retains a `.bak` copy of the prior database.

## 3. SQLite Schema (Current)
- `nodes(id INTEGER PRIMARY KEY AUTOINCREMENT, parent_id INTEGER NULL REFERENCES nodes(id) ON DELETE CASCADE, sort_order INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL, condition_note TEXT NOT NULL DEFAULT '', tags_json TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL, updated_at TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'normal' CHECK(kind IN ('normal','parallel')))`
  - Rule: root chapters (`parent_id IS NULL`) MUST have `kind = 'normal'`. Moving a `parallel` chapter to root resets `kind = 'normal'`; reparenting under another parent preserves `kind`.
- `rtf_blobs(content_hash TEXT PRIMARY KEY, encoding TEXT NOT NULL CHECK(encoding IN ('raw', 'deflate')), raw_size INTEGER NOT NULL, data BLOB NOT NULL, created_at TEXT NOT NULL)`
- `fragments(id INTEGER PRIMARY KEY AUTOINCREMENT, node_id INTEGER NOT NULL UNIQUE REFERENCES nodes(id) ON DELETE CASCADE, raw_rtf BLOB NOT NULL, content_hash TEXT NOT NULL, parser_version INTEGER NOT NULL, plain_text TEXT NOT NULL, preview_html TEXT NULL, rtf_meta_json TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `preview_assets(content_hash TEXT PRIMARY KEY, mime_type TEXT NOT NULL, data BLOB NOT NULL, created_at TEXT NOT NULL)`
- `fragment_assets(fragment_id INTEGER NOT NULL REFERENCES fragments(id) ON DELETE CASCADE, asset_hash TEXT NOT NULL REFERENCES preview_assets(content_hash), PRIMARY KEY(fragment_id, asset_hash))`
- `variable_defs(id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT NOT NULL UNIQUE, label TEXT NOT NULL, default_value TEXT NOT NULL DEFAULT '', category TEXT NOT NULL DEFAULT '通用', description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `variable_bindings(id INTEGER PRIMARY KEY AUTOINCREMENT, fragment_id INTEGER NOT NULL REFERENCES fragments(id) ON DELETE CASCADE, variable_id INTEGER NOT NULL REFERENCES variable_defs(id) ON DELETE CASCADE, mode TEXT NOT NULL CHECK(mode IN ('global_text','exact_occurrence')), source_text TEXT NOT NULL, scope TEXT NOT NULL CHECK(scope IN ('all','body_only','shape_only')), locator_json TEXT NULL, created_at TEXT NOT NULL)`
- `presets(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, description TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `preset_values(preset_id INTEGER NOT NULL REFERENCES presets(id) ON DELETE CASCADE, variable_id INTEGER NOT NULL REFERENCES variable_defs(id) ON DELETE CASCADE, value TEXT NOT NULL, PRIMARY KEY(preset_id, variable_id))`

## 4. Tauri IPC Contract (JSON camelCase)
All errors serialize as `AppError { code: String, message: String }`.
`VariableValues` is `HashMap<String, String>` keyed by `variableId.to_string()`.

### App & Database
1. `get_app_info() -> AppInfo`
   `{ version, dataDir, dbPath, totalNodes, totalFragments, totalVariables, totalPresets, dbBytesLen, reclaimableBytesLen }`
2. `compact_database() -> CompactResult`
   `{ beforeBytesLen, afterBytesLen, reclaimedBytesLen, migratedFragments }`
3. `export_backup_zip(targetPath: String) -> BackupResult`
   `{ path, bytesLen, dbBytesLen }`
4. `import_backup_zip(zipPath: String) -> BackupResult`

### Nodes & Chapter Tags
5. `list_nodes() -> Vec<NodeSummary>`
   `{ id, parentId, kind ("normal"|"parallel"), sortOrder, title, conditionNote, tags, hasFragment, bindingCount, staleBindingCount, plainPreview, createdAt, updatedAt }`
6. `create_node(input: CreateNodeInput) -> NodeSummary`
   `{ parentId?, kind?, title, conditionNote?, tags? }`
7. `update_node(input: UpdateNodeInput) -> NodeSummary`
   `{ id, kind?, title?, conditionNote?, tags? }`
8. `rename_node_tag(oldTag: String, newTag: String) -> Vec<NodeSummary>`
9. `delete_node_tag(tag: String) -> Vec<NodeSummary>`
10. `move_node(input: MoveNodeInput) -> Vec<NodeSummary>`
    `{ id, newParentId?, newSortOrder }` (rejects cycles; resets `kind` to `normal` if moved to root)
11. `duplicate_node(id: i64, includeChildren: bool) -> Vec<NodeSummary>`
12. `delete_node(id: i64) -> ()`

### Fragments, Clipboard & Single-Chapter Export
13. `get_fragment(nodeId: i64) -> Option<FragmentDetail>`
    `FragmentDetail`: `{ id, nodeId, contentHash, parserVersion, rtfBytesLen, plainText, previewHtml, rtfMeta, segments, bindings, updatedAt }`
    `RtfMeta`: `{ ansiCodePage, hasTables, hasFloatingTables, hasGroupShapes, hasShapeText, hasPictures, parseWarnings, editable }`
    `RtfSegmentDto`: `{ segmentId, kind ("body"|"table_cell"|"shape_text"), label, text, byteStart, byteEnd }`
    `VariableBindingDto`: `{ id, fragmentId, variableId, variableKey, variableLabel, mode, sourceText, scope, locator, stale, staleReason }`
    `ExactLocatorDto`: `{ fragmentContentHash, parserVersion, segmentId, sourceByteStart, sourceByteEnd, expectedText, prefixContext, suffixContext }`
14. `capture_fragment_from_clipboard(nodeId: i64) -> CaptureResult`
    `{ fragment, capturedFormats, staleBindingsCount, warnings }`
15. `delete_fragment(nodeId: i64) -> ()`
16. `preview_rendered_fragment(nodeId: i64, presetId: Option<i64>, overrides: Option<VariableValues>) -> RenderPreviewResult`
    `{ ok, replacedCount, shapeReplacedCount, unresolvedBindings, conflicts, warnings, segmentPreviews }`
    `SegmentPreviewDto`: `{ segmentId, kind, label, originalText, renderedText, changedCount }`
    `BindingIssue`: `{ bindingId, variableId, variableLabel, reason }`
    `ConflictIssue`: `{ bindingIdA, bindingIdB, segmentId, description }`
17. `copy_rendered_fragment_to_clipboard(nodeId: i64, presetId: Option<i64>, overrides: Option<VariableValues>, allowUnresolved: Option<bool>) -> CopyResult`
    `{ ok, rtfBytesLen, replacedCount, shapeReplacedCount, warnings }`
18. `export_rendered_fragment_to_word(nodeId: i64, presetId: Option<i64>, overrides: Option<VariableValues>, targetPath: String, allowUnresolved: Option<bool>) -> WordExportResult`
    `{ ok, path, format, bytesLen, rtfBytesLen, replacedCount, shapeReplacedCount, engine, warnings }`
19. `copy_raw_fragment_to_clipboard(nodeId: i64) -> CopyResult`

### Manual Assembly (Multi-Chapter Preview & Merge Export)
20. `preview_manual_assembly(nodeIds: Vec<i64>, presetId: Option<i64>, overrides: Option<VariableValues>) -> ManualAssemblyPreviewResult`
    `{ ok, totalChapters, totalReplacedCount, totalShapeReplacedCount, conflictChapterCount, unresolvedChapterCount, chapters, variables }`
    `AssemblyChapterPreviewDto`: `{ nodeId, title, kind, conditionNote, tags, hasPreviewHtml, ok, replacedCount, shapeReplacedCount, unresolvedBindings, conflicts, warnings, segmentPreviews }`
    `AssemblyVariableUsageDto`: `{ variableId, key, label, category, defaultValue, effectiveValue, chapterCount, occurrenceCount, unresolvedCount, nodeIds }`
21. `export_assembled_manual_to_word(nodeIds: Vec<i64>, presetId: Option<i64>, overrides: Option<VariableValues>, targetPath: String, allowUnresolved: Option<bool>) -> ManualAssemblyExportResult`
    `{ ok, path, format, bytesLen, chapterCount, totalReplacedCount, totalShapeReplacedCount, engine, warnings }`

### Variables, Bindings & Presets
22. `list_variables() -> Vec<VariableDefDto>`
    `{ id, key, label, defaultValue, category, description, bindingCount }`
23. `upsert_variable(input: UpsertVariableInput) -> VariableDefDto`
    `{ id?, key, label, defaultValue, category, description }`
24. `delete_variable(id: i64) -> ()`
25. `create_binding(input: CreateBindingInput) -> CreateBindingResult`
    Input: `{ fragmentId, variableId, mode, sourceText, scope, segmentId?, charStart?, charEnd? }`
    Output: `{ binding: VariableBindingDto, matchCount: i32, warnings: Vec<String> }`
26. `delete_binding(bindingId: i64) -> ()`
27. `rebind_stale_binding(bindingId: i64, segmentId: i64, charStart: usize, charEnd: usize) -> VariableBindingDto`
28. `locate_variable_matches(nodeId: i64, variableId: Option<i64>, bindingId: Option<i64>) -> Vec<MatchHighlightDto>`
    `{ bindingId, variableId, segmentId, charStart, charEnd, matchedText, stale }`
29. `list_presets() -> Vec<PresetDto>`
    `{ id, name, description, values, updatedAt }`
30. `create_preset(name: String, description: Option<String>, cloneFromPresetId: Option<i64>) -> PresetDto`
31. `update_preset(id: i64, name: String, description: Option<String>) -> PresetDto`
32. `set_preset_values(presetId: i64, values: VariableValues) -> PresetDto`
33. `delete_preset(id: i64) -> ()`

## 5. Acceptance Criteria & Automated Test Coverage (40 Rust Tests)
All verified via `cargo test --offline --manifest-path src-tauri/Cargo.toml`:
1. **Byte-preservation & WPS quirks**: `\binN` raw/NUL bytes preserved bit-for-bit; `\uc1` delimiter & leading spaces preserved; `\ansicpg0`, unsigned `\uN`, surrogate pairs, rotated WPS labels, and explicit insets verified.
2. **Non-cascading, conflict & isolation**: `A100 -> A200` + `A200 -> A300` non-cascading; overlapping spans always blocked; `Body` / `TableCell` / `ShapeText` isolation & excluded ancestor skipping verified.
3. **HTML preview sanitizer**: byte-offset `CF_HTML` extraction with Chinese text, script/event stripping, temp-root-only image capture, BMP/PNG asset compression & deduplication.
4. **SQLite, tags, parallel chapters & compression**: CRUD, cycle rejection, tag normalization/rename/delete on root & child nodes, `parallel` kind validation/root-reset/duplication, legacy 8-col -> 9-col migration & backup validation, deduplicated `rtf_blobs` compression & `compact_database` space reclamation.
5. **Word COM export & multi-chapter assembly**: single-chapter `.rtf` / `.docx` export, multi-chapter assembly preview aggregation & binding error gating, and real Windows WPS/Word COM 3-chapter merge test verifying all chapters appear in `word/document.xml` with post-table text kept cleanly outside `<w:tbl>`.
