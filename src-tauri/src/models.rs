use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub type VariableValues = HashMap<String, String>;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSessionStatus {
    Idle,
    Capturing,
    Paused,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureContentKind {
    RtfText,
    RtfTable,
    RtfMixed,
    RtfImageOnly,
    PureImage,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureItemTargetMode {
    Chapter,
    AttachParallelImage,
    Discard,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommitCaptureMode {
    #[default]
    CreateChildren,
    BindExisting,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureDuplicateMatchDto {
    pub node_id: i64,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureDraftItemDto {
    pub id: String,
    pub sort_order: i64,
    pub captured_at: String,
    pub content_kind: CaptureContentKind,
    pub content_hash: String,
    pub suggested_title: String,
    pub title: String,
    pub inferred_depth: i64,
    pub depth: i64,
    pub node_kind: NodeKind,
    pub target_mode: CaptureItemTargetMode,
    pub attach_to_item_id: Option<String>,
    pub attach_to_node_id: Option<i64>,
    #[serde(default)]
    pub attach_target_key: Option<String>,
    #[serde(default)]
    pub bind_to_node_id: Option<i64>,
    #[serde(default)]
    pub bind_target_key: Option<String>,
    pub tags: Vec<String>,
    pub condition_note: String,
    pub image_note: String,
    pub plain_excerpt: String,
    pub rtf_bytes_len: Option<i64>,
    pub has_tables: bool,
    pub has_floating_tables: bool,
    pub has_group_shapes: bool,
    pub has_pictures: bool,
    pub image_mime: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub image_bytes_len: Option<i64>,
    pub duplicate_in_session_of_id: Option<String>,
    pub duplicate_in_library: Vec<CaptureDuplicateMatchDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuousCaptureStateDto {
    pub status: CaptureSessionStatus,
    pub target: WorkspaceTarget,
    pub capture_images: bool,
    pub floating_open: bool,
    pub idle_timeout_secs: u64,
    pub last_activity_at: Option<String>,
    pub auto_paused_reason: Option<String>,
    pub last_capture_notice: Option<String>,
    pub items: Vec<CaptureDraftItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureItemPreviewDto {
    pub id: String,
    pub content_kind: CaptureContentKind,
    pub plain_text: String,
    pub preview_html: Option<String>,
    pub image_data_url: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCaptureItemInput {
    pub id: String,
    pub title: Option<String>,
    pub depth: Option<i64>,
    pub node_kind: Option<NodeKind>,
    pub target_mode: Option<CaptureItemTargetMode>,
    pub update_attach_target: Option<bool>,
    pub attach_to_item_id: Option<String>,
    pub attach_to_node_id: Option<i64>,
    #[serde(default)]
    pub attach_target_key: Option<String>,
    #[serde(default)]
    pub update_bind_target: Option<bool>,
    #[serde(default)]
    pub bind_to_node_id: Option<i64>,
    #[serde(default)]
    pub bind_target_key: Option<String>,
    pub tags: Option<Vec<String>>,
    pub condition_note: Option<String>,
    pub image_note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureBindAssignmentInput {
    pub item_id: String,
    pub node_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchUpdateCaptureItemsInput {
    pub ids: Vec<String>,
    pub depth_delta: Option<i64>,
    pub set_depth: Option<i64>,
    pub node_kind: Option<NodeKind>,
    pub target_mode: Option<CaptureItemTargetMode>,
    #[serde(default)]
    pub update_bind_target: Option<bool>,
    #[serde(default)]
    pub bind_to_node_id: Option<i64>,
    #[serde(default)]
    pub bind_target_key: Option<String>,
    #[serde(default)]
    pub bind_assignments: Option<Vec<CaptureBindAssignmentInput>>,
    pub add_tags: Option<Vec<String>>,
    pub remove_tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureCommitReview {
    pub target_key: String,
    pub overwrite_node_ids: std::collections::HashSet<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitCaptureSessionInput {
    pub review: Option<CaptureCommitReview>,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub mode: CommitCaptureMode,
    pub target: WorkspaceTarget,
    pub target_parent_id: Option<i64>,
    #[serde(default)]
    pub target_node_id: Option<i64>,
    pub item_ids: Option<Vec<String>>,
    pub clear_committed: Option<bool>,
    #[serde(default)]
    pub target_platform_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformDto {
    pub id: i64, pub name: String, pub code: String, pub description: String, pub color: String,
    pub sort_order: i64, pub is_default: bool, pub node_count: i64, pub root_node_count: i64,
    pub fragment_count: i64, pub created_at: String, pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePlatformInput { pub name: String, pub code: Option<String>, pub description: Option<String>, pub color: Option<String>, pub is_default: Option<bool> }
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePlatformInput { pub id: i64, pub name: Option<String>, pub code: Option<String>, pub description: Option<String>, pub color: Option<String>, pub is_default: Option<bool> }
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReorderPlatformsInput { pub platform_ids: Vec<i64> }
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePlatformInput { pub id: i64, pub migrate_to_platform_id: Option<i64>, #[serde(default)] pub delete_nodes: bool }

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitCaptureResult {
    pub created_node_ids: Vec<i64>,
    pub updated_node_ids: Vec<i64>,
    pub lang: String,
    pub attached_image_count: usize,
    pub skipped_count: usize,
    pub warnings: Vec<String>,
    pub nodes: Vec<NodeSummary>,
    pub state: ContinuousCaptureStateDto,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WorkspaceTarget {
    Master,
    Preassembly { id: String },
}

impl WorkspaceTarget {
    pub(crate) fn cache_key(&self) -> String {
        match self {
            Self::Master => "master".into(),
            Self::Preassembly { id } => format!("pre_{id}"),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyNoteDto {
    pub id: String,
    pub kind: String,
    pub node_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub after_node_id: Option<i64>,
    pub before_node_id: Option<i64>,
    pub anchor_preference: String,
    pub sort_order: i64,
    pub body: String,
    pub status: String,
    pub reply: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyNodeTaskDto {
    pub node_id: i64,
    pub included: bool,
    pub status: String,
    pub completed_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyWorkspaceSummary {
    pub workspace_id: String,
    pub project_id: String,
    pub package_id: String,
    pub revision: i64,
    pub title: String,
    pub source_file_path: Option<String>,
    pub active_preset_id: Option<i64>,
    pub local_revision: i64,
    pub last_packaged_revision: i64,
    pub has_unpackaged_changes: bool,
    pub total_node_count: i64,
    pub fragment_node_count: i64,
    pub done_node_count: i64,
    pub pending_note_count: i64,
    pub total_note_count: i64,
    pub created_at: String,
    pub updated_at: String,
    pub last_opened_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyWorkspaceState {
    pub nodes: Vec<NodeSummary>,
    pub summary: PreassemblyWorkspaceSummary,
    pub overrides: VariableValues,
    pub notes: Vec<PreassemblyNoteDto>,
    pub node_tasks: Vec<PreassemblyNodeTaskDto>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftPreassemblyNoteInput {
    pub id: Option<String>,
    pub kind: String,
    pub node_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub after_node_id: Option<i64>,
    pub before_node_id: Option<i64>,
    pub anchor_preference: Option<String>,
    pub sort_order: Option<i64>,
    pub body: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmPreassemblyDraft {
    pub title: String,
    pub selected_node_ids: Vec<i64>,
    pub active_preset_id: Option<i64>,
    pub overrides: VariableValues,
    pub notes: Vec<DraftPreassemblyNoteInput>,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreassemblyFromMasterInput {
    pub title: String,
    pub selected_node_ids: Vec<i64>,
    pub active_preset_id: Option<i64>,
    pub overrides: VariableValues,
    pub notes: Vec<DraftPreassemblyNoteInput>,
    pub target_path: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyExportResult {
    pub path: String,
    pub project_id: String,
    pub package_id: String,
    pub revision: i64,
    pub bytes_len: u64,
    pub node_count: i64,
    pub fragment_count: i64,
    pub note_count: i64,
    pub variable_count: i64,
    pub preset_count: i64,
    pub summary: Option<PreassemblyWorkspaceSummary>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyPackageInspection {
    pub path: String,
    pub format_version: u32,
    pub project_id: String,
    pub package_id: String,
    pub revision: i64,
    pub title: String,
    pub created_at: String,
    pub producer_version: String,
    pub node_count: i64,
    pub fragment_count: i64,
    pub parallel_node_count: i64,
    pub variable_count: i64,
    pub preset_count: i64,
    pub note_count: i64,
    pub existing_by_package: Option<PreassemblyWorkspaceSummary>,
    pub existing_by_project: Vec<PreassemblyWorkspaceSummary>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertPreassemblyNoteInput {
    pub id: Option<String>,
    pub kind: String,
    pub node_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub after_node_id: Option<i64>,
    pub before_node_id: Option<i64>,
    pub anchor_preference: Option<String>,
    pub sort_order: Option<i64>,
    pub body: String,
    pub status: Option<String>,
    pub reply: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyNoteMutationResult {
    pub note: PreassemblyNoteDto,
    pub summary: PreassemblyWorkspaceSummary,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateNodeFromGapNoteResult {
    pub node: NodeSummary,
    pub nodes: Vec<NodeSummary>,
    pub notes: Vec<PreassemblyNoteDto>,
    pub node_tasks: Vec<PreassemblyNodeTaskDto>,
    pub summary: PreassemblyWorkspaceSummary,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreassemblyNodeTaskMutationResult {
    pub task: PreassemblyNodeTaskDto,
    pub summary: PreassemblyWorkspaceSummary,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePreassemblyMetaInput {
    pub title: Option<String>,
    pub overrides: Option<VariableValues>,
    pub active_preset_id: Option<i64>,
    #[serde(default)]
    pub update_active_preset: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub master_key: String,
    pub version: String,
    pub data_dir: String,
    pub db_path: String,
    pub total_nodes: i64,
    pub total_fragments: i64,
    pub total_variables: i64,
    pub total_presets: i64,
    pub db_bytes_len: u64,
    pub reclaimable_bytes_len: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactResult {
    pub before_bytes_len: u64,
    pub after_bytes_len: u64,
    pub reclaimed_bytes_len: u64,
    pub migrated_fragments: usize,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    #[default]
    Normal,
    Parallel,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Parallel => "parallel",
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeSummary {
    pub available_langs: Vec<String>,
    pub id: i64,
    pub parent_id: Option<i64>,
    pub platform_id: i64,
    pub kind: NodeKind,
    pub layout_columns: i64,
    pub sort_order: i64,
    pub title: String,
    pub condition_note: String,
    pub tags: Vec<String>,
    pub has_fragment: bool,
    pub parallel_image_count: i64,
    pub binding_count: i64,
    pub local_binding_count: i64,
    pub global_binding_count: i64,
    pub global_affected_count: i64,
    pub global_potential_count: i64,
    pub global_decoupled: bool,
    pub decoupled_global_binding_count: i64,
    pub stale_binding_count: i64,
    pub plain_preview: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateNodeInput {
    pub parent_id: Option<i64>,
    pub kind: Option<NodeKind>,
    #[serde(default)]
    pub layout_columns: Option<i64>,
    pub title: String,
    pub condition_note: Option<String>,
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub platform_id: Option<i64>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TocParseOptions {
    #[serde(default)]
    pub strip_numbering: bool,
    #[serde(default = "default_true")]
    pub clean_artifacts: bool,
    #[serde(default = "default_true")]
    pub infer_hierarchy: bool,
}

impl Default for TocParseOptions {
    fn default() -> Self {
        Self { strip_numbering: false, clean_artifacts: true, infer_hierarchy: true }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TocParsedItemDto {
    pub line_number: usize,
    pub raw_line: String,
    pub title: String,
    pub title_without_numbering: String,
    pub numbering: Option<String>,
    pub page_number: Option<String>,
    pub depth: i64,
    pub inferred_by: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TocSkippedLineDto {
    pub line_number: usize,
    pub raw_line: String,
    pub reason: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TocParseResult {
    pub items: Vec<TocParsedItemDto>,
    pub skipped: Vec<TocSkippedLineDto>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCreateNodeItemInput {
    pub title: String,
    pub depth: i64,
    pub kind: Option<NodeKind>,
    pub tags: Option<Vec<String>>,
    pub condition_note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCreateNodesInput {
    pub parent_id: Option<i64>,
    pub items: Vec<BatchCreateNodeItemInput>,
    #[serde(default)]
    pub platform_id: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCreateNodesResult {
    pub created_node_ids: Vec<i64>,
    pub created_count: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNodeInput {
    pub id: i64,
    pub kind: Option<NodeKind>,
    #[serde(default)]
    pub layout_columns: Option<i64>,
    pub title: Option<String>,
    pub condition_note: Option<String>,
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub platform_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveNodeInput {
    pub id: i64,
    pub new_parent_id: Option<i64>,
    pub new_sort_order: i64,
    #[serde(default)]
    pub new_platform_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayoutBlockDto {
    Paragraph {
        #[serde(rename = "segmentId")]
        segment_id: i64,
    },
    Table {
        #[serde(rename = "columnWidthsPct")]
        column_widths_pct: Vec<f32>,
        rows: Vec<TableRowDto>,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableRowDto {
    pub cells: Vec<TableCellDto>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableCellDto {
    pub col_index: usize,
    pub col_span: usize,
    pub row_span: usize,
    pub segment_ids: Vec<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FragmentDetail {
    pub lang: String,
    pub id: i64,
    pub node_id: i64,
    pub content_hash: String,
    pub parser_version: i64,
    pub rtf_bytes_len: usize,
    pub plain_text: String,
    pub preview_html: Option<String>,
    pub rtf_meta: RtfMeta,
    pub segments: Vec<RtfSegmentDto>,
    pub layout_blocks: Vec<LayoutBlockDto>,
    pub bindings: Vec<VariableBindingDto>,
    pub global_decoupled: bool,
    pub global_affected_count: i64,
    pub global_potential_count: i64,
    pub decoupled_global_binding_count: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FragmentImageDto {
    pub index: usize,
    pub hash: String,
    pub mime: String,
    pub original_format: String,
    pub source_kind: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bytes_len: usize,
    pub data_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParallelImageDto {
    pub id: i64,
    pub node_id: i64,
    pub hash: String,
    pub mime: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bytes_len: usize,
    pub note: String,
    pub sort_order: i64,
    pub data_url: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RtfMeta {
    pub ansi_code_page: u32,
    pub has_tables: bool,
    pub has_floating_tables: bool,
    pub has_group_shapes: bool,
    pub has_shape_text: bool,
    pub has_pictures: bool,
    pub parse_warnings: Vec<String>,
    pub editable: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    Body,
    TableCell,
    ShapeText,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RtfSegmentDto {
    pub segment_id: i64,
    pub kind: SegmentKind,
    pub label: String,
    pub text: String,
    pub byte_start: usize,
    pub byte_end: usize,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingMode {
    GlobalText,
    ExactOccurrence,
}

impl BindingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GlobalText => "global_text",
            Self::ExactOccurrence => "exact_occurrence",
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingScope {
    All,
    BodyOnly,
    ShapeOnly,
}

impl BindingScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::BodyOnly => "body_only",
            Self::ShapeOnly => "shape_only",
        }
    }

    pub fn includes(self, kind: SegmentKind) -> bool {
        match self {
            Self::All => true,
            Self::BodyOnly => kind != SegmentKind::ShapeText,
            Self::ShapeOnly => kind == SegmentKind::ShapeText,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariableBindingDto {
    pub id: i64,
    pub fragment_id: Option<i64>,
    pub excluded_in_fragment: bool,
    pub match_count_in_fragment: usize,
    pub global_affected_fragments: i64,
    pub global_affected_occurrences: i64,
    pub variable_id: i64,
    pub variable_key: String,
    pub variable_label: String,
    pub variable_description: String,
    pub mode: BindingMode,
    pub source_text: String,
    pub scope: BindingScope,
    pub locator: Option<ExactLocatorDto>,
    pub stale: bool,
    pub stale_reason: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExactLocatorDto {
    pub fragment_content_hash: String,
    pub parser_version: i64,
    pub segment_id: i64,
    pub source_byte_start: usize,
    pub source_byte_end: usize,
    pub expected_text: String,
    pub prefix_context: String,
    pub suffix_context: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureResult {
    pub fragment: FragmentDetail,
    pub captured_formats: Vec<String>,
    pub stale_bindings_count: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderPreviewResult {
    pub ok: bool,
    pub replaced_count: usize,
    pub shape_replaced_count: usize,
    pub unresolved_bindings: Vec<BindingIssue>,
    pub conflicts: Vec<ConflictIssue>,
    pub warnings: Vec<String>,
    pub segment_previews: Vec<SegmentPreviewDto>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentPreviewDto {
    pub segment_id: i64,
    pub kind: SegmentKind,
    pub label: String,
    pub original_text: String,
    pub rendered_text: String,
    pub changed_count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingIssue {
    pub binding_id: i64,
    pub variable_id: i64,
    pub variable_label: String,
    pub reason: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictIssue {
    pub binding_id_a: i64,
    pub binding_id_b: i64,
    pub segment_id: i64,
    pub description: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyResult {
    pub ok: bool,
    pub rtf_bytes_len: usize,
    pub replaced_count: usize,
    pub shape_replaced_count: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordExportResult {
    pub ok: bool,
    pub path: String,
    pub format: String,
    pub bytes_len: u64,
    pub rtf_bytes_len: usize,
    pub replaced_count: usize,
    pub shape_replaced_count: usize,
    pub engine: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickOpenWordResult {
    pub ok: bool,
    pub path: String,
    pub format: String,
    pub bytes_len: u64,
    pub rtf_bytes_len: usize,
    pub replaced_count: usize,
    pub shape_replaced_count: usize,
    pub engine: Option<String>,
    pub warnings: Vec<String>,
    pub cleaned_temp_count: usize,
    pub kept_open_temp_count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssemblyVariableUsageDto {
    pub variable_id: i64,
    pub key: String,
    pub label: String,
    pub category: String,
    pub description: String,
    pub default_value: String,
    pub effective_value: String,
    pub chapter_count: usize,
    pub occurrence_count: usize,
    pub unresolved_count: usize,
    pub node_ids: Vec<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssemblyChapterPreviewDto {
    pub node_id: i64,
    pub title: String,
    pub kind: NodeKind,
    pub layout_columns: i64,
    pub condition_note: String,
    pub tags: Vec<String>,
    pub has_preview_html: bool,
    pub ok: bool,
    pub replaced_count: usize,
    pub shape_replaced_count: usize,
    pub unresolved_bindings: Vec<BindingIssue>,
    pub conflicts: Vec<ConflictIssue>,
    pub warnings: Vec<String>,
    pub segment_previews: Vec<SegmentPreviewDto>,
}

pub(crate) fn validate_layout_columns(columns: i64) -> Result<u8> {
    match columns {
        1 => Ok(1),
        2 => Ok(2),
        _ => Err(AppError::invalid("章节分栏仅支持单栏(1)或两栏(2)")),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum WordPaperSize {
    #[default]
    #[serde(rename = "a4")]
    A4,
    #[serde(rename = "a5")]
    A5,
    #[serde(rename = "b5")]
    B5,
    Letter,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum WordPageOrientation {
    #[default]
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum WordSectionBreakMode {
    #[default]
    Continuous,
    #[serde(rename = "next_page")]
    NextPage,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct WordPageLayout {
    pub paper_size: WordPaperSize,
    pub orientation: WordPageOrientation,
    pub margin_top_cm: f64,
    pub margin_bottom_cm: f64,
    pub margin_left_cm: f64,
    pub margin_right_cm: f64,
    pub gutter_cm: f64,
    pub column_spacing_cm: f64,
    pub column_line_between: bool,
    pub section_break_mode: WordSectionBreakMode,
}

impl Default for WordPageLayout {
    fn default() -> Self {
        Self {
            paper_size: WordPaperSize::default(),
            orientation: WordPageOrientation::default(),
            margin_top_cm: 2.0,
            margin_bottom_cm: 2.0,
            margin_left_cm: 2.0,
            margin_right_cm: 2.0,
            gutter_cm: 0.0,
            column_spacing_cm: 0.75,
            column_line_between: false,
            section_break_mode: WordSectionBreakMode::default(),
        }
    }
}

impl WordPageLayout {
    pub(crate) fn dimensions_cm(&self) -> (f64, f64) {
        let (width, height) = match self.paper_size {
            WordPaperSize::A4 => (21.0, 29.7),
            WordPaperSize::A5 => (14.8, 21.0),
            WordPaperSize::B5 => (18.2, 25.7),
            WordPaperSize::Letter => (21.59, 27.94),
        };
        match self.orientation {
            WordPageOrientation::Portrait => (width, height),
            WordPageOrientation::Landscape => (height, width),
        }
    }

    pub fn validate(&self) -> Result<()> {
        for (name, value, max) in [
            ("上边距", self.margin_top_cm, 10.0),
            ("下边距", self.margin_bottom_cm, 10.0),
            ("左边距", self.margin_left_cm, 10.0),
            ("右边距", self.margin_right_cm, 10.0),
            ("装订线宽度", self.gutter_cm, 5.0),
            ("栏间距", self.column_spacing_cm, 5.0),
        ] {
            if !(0.0..=max).contains(&value) {
                return Err(AppError::invalid(format!("{name}必须在 0 至 {max} 厘米之间")));
            }
        }

        let (width, height) = self.dimensions_cm();
        let printable_width = width - self.margin_left_cm - self.margin_right_cm - self.gutter_cm;
        let printable_height = height - self.margin_top_cm - self.margin_bottom_cm;
        if printable_width < 3.0 || printable_height < 3.0 {
            return Err(AppError::invalid("页面可打印宽度和高度均须至少为 3 厘米"));
        }
        if printable_width - self.column_spacing_cm < 2.0 {
            return Err(AppError::invalid("两栏排版扣除栏间距后须至少有 2 厘米可用宽度"));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualAssemblyPreviewResult {
    pub lang: String,
    pub missing_lang_node_ids: Vec<i64>,
    pub fallback_node_ids: Vec<i64>,
    pub ok: bool,
    pub total_chapters: usize,
    pub total_replaced_count: usize,
    pub total_shape_replaced_count: usize,
    pub conflict_chapter_count: usize,
    pub unresolved_chapter_count: usize,
    pub chapters: Vec<AssemblyChapterPreviewDto>,
    pub variables: Vec<AssemblyVariableUsageDto>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualAssemblyExportResult {
    pub lang: String,
    pub missing_lang_node_ids: Vec<i64>,
    pub fallback_node_ids: Vec<i64>,
    pub ok: bool,
    pub path: String,
    pub format: String,
    pub bytes_len: u64,
    pub chapter_count: usize,
    pub total_replaced_count: usize,
    pub total_shape_replaced_count: usize,
    pub engine: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariableDefDto {
    pub id: i64,
    pub key: String,
    pub label: String,
    pub default_value: String,
    pub category: String,
    pub description: String,
    pub binding_count: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertVariableInput {
    pub id: Option<i64>,
    pub key: String,
    pub label: String,
    pub default_value: String,
    pub category: String,
    pub description: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBindingInput {
    pub fragment_id: i64,
    pub expected_content_hash: Option<String>,
    pub variable_id: Option<i64>,
    pub new_variable: Option<UpsertVariableInput>,
    pub mode: BindingMode,
    pub source_text: String,
    pub scope: BindingScope,
    pub segment_id: Option<i64>,
    pub char_start: Option<usize>,
    pub char_end: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBindingResult {
    pub binding: VariableBindingDto,
    pub match_count: i32,
    pub global_affected_fragments: i64,
    pub global_affected_occurrences: i64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBindingInput {
    pub expected_content_hash: Option<String>,
    pub variable_update: Option<UpsertVariableInput>,
    pub binding_id: i64,
    pub variable_id: Option<i64>,
    pub mode: Option<BindingMode>,
    pub source_text: Option<String>,
    pub scope: Option<BindingScope>,
    pub fragment_id: Option<i64>,
    pub segment_id: Option<i64>,
    pub char_start: Option<usize>,
    pub char_end: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBindingResult {
    pub binding: VariableBindingDto,
    pub match_count: i32,
    pub global_affected_fragments: i64,
    pub global_affected_occurrences: i64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchHighlightDto {
    pub binding_id: i64,
    pub variable_id: i64,
    pub segment_id: i64,
    pub char_start: usize,
    pub char_end: usize,
    pub matched_text: String,
    pub stale: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetDto {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub values: VariableValues,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupResult {
    pub path: String,
    pub previous_db_path: Option<String>,
    pub bytes_len: u64,
    pub db_bytes_len: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageDto {
    pub code: String,
    pub name: String,
    pub short_label: String,
    pub sort_order: i64,
    pub is_default: bool,
    pub is_builtin: bool,
    pub fragment_count: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertLanguageInput {
    pub code: String,
    pub name: String,
    pub short_label: Option<String>,
    pub sort_order: Option<i64>,
}
