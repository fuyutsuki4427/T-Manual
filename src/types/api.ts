export interface AppError {
  code: string;
  message: string;
}

export interface AppInfo {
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

export interface NodeSummary {
  id: number;
  parentId: number | null;
  sortOrder: number;
  kind: NodeKind;
  title: string;
  conditionNote: string;
  tags: string[];
  hasFragment: boolean;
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
  kind?: NodeKind;
  title: string;
  conditionNote?: string;
  tags?: string[];
}

export interface UpdateNodeInput {
  id: number;
  kind?: NodeKind;
  title?: string;
  conditionNote?: string;
  tags?: string[];
}

export interface MoveNodeInput {
  id: number;
  newParentId: number | null;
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
  variableId: number;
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
  title: string;
  conditionNote: string;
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
  title?: string | null;
  activePresetId?: number | null;
  updateActivePreset?: boolean;
}
