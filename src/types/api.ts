export interface AppError {
  code: string;
  message: string;
}

export interface AppInfo {
  masterKey: string;
  version: string;
  dataDir: string;
  dbPath: string;
  totalNodes: number;
  totalFragments: number;
  totalVariables: number;
  totalPresets: number;
  dbBytesLen: number;
  reclaimableBytesLen: number;
}

export type NodeKind = 'normal' | 'parallel';

export type PlatformColor =
  | 'blue'
  | 'indigo'
  | 'violet'
  | 'emerald'
  | 'teal'
  | 'amber'
  | 'rose'
  | 'slate';

export interface PlatformDto {
  id: number;
  name: string;
  code: string;
  description: string;
  color: PlatformColor | string;
  sortOrder: number;
  isDefault: boolean;
  nodeCount: number;
  rootNodeCount: number;
  fragmentCount: number;
  createdAt: string;
  updatedAt: string;
}

export interface CreatePlatformInput {
  name: string;
  code?: string | null;
  description?: string | null;
  color?: PlatformColor | string | null;
  isDefault?: boolean | null;
}

export interface UpdatePlatformInput {
  id: number;
  name?: string | null;
  code?: string | null;
  description?: string | null;
  color?: PlatformColor | string | null;
  isDefault?: boolean | null;
}

export interface ReorderPlatformsInput {
  platformIds: number[];
}

export interface DeletePlatformInput {
  id: number;
  migrateToPlatformId?: number | null;
  deleteNodes?: boolean;
}

export interface LanguageDto {
  code: string;
  name: string;
  shortLabel: string;
  sortOrder: number;
  isDefault: boolean;
  isBuiltin: boolean;
  fragmentCount: number;
}

export interface UpsertLanguageInput {
  code: string;
  name: string;
  shortLabel?: string | null;
  sortOrder?: number | null;
}

export type LayoutColumns = 1 | 2;
export type WordPaperSize = 'a4' | 'a5' | 'b5' | 'letter';
export type WordPageOrientation = 'portrait' | 'landscape';
export type WordSectionBreakMode = 'continuous' | 'next_page';

export interface WordPageLayout {
  paperSize: WordPaperSize;
  orientation: WordPageOrientation;
  marginTopCm: number;
  marginBottomCm: number;
  marginLeftCm: number;
  marginRightCm: number;
  gutterCm: number;
  columnSpacingCm: number;
  columnLineBetween: boolean;
  sectionBreakMode: WordSectionBreakMode;
}

export interface NodeSummary {
  id: number;
  parentId: number | null;
  platformId: number;
  sortOrder: number;
  kind: NodeKind;
  layoutColumns: LayoutColumns;
  title: string;
  conditionNote: string;
  tags: string[];
  hasFragment: boolean;
  availableLangs: string[];
  parallelImageCount: number;
  bindingCount: number;
  localBindingCount: number;
  globalBindingCount: number;
  globalAffectedCount: number;
  globalPotentialCount: number;
  globalDecoupled: boolean;
  decoupledGlobalBindingCount: number;
  staleBindingCount: number;
  plainPreview: string;
  createdAt: string;
  updatedAt: string;
}

export interface TreeNode extends NodeSummary {
  children: TreeNode[];
}

export interface CreateNodeInput {
  parentId?: number | null;
  platformId?: number | null;
  kind?: NodeKind;
  layoutColumns?: LayoutColumns;
  title: string;
  conditionNote?: string;
  tags?: string[];
}

export interface UpdateNodeInput {
  id: number;
  platformId?: number | null;
  kind?: NodeKind;
  layoutColumns?: LayoutColumns;
  title?: string;
  conditionNote?: string;
  tags?: string[];
}

export interface MoveNodeInput {
  id: number;
  newParentId: number | null;
  newPlatformId?: number | null;
  newSortOrder: number;
}

export type SegmentKind = 'body' | 'table_cell' | 'shape_text';
export type BindingMode = 'global_text' | 'exact_occurrence';
export type BindingScope = 'all' | 'body_only' | 'shape_only';

export interface RtfMeta {
  ansiCodePage: number;
  hasTables: boolean;
  hasFloatingTables: boolean;
  hasGroupShapes: boolean;
  hasShapeText: boolean;
  hasPictures: boolean;
  parseWarnings: string[];
  editable: boolean;
}

export interface RtfSegmentDto {
  segmentId: number;
  kind: SegmentKind;
  label: string;
  text: string;
  byteStart: number;
  byteEnd: number;
}

