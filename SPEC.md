# T-Manual Engineering SPEC & IPC Contract

## 1. Product Goal & Hard Constraints
- Target environment: **Windows 10 21H2 (pure offline intranet)**, **WPS Commercial 12.1.x**, corporate transparent file encryption (DLP), **WebView2 Runtime installed**.
- Delivery: Portable green desktop executable (`src-tauri/target/release/t-manual.exe`), standardized via `scripts/refresh-portable.ps1` (`pnpm release:portable`) into `release/portable/T-Manual.exe` (preserving `release/portable/data/`) plus clean archive `release/T-Manual-v0.1.0-win10-portable.zip` (excluding `data/`), built with **Tauri 2 (Rust backend)** + **Vue 3 + TypeScript + Tailwind CSS v4 (frontend)** + **embedded SQLite**.
- Frontend modular layout (`src/`):
  - Shared chrome & layout primitives: `components/AppHeaderBar.vue`, `components/PaneSplitter.vue`, `components/ToastStack.vue`, `composables/useThreeColumnLayout.ts` (shared persisted 3-column resize controller for both `App.vue` and `ManualAssemblyView.vue`).
  - Feature subcomponent directories: `components/assembly/` (selector, preview header, single/flow preview, export sidebar, lang selector card + `utils/assemblyPreviewHtml.ts`), `components/workspace/` (default-language reference pane, pinned image/HTML reference strip + lightbox, visual preview pane, binding modal + `composables/useFragmentImages.ts`), `components/tree/` (node create/edit modal, quick chapter tag modal, global tag manager modal), and `components/preassembly/`.