export interface TableCellDto {
  colIndex: number;
  colSpan: number;
  rowSpan: number;
  segmentIds: number[];
}

export interface TableRowDto {
  cells: TableCellDto[];
}

export type LayoutBlockDto =
  | {
      kind: 'paragraph';
      segmentId: number;
    }
  | {
      kind: 'table';
      columnWidthsPct: number[];
      rows: TableRowDto[];
    };

export interface ExactLocatorDto {
  fragmentContentHash: string;
  parserVersion: number;
  segmentId: number;
  sourceByteStart: number;
  sourceByteEnd: number;
  expectedText: string;
  prefixContext: string;
  suffixContext: string;
}

export interface VariableBindingDto {
  id: number;
  fragmentId: number | null;
  variableId: number;
  variableKey: string;
  variableLabel: string;
  variableDescription: string;
  mode: BindingMode;
  sourceText: string;
  scope: BindingScope;
  locator: ExactLocatorDto | null;
  stale: boolean;
  staleReason: string | null;
  excludedInFragment: boolean;
  matchCountInFragment: number;
  globalAffectedFragments: number;
  globalAffectedOccurrences: number;
}

export interface FragmentDetail {
  id: number;
  nodeId: number;
  lang: string;
  contentHash: string;
  parserVersion: number;
  rtfBytesLen: number;
  plainText: string;
  previewHtml: string | null;
  rtfMeta: RtfMeta;
  segments: RtfSegmentDto[];
  layoutBlocks: LayoutBlockDto[];
  bindings: VariableBindingDto[];
  globalDecoupled: boolean;
  globalAffectedCount: number;
  globalPotentialCount: number;
  decoupledGlobalBindingCount: number;
  updatedAt: string;
}

export interface CaptureResult {
  fragment: FragmentDetail;
  capturedFormats: string[];
  staleBindingsCount: number;
  warnings: string[];
}

export interface BindingIssue {
  bindingId: number;
  variableId: number;
  variableLabel: string;
  reason: string;
}

export interface ConflictIssue {
  bindingIdA: number;
  bindingIdB: number;
  segmentId: number;
  description: string;
}

export interface SegmentPreviewDto {
  segmentId: number;
  kind: SegmentKind;
  label: string;
  originalText: string;
  renderedText: string;
  changedCount: number;
}

export interface RenderPreviewResult {
  ok: boolean;
  replacedCount: number;
  shapeReplacedCount: number;
  unresolvedBindings: BindingIssue[];
  conflicts: ConflictIssue[];
  warnings: string[];
  segmentPreviews: SegmentPreviewDto[];
}

export interface CopyResult {
  ok: boolean;
  rtfBytesLen: number;
  replacedCount: number;
  shapeReplacedCount: number;
  warnings: string[];
}

export interface WordExportResult {
  ok: boolean;
  path: string;
  format: 'docx' | 'doc' | 'rtf' | string;
  bytesLen: number;
  rtfBytesLen: number;
  replacedCount: number;
  shapeReplacedCount: number;
  engine: string | null;
  warnings: string[];
}

export interface QuickOpenWordResult {
  ok: boolean;
  path: string;
  format: 'docx' | 'doc' | 'rtf' | string;
  bytesLen: number;
  rtfBytesLen: number;
  replacedCount: number;
  shapeReplacedCount: number;
  engine: string | null;
  warnings: string[];
  cleanedTempCount: number;
  keptOpenTempCount: number;
}

export interface VariableDefDto {
  id: number;
  key: string;
  label: string;
  defaultValue: string;
  category: string;
  description: string;
  bindingCount: number;
}

export interface UpsertVariableInput {
  id?: number | null;
  key: string;
  label: string;
  defaultValue: string;
  category: string;
  description: string;
}

export interface CreateBindingInput {
  fragmentId: number;
  expectedContentHash: string;
  variableId: number | null;
  newVariable?: UpsertVariableInput | null;
  mode: BindingMode;
  sourceText: string;
  scope: BindingScope;
  segmentId?: number | null;
  charStart?: number | null;
  charEnd?: number | null;
}

export interface CreateBindingResult {
  binding: VariableBindingDto;
  matchCount: number;
  globalAffectedFragments: number;
  globalAffectedOccurrences: number;
  warnings: string[];
}