- Core workflows:
  1. **Continuous Capture (`连续采集模式`)**: Open always-on-top non-focus-stealing mini floating widget (`index.html?mode=capture`, window label `capture-floating`) -> Continuously select & `Ctrl+C` in WPS/Word -> Debounced Win32 clipboard sequence watcher automatically collects RTF fragments (preserving original RTF bytes & HTML preview) and optional pure images while ignoring plain text & self-writes, auto-pausing after 15 minutes of inactivity, and persisting drafts in `data/capture_staging.db` -> Click "完成整理" to open the main-window Batch Organizing Workbench for first-line title suggestions, heading-number hierarchy inference (`Tab`/`Shift+Tab` adjustable), session & library SHA-256 duplicate detection, batch tagging/kind toggling, pure-image parallel-attachment routing, and atomic batch commit to Master or Preassembly workspaces in either **`create_children`** mode (creating new chapters under a parent) or **`bind_existing`** mode (writing multilingual fragments directly into existing chapters' `(node_id, lang)` slots via single-item target, per-item `bindToNodeId`, or 1-click numbering/sequential `bindAssignments` with duplicate-target protection).
  2. **Template Authoring**: Copy manual section from WPS (`Ctrl+C`) -> Paste into nested chapter tree node (`normal` or `parallel`, with custom tags, condition notes & parallel reserve images) -> Highlight & bind variables in table-aware editor (`global_text` with per-fragment decoupling or `exact_occurrence`) -> Switch model preset -> Quick-open in Word, export single chapter (`.docx` / `.doc` / `.rtf`), or copy replaced RTF back to Windows Clipboard -> `Ctrl+V` into WPS with **100% native format preservation**.
  3. **Manual Assembly (`说明书组装`) & Preassembly Handoff (`.tmpre`)**: Full-width 3-column assembly workstation -> Select normal chapters and choose parallel sibling variants -> Review unified variables -> Export merged full Word document, send to Ordered Copy Queue, or export a `.tmpre` preassembly handoff package with global/chapter/gap notes for isolated local editing in `data/preassemblies/`.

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
6. **Headless Windows COM Word Export, Page Setup & Per-Chapter Columns (`word_export`)**:
   - Single-chapter `.rtf` writes prepared RTF bytes directly (zero external dependency).
   - `.docx` (`wdFormatXMLDocument = 12`) and `.doc` (`wdFormatDocument97 = 0`) convert via Windows COM in `tauri::async_runtime::spawn_blocking`, probing `Kwps.Application` -> `KWPS.Application` -> `Word.Application`.
   - Never use OOXML `w:altChunk` with RTF (WPS Commercial renders `altChunk` blocks blank).
   - Configurable `WordPageLayout` defaults to **A4 portrait (21.0×29.7cm), 2.0cm margins on all four sides, 0cm left gutter, 0.75cm 2-column spacing, no column divider line, continuous section break** (validated before export). Single-chapter export, quick-open, and multi-chapter assembly all apply `PageSetup` (`Orientation`, `PageWidth`, `PageHeight`, margins, `Gutter`, `GutterPos`) and `TextColumns.SetCount(1 | 2)` to every section.
   - Multi-chapter assembly (`export_merged_rtfs`) requires `.docx`/`.doc` when `chapters.len() > 1` (single-chapter `.rtf` delegates to direct write). Opens the first temp RTF writable in a single COM session, tracks section counts across chapters, inserts `InsertBreak(wdSectionBreakContinuous = 3 | wdSectionBreakNextPage = 2)` whenever consecutive chapters switch between 1 and 2 columns (or `InsertParagraphAfter` when column count is unchanged), and calls `InsertFile` so WPS/Word natively merges fonts, styles, floating tables, and grouped shapes without merging a trailing table into the next paragraph.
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
   - Backward-compatible schema migrations: `migrate_nodes` adds `nodes.kind` and `nodes.layout_columns` (default `1`, constrained to `1 | 2`) if absent on `Database::open`, `Database::open_existing_preassembly`, and `Database::import_backup_zip`; `backup::validate` accepts legacy 8/9-column and upgraded 10-column `nodes` tables while enforcing valid `kind` and `layout_columns` values and rejecting `parallel` root nodes.
   - Backup ZIP uses SQLite `backup` API to snapshot into a temp file before zipping. Restore ZIP validates `PRAGMA integrity_check` and table schemas before swapping and retains a `.bak` copy of the prior database.

## 3. SQLite Schema (Current)
- `nodes(id INTEGER PRIMARY KEY AUTOINCREMENT, parent_id INTEGER NULL REFERENCES nodes(id) ON DELETE CASCADE, sort_order INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL, condition_note TEXT NOT NULL DEFAULT '', tags_json TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL, updated_at TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'normal' CHECK(kind IN ('normal','parallel')), layout_columns INTEGER NOT NULL DEFAULT 1 CHECK(layout_columns IN (1, 2)))`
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

### Nodes, Languages & Chapter Tags
- `list_languages(target) -> Vec<LanguageDto>` (6 built-in presets: `zh`, `en`, `fr`, `ru`, `es`, `pt` + user custom languages with fragment counts)
- `upsert_language(target, input: UpsertLanguageInput) -> Vec<LanguageDto>`
- `delete_language(target, code: String) -> Vec<LanguageDto>` (blocks deleting default `zh` or any language with existing fragments)
- `copy_fragment_to_lang(target, nodeId: i64, fromLang: String, toLang: String) -> FragmentDetail`
5. `list_nodes(lang?: String) -> Vec<NodeSummary>`
   `{ id, parentId, kind ("normal"|"parallel"), sortOrder, title, conditionNote, tags, hasFragment, availableLangs, bindingCount, staleBindingCount, plainPreview, createdAt, updatedAt }` (all fragment/render/copy/export/assembly/continuous-capture commands accept optional `lang` defaulting to `"zh"`; assembly preview/export also accept `fallbackToDefaultLang?: bool` and report `missingLangNodeIds` / `fallbackNodeIds`)
6. `create_node(input: CreateNodeInput) -> NodeSummary`
   `{ parentId?, kind?, title, conditionNote?, tags? }`
   - `read_clipboard_text() -> String` (reads Win32 `CF_UNICODETEXT` without WebView permission prompts)
   - `parse_toc_outline(rawText: String, options: Option<TocParseOptions>) -> TocParseResult` (strips leader dots/tabs/page numbers, standalone wrapped page numbers, TOC headers, repeated running headers/footers; preserves in-title numbers like `TE504`, `每 50 小时`, `Stage V`, `国 IV`, `12~24`; normalizes mixed numbering ranks and indentation; defaults `stripNumbering: false`)
   - `batch_create_nodes(target: WorkspaceTarget, input: BatchCreateNodesInput) -> BatchCreateNodesResult` (single SQLite transaction using `(depth, node_id)` parent stack; atomic rollback on empty title; root parallel fallback with warning; syncs preassembly node tasks)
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

### Continuous Capture (`continuous_capture`)
- **Staging Persistence**: Dedicated SQLite database at `<data_dir>/capture_staging.db` (`DELETE` + `FULL` pragmas), completely isolated from Master/Preassembly backups until explicit commit.
- **Events**:
  - `continuous-capture://updated` -> `ContinuousCaptureStateDto`
  - `continuous-capture://open-workbench` -> `ContinuousCaptureStateDto`
- **Commands**:
  - `get_continuous_capture_state(target?: WorkspaceTarget) -> ContinuousCaptureStateDto`
  - `start_continuous_capture(target: WorkspaceTarget, captureImages?: bool, idleTimeoutSecs?: u64, openFloating?: bool) -> ContinuousCaptureStateDto`
  - `pause_continuous_capture() -> ContinuousCaptureStateDto`
  - `resume_continuous_capture() -> ContinuousCaptureStateDto`
  - `stop_continuous_capture(closeFloating?: bool, focusMain?: bool, openWorkbench?: bool) -> ContinuousCaptureStateDto`
  - `set_continuous_capture_options(target?: WorkspaceTarget, captureImages?: bool, idleTimeoutSecs?: u64) -> ContinuousCaptureStateDto`
  - `toggle_capture_floating_window(open?: bool) -> ContinuousCaptureStateDto`
  - `undo_last_capture_item() -> ContinuousCaptureStateDto`
  - `delete_capture_items(ids: Vec<String>) -> ContinuousCaptureStateDto`
  - `clear_capture_session() -> ContinuousCaptureStateDto`
  - `update_capture_item(input: UpdateCaptureItemInput) -> ContinuousCaptureStateDto`
  - `batch_update_capture_items(input: BatchUpdateCaptureItemsInput) -> ContinuousCaptureStateDto`
  - `reorder_capture_items(ids: Vec<String>) -> ContinuousCaptureStateDto`
  - `auto_infer_capture_hierarchy() -> ContinuousCaptureStateDto`
  - `get_capture_item_preview(id: String) -> CaptureItemPreviewDto`
  - `commit_capture_session(input: CommitCaptureSessionInput) -> CommitCaptureResult`

## 5. Acceptance Criteria & Automated Test Coverage (100 Rust Tests)
All verified via `cargo test --offline --manifest-path src-tauri/Cargo.toml`:
1. **Byte-preservation, tables & WPS quirks**: `\binN` raw/NUL bytes preserved bit-for-bit; `\uc1` delimiter & leading spaces preserved; `\ansicpg0`, unsigned `\uN`, surrogate pairs, rotated WPS labels, explicit insets, structured table layout spans, and EMF/picture extraction verified.
2. **Non-cascading, conflict & isolation**: `A100 -> A200` + `A200 -> A300` non-cascading; overlapping spans always blocked; `Body` / `TableCell` / `ShapeText` isolation, global rule decoupling & exclusions, and excluded ancestor skipping verified.
3. **HTML preview sanitizer**: byte-offset `CF_HTML` extraction with Chinese text, script/event stripping, temp-root-only image capture, RTF picture backfill, and BMP/PNG asset compression & deduplication.
4. **SQLite, tags, parallel chapters/images & compression**: CRUD, cycle rejection, tag normalization/rename/delete, `parallel` kind validation/root-reset/duplication, `node_parallel_images` CRUD & isolation, legacy migrations & backup validation, deduplicated `rtf_blobs` compression & `compact_database` space reclamation.
5. **Word COM export, quick open & multi-chapter assembly**: single-chapter `.rtf` / `.docx` export, quick-open temp cleanup, multi-chapter assembly preview aggregation & binding error gating, and real Windows WPS/Word COM 3-chapter merge test.
6. **Preassembly handoff workspaces (`.tmpre`)**: package integrity/tamper checks, isolated workspace routing, gap note anchoring, autosave & dirty revision tracking.
7. **Continuous Capture**: RTF content classification, first-line title & heading numbering depth inference, SQLite staging reload & batch editing, session & library duplicate hash lookup, transactional commit to both Master and Preassembly workspaces (nested hierarchy, parallel root downgrade, pure-image attachment, rollback on staging clear error).