export interface UpdateBindingInput {
  expectedContentHash?: string;
  variableUpdate?: UpsertVariableInput | null;
  bindingId: number;
  variableId?: number | null;
  mode?: BindingMode | null;
  sourceText?: string | null;
  scope?: BindingScope | null;
  fragmentId?: number | null;
  segmentId?: number | null;
  charStart?: number | null;
  charEnd?: number | null;
}

export interface UpdateBindingResult {
  binding: VariableBindingDto;
  matchCount: number;
  globalAffectedFragments: number;
  globalAffectedOccurrences: number;
  warnings: string[];
}

export interface MatchHighlightDto {
  bindingId: number;
  variableId: number;
  segmentId: number;
  charStart: number;
  charEnd: number;
  matchedText: string;
  stale: boolean;
}

export interface PresetDto {
  id: number;
  name: string;
  description: string;
  values: Record<string, string>;
  updatedAt: string;
}

export interface BackupResult {
  path: string;
  previousDbPath: string | null;
  bytesLen: number;
  dbBytesLen: number;
}

export interface CompactResult {
  beforeBytesLen: number;
  afterBytesLen: number;
  reclaimedBytesLen: number;
  migratedFragments: number;
}

export interface CopyQueueItem {
  nodeId: number;
  lang: string;
  fallback: boolean;
  title: string;
  conditionNote: string;
  platformId?: number;
  platformName?: string;
  platformColor?: string;
  copied: boolean;
  lastCopiedAt: string | null;
}

export interface AssemblyVariableUsageDto {
  variableId: number;
  key: string;
  label: string;
  category: string;
  description: string;
  defaultValue: string;
  effectiveValue: string;
  chapterCount: number;
  occurrenceCount: number;
  unresolvedCount: number;
  nodeIds: number[];
}

export interface AssemblyChapterPreviewDto {
  nodeId: number;
  title: string;
  kind: NodeKind;
  layoutColumns: LayoutColumns;
  conditionNote: string;
  tags: string[];
  hasPreviewHtml: boolean;
  ok: boolean;
  replacedCount: number;
  shapeReplacedCount: number;
  unresolvedBindings: BindingIssue[];
  conflicts: ConflictIssue[];
  warnings: string[];
  segmentPreviews: SegmentPreviewDto[];
}

export interface ManualAssemblyPreviewResult {
  ok: boolean;
  lang: string;
  missingLangNodeIds: number[];
  fallbackNodeIds: number[];
  totalChapters: number;
  totalReplacedCount: number;
  totalShapeReplacedCount: number;
  conflictChapterCount: number;
  unresolvedChapterCount: number;
  chapters: AssemblyChapterPreviewDto[];
  variables: AssemblyVariableUsageDto[];
}

export interface ManualAssemblyExportResult {
  ok: boolean;
  lang?: string;
  missingLangNodeIds?: number[];
  fallbackNodeIds?: number[];
  path: string;
  format: 'docx' | 'doc' | 'rtf' | string;
  bytesLen: number;
  chapterCount: number;
  totalReplacedCount: number;
  totalShapeReplacedCount: number;
  engine: string | null;
  warnings: string[];
}

export interface FragmentImageDto {
  index: number;
  hash: string;
  mime: string;
  originalFormat: 'png' | 'jpeg' | 'emf' | string;
  sourceKind: 'inline' | 'shape_base' | 'shape_inline' | string;
  width: number | null;
  height: number | null;
  bytesLen: number;
  dataUrl: string;
}

export interface ParallelImageDto {
  id: number;
  nodeId: number;
  hash: string;
  mime: string;
  width: number | null;
  height: number | null;
  bytesLen: number;
  note: string;
  sortOrder: number;
  dataUrl: string;
  createdAt: string;
  updatedAt: string;
}

export type WorkspaceTarget =
  | { kind: 'master' }
  | { kind: 'preassembly'; id: string };

export type PreassemblyNoteKind = 'global' | 'chapter' | 'gap';
export type PreassemblyNoteStatus = 'pending' | 'done';
export type PreassemblyAnchorPreference = 'before' | 'after';

export interface PreassemblyNoteDto {
  id: string;
  kind: PreassemblyNoteKind;
  nodeId: number | null;
  parentId: number | null;
  afterNodeId: number | null;
  beforeNodeId: number | null;
  anchorPreference: PreassemblyAnchorPreference;
  sortOrder: number;
  body: string;
  status: PreassemblyNoteStatus;
  reply: string;
  createdAt: string;
  updatedAt: string;
}

export interface PreassemblyNodeTaskDto {
  nodeId: number;
  included: boolean;
  status: PreassemblyNoteStatus;
  completedAt: string | null;
  updatedAt: string;
}

export interface PreassemblyWorkspaceSummary {
  workspaceId: string;
  projectId: string;
  packageId: string;
  revision: number;
  title: string;
  sourceFilePath: string | null;
  activePresetId: number | null;
  localRevision: number;
  lastPackagedRevision: number;
  hasUnpackagedChanges: boolean;
  totalNodeCount: number;
  fragmentNodeCount: number;
  doneNodeCount: number;
  pendingNoteCount: number;
  totalNoteCount: number;
  createdAt: string;
  updatedAt: string;
  lastOpenedAt: string;
}

export interface PreassemblyWorkspaceState {
  nodes?: NodeSummary[];
  summary: PreassemblyWorkspaceSummary;
  overrides: Record<string, string>;
  notes: PreassemblyNoteDto[];
  nodeTasks: PreassemblyNodeTaskDto[];
}

export interface DraftPreassemblyNoteInput {
  id?: string | null;
  kind: PreassemblyNoteKind;
  nodeId?: number | null;
  parentId?: number | null;
  afterNodeId?: number | null;
  beforeNodeId?: number | null;
  anchorPreference?: PreassemblyAnchorPreference;
  sortOrder?: number;
  body: string;
}

export interface PmPreassemblyDraft {
  title: string;
  selectedNodeIds: number[];
  activePresetId: number | null;
  overrides: Record<string, string>;
  notes: DraftPreassemblyNoteInput[];
  updatedAt: string;
}

export interface ExportPreassemblyFromMasterInput {
  title: string;
  selectedNodeIds: number[];
  activePresetId: number | null;
  overrides: Record<string, string>;
  notes: DraftPreassemblyNoteInput[];
  targetPath: string;
}

export interface PreassemblyExportResult {
  path: string;
  projectId: string;
  packageId: string;
  revision: number;
  bytesLen: number;
  nodeCount: number;
  fragmentCount: number;
  noteCount: number;
  variableCount: number;
  presetCount: number;
  summary?: PreassemblyWorkspaceSummary | null;
}

export interface PreassemblyPackageInspection {
  path: string;
  formatVersion: number;
  projectId: string;
  packageId: string;
  revision: number;
  title: string;
  createdAt: string;
  producerVersion: string;
  nodeCount: number;
  fragmentCount: number;
  parallelNodeCount: number;
  variableCount: number;
  presetCount: number;
  noteCount: number;
  existingByPackage: PreassemblyWorkspaceSummary | null;
  existingByProject: PreassemblyWorkspaceSummary[];
}

export interface UpsertPreassemblyNoteInput {
  id?: string | null;
  kind: PreassemblyNoteKind;
  nodeId?: number | null;
  parentId?: number | null;
  afterNodeId?: number | null;
  beforeNodeId?: number | null;
  anchorPreference?: PreassemblyAnchorPreference;
  sortOrder?: number;
  body: string;
  status?: PreassemblyNoteStatus;
  reply?: string;
}

export interface PreassemblyNoteMutationResult {
  note: PreassemblyNoteDto;
  summary: PreassemblyWorkspaceSummary;
}

export interface CreateNodeFromGapNoteResult {
  node: NodeSummary;
  nodes: NodeSummary[];
  notes: PreassemblyNoteDto[];
  nodeTasks: PreassemblyNodeTaskDto[];
  summary: PreassemblyWorkspaceSummary;
}

export interface PreassemblyNodeTaskMutationResult {
  task: PreassemblyNodeTaskDto;
  summary: PreassemblyWorkspaceSummary;
}

export interface UpdatePreassemblyMetaInput {
  overrides?: Record<string, string>;
  title?: string | null;
  activePresetId?: number | null;
  updateActivePreset?: boolean;
}

// ==================== Continuous Capture ====================

export type CaptureSessionStatus = 'idle' | 'capturing' | 'paused';

export type CaptureContentKind =
  | 'rtf_text'
  | 'rtf_table'
  | 'rtf_mixed'
  | 'rtf_image_only'
  | 'pure_image';

export type CaptureItemTargetMode = 'chapter' | 'attach_parallel_image' | 'discard';

export type CommitCaptureMode = 'create_children' | 'bind_existing';

export interface CaptureDuplicateMatchDto {
  nodeId: number;
  title: string;
}

export interface CaptureDraftItemDto {
  id: string;
  sortOrder: number;
  capturedAt: string;
  contentKind: CaptureContentKind;
  contentHash: string;
  suggestedTitle: string;
  title: string;
  inferredDepth: number;
  depth: number;
  nodeKind: NodeKind;
  targetMode: CaptureItemTargetMode;
  attachToItemId: string | null;
  attachToNodeId: number | null;
  attachTargetKey?: string | null;
  bindToNodeId?: number | null;
  bindTargetKey?: string | null;
  tags: string[];
  conditionNote: string;
  imageNote: string;
  plainExcerpt: string;
  rtfBytesLen: number | null;
  hasTables: boolean;
  hasFloatingTables: boolean;
  hasGroupShapes: boolean;
  hasPictures: boolean;
  imageMime: string | null;
  imageWidth: number | null;
  imageHeight: number | null;
  imageBytesLen: number | null;
  duplicateInSessionOfId: string | null;
  duplicateInLibrary: CaptureDuplicateMatchDto[];
}

export interface ContinuousCaptureStateDto {
  status: CaptureSessionStatus;
  target: WorkspaceTarget;
  captureImages: boolean;
  floatingOpen: boolean;
  idleTimeoutSecs: number;
  lastActivityAt: string | null;
  autoPausedReason: string | null;
  lastCaptureNotice: string | null;
  items: CaptureDraftItemDto[];
}

export interface CaptureItemPreviewDto {
  id: string;
  contentKind: CaptureContentKind;
  plainText: string;
  previewHtml: string | null;
  imageDataUrl: string | null;
  warnings: string[];
}

export interface UpdateCaptureItemInput {
  id: string;
  title?: string | null;
  depth?: number | null;
  nodeKind?: NodeKind | null;
  targetMode?: CaptureItemTargetMode | null;
  updateAttachTarget?: boolean | null;
  attachToItemId?: string | null;
  attachToNodeId?: number | null;
  attachTargetKey?: string | null;
  updateBindTarget?: boolean | null;
  bindToNodeId?: number | null;
  bindTargetKey?: string | null;
  tags?: string[] | null;
  conditionNote?: string | null;
  imageNote?: string | null;
}

export interface CaptureBindAssignmentInput {
  itemId: string;
  nodeId: number | null;
}

export interface BatchUpdateCaptureItemsInput {
  ids: string[];
  depthDelta?: number | null;
  setDepth?: number | null;
  nodeKind?: NodeKind | null;
  targetMode?: CaptureItemTargetMode | null;
  updateBindTarget?: boolean | null;
  bindToNodeId?: number | null;
  bindTargetKey?: string | null;
  bindAssignments?: CaptureBindAssignmentInput[] | null;
  addTags?: string[] | null;
  removeTags?: string[] | null;
}

export interface CommitCaptureSessionInput {
  review: { targetKey: string; overwriteNodeIds: number[] };
  target: WorkspaceTarget;
  mode?: CommitCaptureMode;
  targetParentId?: number | null;
  targetPlatformId?: number | null;
  targetNodeId?: number | null;
  itemIds: string[];
  clearCommitted?: boolean | null;
  lang?: string | null;
}

export interface CommitCaptureResult {
  createdNodeIds: number[];
  updatedNodeIds: number[];
  lang: string;
  attachedImageCount: number;
  skippedCount: number;
  warnings: string[];
  nodes: NodeSummary[];
  state: ContinuousCaptureStateDto;
}

export interface TocParseOptions {
  stripNumbering?: boolean;
  cleanArtifacts?: boolean;
  inferHierarchy?: boolean;
}

export interface TocParsedItemDto {
  lineNumber: number;
  rawLine: string;
  title: string;
  titleWithoutNumbering: string;
  numbering: string | null;
  pageNumber: string | null;
  depth: number;
  inferredBy: 'numbering' | 'indent' | 'flat' | string;
}

export interface TocSkippedLineDto {
  lineNumber: number;
  rawLine: string;
  reason: string;
}

export interface TocParseResult {
  items: TocParsedItemDto[];
  skipped: TocSkippedLineDto[];
  warnings: string[];
}

export interface BatchCreateNodeItemInput {
  title: string;
  depth: number;
  kind?: NodeKind;
  tags?: string[];
  conditionNote?: string;
}

export interface BatchCreateNodesInput {
  parentId: number | null;
  platformId?: number | null;
  items: BatchCreateNodeItemInput[];
}

export interface BatchCreateNodesResult {
  createdNodeIds: number[];
  createdCount: number;
  warnings: string[];
}
