<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, toRef, watch } from 'vue';
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  Columns2,
  Copy,
  Eye,
  FileCode2,
  GitBranch,
  Globe,
  Image as ImageIcon,
  Images,
  Layers,
  List,
  MousePointerClick,
  PanelTop,
  Plus,
  Sparkles,
  Table2,
  Tag,
  Trash2,
  Unlink,
} from 'lucide-vue-next';
import { useWorkspaceApi } from '../composables/useWorkspaceApi';
import { useFragmentImages } from '../composables/useFragmentImages';
import {
  buildTableCellContextMap,
  computeTableStats,
  trimmedScalarRange,
  type TableBlockStats,
} from '../utils/tableLayout';
import { getPlatformTheme } from '../utils/platforms';
import { tagBadgeStyle } from '../utils/tags';
import {
  buildWordColumnsCss,
  formatWordPageLayoutSummary,
  normalizeLayoutColumns,
  useWordPageLayout,
} from '../utils/wordLayout';
import FragmentImageGallery from './FragmentImageGallery.vue';
import ParallelImageGallery from './ParallelImageGallery.vue';
import FragmentLangReferencePane from './workspace/FragmentLangReferencePane.vue';
import FragmentReferenceStrip from './workspace/FragmentReferenceStrip.vue';
import FragmentVisualPreviewPane from './workspace/FragmentVisualPreviewPane.vue';
import FragmentBindingModal, { type BindingSelectionInfo } from './workspace/FragmentBindingModal.vue';
import type {
  BindingMode,
  BindingScope,
  FragmentDetail,
  LanguageDto,
  LayoutColumns,
  MatchHighlightDto,
  NodeSummary,
  PlatformDto,
  RenderPreviewResult,
  RtfSegmentDto,
  TableCellDto,
  TableRowDto,
  VariableDefDto,
} from '../types/api';

const props = defineProps<{
  node: NodeSummary | null;
  fragment: FragmentDetail | null;
  variables: VariableDefDto[];
  highlights: MatchHighlightDto[];
  activeBindingId: number | null;
  renderPreview: RenderPreviewResult | null;
  rebindTargetBindingId: number | null;
  loading: boolean;
  editorActive: boolean;
  languages?: LanguageDto[];
  activeLang?: string;
  referenceFragment?: FragmentDetail | null;
  platforms?: PlatformDto[];
}>();

const emit = defineEmits<{
  (e: 'capture-clipboard'): void;
  (e: 'copy-raw'): void;
  (e: 'delete-fragment'): void;
  (e: 'select-lang', code: string): void;
  (e: 'manage-languages'): void;
  (e: 'copy-from-default-lang'): void;
  (e: 'create-binding', payload: {
    variableId: number | null;
    newVarKey: string;
    newVarLabel: string;
    newVarDefault: string;
    newVarCategory: string;
    newVarDescription: string;
    mode: BindingMode;
    sourceText: string;
    scope: BindingScope;
    segmentId: number;
    charStart: number;
    charEnd: number;
  }): void;
  (e: 'complete-rebind', payload: {
    bindingId: number;
    segmentId: number;
    charStart: number;
    charEnd: number;
  }): void;
  (e: 'cancel-rebind'): void;
  (e: 'select-binding', bindingId: number): void;
  (e: 'toggle-fragment-decoupled', decoupled: boolean): void;
  (e: 'manage-tags', nodeId: number): void;
  (e: 'update-node-columns', payload: { nodeId: number; layoutColumns: LayoutColumns }): void;
  (e: 'parallel-images-changed', payload: { nodeId: number; count: number }): void;
  (e: 'notify', payload: { text: string; kind: 'success' | 'error' | 'info' }): void;
}>();

type WorkspaceTab = 'binding' | 'html' | 'images' | 'parallel_images';
type BindingViewMode = 'layout' | 'flat';
type ReferenceMode = 'images' | 'html';
type ReferenceHeight = 'sm' | 'md' | 'lg';
const ACTIVE_TAB_STORAGE_KEY = 't-manual:workspace-active-tab:v1';
const BINDING_VIEW_MODE_STORAGE_KEY = 't-manual:binding-view-mode:v1';

const showLangRefPane = ref(false);
const langRefMode = ref<'text' | 'html'>('text');

const effectiveLang = computed(() => props.activeLang ?? 'zh');
const nodePlatform = computed(() => {
  if (!props.node || !props.platforms || props.platforms.length === 0) return null;
  return props.platforms.find((p) => p.id === props.node!.platformId) ?? null;
});
const defaultLangObj = computed(
  () => props.languages?.find((l) => l.isDefault) ?? props.languages?.[0] ?? null,
);
const defaultLangCode = computed(() => defaultLangObj.value?.code ?? 'zh');
const defaultLangName = computed(() => defaultLangObj.value?.name ?? '中文');
const activeLangObj = computed(
  () => props.languages?.find((l) => l.code === effectiveLang.value) ?? null,
);
const activeLangName = computed(() => activeLangObj.value?.name ?? effectiveLang.value);
const isNonDefaultLang = computed(() => effectiveLang.value !== defaultLangCode.value);
const nodeAvailableLangs = computed(() => new Set(props.node?.availableLangs ?? []));
const hasDefaultLangFragment = computed(() => nodeAvailableLangs.value.has(defaultLangCode.value));
const canCompareDefaultLang = computed(
  () => isNonDefaultLang.value && Boolean(props.referenceFragment),
);
const referenceHtmlSrcDoc = computed(() => {
  const html = props.referenceFragment?.previewHtml;
  if (!html) return '';
  return `<!DOCTYPE html><html><head><meta charset="utf-8"><style>body{margin:12px;font-family:"Microsoft YaHei",sans-serif;font-size:13px;line-height:1.5;color:#1e293b}table{border-collapse:collapse;max-width:100%}td,th{border:1px solid #cbd5e1;padding:4px 6px}img{max-width:100%;height:auto}</style></head><body>${html}</body></html>`;
});

watch(isNonDefaultLang, (nonDefault) => {
  if (!nonDefault) showLangRefPane.value = false;
});

function loadSavedTab(): WorkspaceTab {
  try {
    const raw = window.localStorage.getItem(ACTIVE_TAB_STORAGE_KEY);
    if (raw === 'binding' || raw === 'html' || raw === 'images' || raw === 'parallel_images') {
      return raw;
    }
  } catch {
    // Ignore storage access errors
  }
  return 'binding';
}

function loadSavedBindingViewMode(): BindingViewMode {
  try {
    const raw = window.localStorage.getItem(BINDING_VIEW_MODE_STORAGE_KEY);
    if (raw === 'layout' || raw === 'flat') {
      return raw;
    }
  } catch {
    // Ignore storage access errors
  }
  return 'layout';
}

const activeTab = ref<WorkspaceTab>(loadSavedTab());
watch(activeTab, (tab) => {
  try {
    window.localStorage.setItem(ACTIVE_TAB_STORAGE_KEY, tab);
  } catch {
    // Ignore storage quota errors
  }
});

const bindingViewMode = ref<BindingViewMode>(loadSavedBindingViewMode());
watch(bindingViewMode, (mode) => {
  try {
    window.localStorage.setItem(BINDING_VIEW_MODE_STORAGE_KEY, mode);
  } catch {
    // Ignore storage quota errors
  }
});

const showReferencePane = ref(false);
const referenceMode = ref<ReferenceMode>('images');
const referenceHeight = ref<ReferenceHeight>('md');
const showRenderedPreview = ref(false);
const segmentRowEls = new Map<number, HTMLElement>();
const segmentTextEls = new Map<number, HTMLElement>();
let pendingSelectionSeg: RtfSegmentDto | null = null;

const workspaceApi = useWorkspaceApi();
const {
  loadingChapterImages,
  chapterImagesError,
  loadingParallelImages,
  parallelImagesError,
  currentChapterImages,
  hasLoadedCurrentImages,
  currentParallelImages,
  parallelImageBadgeCount,
  ensureParallelImagesLoaded,
  handleParallelImagesAdded,
  handleParallelImageDeleted,
  handleSaveParallelImageNote,
  clearImageCaches,
} = useFragmentImages({
  node: toRef(props, 'node'),
  fragment: toRef(props, 'fragment'),
  activeTab,
  showReferencePane,
  referenceMode,
  workspaceApi,
  onParallelImagesChanged: (payload) => emit('parallel-images-changed', payload),
  onNotify: (payload) => emit('notify', payload),
});

watch(
  () => props.rebindTargetBindingId,
  (target) => {
    if (target !== null) {
      activeTab.value = 'binding';
    }
  }
);

// Selection popover state
const bindModalOpen = ref(false);
const bindSelection = ref<BindingSelectionInfo | null>(null);

watch(
  [() => props.node?.id, () => props.fragment?.id, () => props.fragment?.contentHash],
  () => {
    clearPendingSelection();
    bindSelection.value = null;
    showRenderedPreview.value = false;
    bindModalOpen.value = false;
  }
);

watch(
  () => props.fragment?.contentHash,
  () => {
    const frag = props.fragment;
    if (!frag) return;
    if (frag.rtfMeta.hasPictures) {
      referenceMode.value = 'images';
    } else if (frag.previewHtml) {
      referenceMode.value = 'html';
    }
  }
);

const bodySegments = computed(() =>
  (props.fragment?.segments ?? []).filter((s) => s.kind !== 'shape_text')
);
const shapeSegments = computed(() =>
  (props.fragment?.segments ?? []).filter((s) => s.kind === 'shape_text')
);
const segmentMap = computed(() => {
  const m = new Map<number, RtfSegmentDto>();
  for (const seg of props.fragment?.segments ?? []) {
    m.set(seg.segmentId, seg);
  }
  return m;
});

const highlightedSegmentIds = computed(() => {
  const set = new Set<number>();
  for (const h of props.highlights) {
    if (!h.stale && h.charEnd > h.charStart) {
      set.add(h.segmentId);
    }
  }
  return set;
});

const activeBindingSegmentIds = computed(() => {
  const set = new Set<number>();
  if (props.activeBindingId === null) return set;
  for (const h of props.highlights) {
    if (!h.stale && h.bindingId === props.activeBindingId) {
      set.add(h.segmentId);
    }
  }
  return set;
});

const hasLayoutTables = computed(() =>
  (props.fragment?.layoutBlocks ?? []).some((b) => b.kind === 'table')
);

const useLayoutView = computed(
  () => bindingViewMode.value === 'layout' && (props.fragment?.layoutBlocks?.length ?? 0) > 0
);

type EnrichedLayoutBlock =
  | {
      kind: 'paragraph';
      segmentId: number;
      segment: RtfSegmentDto;
    }
  | {
      kind: 'table';
      tableIndex: number;
      columnWidthsPct: number[];
      rows: TableRowDto[];
      stats: TableBlockStats;
    };

const renderedLayoutBlocks = computed<EnrichedLayoutBlock[]>(() => {
  const blocks = props.fragment?.layoutBlocks ?? [];
  const result: EnrichedLayoutBlock[] = [];
  let tableCounter = 0;
  for (const block of blocks) {
    if (block.kind === 'table') {
      tableCounter += 1;
      result.push({
        kind: 'table',
        tableIndex: tableCounter,
        columnWidthsPct: block.columnWidthsPct,
        rows: block.rows,
        stats: computeTableStats(block.rows, highlightedSegmentIds.value),
      });
    } else {
      const segment = segmentMap.value.get(block.segmentId);
      if (segment) {
        result.push({
          kind: 'paragraph',
          segmentId: block.segmentId,
          segment,
        });
      }
    }
  }
  return result;
});

const cellHeaderContextMap = computed(() =>
  buildTableCellContextMap(props.fragment?.layoutBlocks, segmentMap.value)
);

const hasReferenceImages = computed(
  () => Boolean(props.fragment?.rtfMeta.hasPictures) || currentChapterImages.value.length > 0
);
const hasReferenceHtml = computed(() => Boolean(props.fragment?.previewHtml));
const hasReferenceContent = computed(() => hasReferenceImages.value || hasReferenceHtml.value);

function toggleReferencePane(preferredMode?: ReferenceMode) {
  if (preferredMode) {
    referenceMode.value = preferredMode;
    showReferencePane.value = true;
    return;
  }
  if (!showReferencePane.value) {
    if (!hasReferenceImages.value && hasReferenceHtml.value) {
      referenceMode.value = 'html';
    } else if (hasReferenceImages.value) {
      referenceMode.value = 'images';
    }
  }
  showReferencePane.value = !showReferencePane.value;
}

function getTableCellStateClass(cell: TableCellDto): string {
  if (cell.segmentIds.length === 0) {
    return 'bg-slate-50/50';
  }
  if (cell.segmentIds.some((id) => activeBindingSegmentIds.value.has(id))) {
    return 'bg-amber-50/80 ring-2 ring-inset ring-amber-400';
  }
  if (cell.segmentIds.some((id) => highlightedSegmentIds.value.has(id))) {
    return 'bg-blue-50/35 hover:bg-blue-50/60';
  }
  return 'bg-white hover:bg-slate-50/90';
}

function getSegmentNumberTag(seg: RtfSegmentDto): string {
  const match = seg.label.match(/#\d+/);
  return match ? match[0] : `#${seg.segmentId}`;
}

function formatColumnWidth(raw: number): string {
  if (!Number.isFinite(raw) || raw <= 0) return 'auto';
  return `${Math.max(4, Math.min(85, raw)).toFixed(2)}%`;
}

const previewMap = computed(() => {
  const m = new Map<number, { originalText: string; renderedText: string; changedCount: number }>();
  if (props.renderPreview) {
    for (const sp of props.renderPreview.segmentPreviews) {
      m.set(sp.segmentId, sp);
    }
  }
  return m;
});

const { wordPageLayout } = useWordPageLayout();
const nodeLayoutColumns = computed<LayoutColumns>(() =>
  normalizeLayoutColumns(props.node?.layoutColumns)
);
const pageLayoutSummary = computed(() => formatWordPageLayoutSummary(wordPageLayout.value));

function setNodeLayoutColumns(cols: LayoutColumns) {
  if (!props.node || nodeLayoutColumns.value === cols) return;
  emit('update-node-columns', { nodeId: props.node.id, layoutColumns: cols });
}

// Sandboxed HTML document with strict CSP (no scripts, only inline styles + data: images)
const safeHtmlSrcDoc = computed(() => {
  if (!props.fragment?.previewHtml) return '';
  const cols = nodeLayoutColumns.value;
  const colClass = cols === 2 ? 'tm-columns-2' : 'tm-columns-1';
  const layoutCss = buildWordColumnsCss(wordPageLayout.value);
  return `<!doctype html>
<html>
<head>
<meta charset="utf-8" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline';" />
<style>
  html, body { margin: 0; padding: 0; background: #edf2f7; }
  body { font-family: "Microsoft YaHei", SimSun, sans-serif; font-size: 13px; line-height: 1.55; color: #1e293b; padding: 18px 14px 28px; }
  table { border-collapse: collapse; max-width: 100%; }
  td, th { border: 1px solid #cbd5e1; padding: 4px 8px; }
  img { max-width: 100%; height: auto; }
  ${layoutCss}
</style>
</head>
<body>
  <div class="tm-word-paper">
    <div class="${colClass}">${props.fragment.previewHtml}</div>
  </div>
</body>
</html>`;
});

function setSegmentRowEl(segmentId: number, el: unknown) {
  if (el instanceof HTMLElement) {
    segmentRowEls.set(segmentId, el);
  } else {
    segmentRowEls.delete(segmentId);
  }
}

function setSegmentTextEl(segmentId: number, el: unknown) {
  if (el instanceof HTMLElement) {
    segmentTextEls.set(segmentId, el);
  } else {
    segmentTextEls.delete(segmentId);
  }
}

interface TextRun {
  text: string;
  highlight: MatchHighlightDto | null;
}

// Split a segment's Unicode text into non-overlapping runs for clean highlight rendering
function buildRuns(seg: RtfSegmentDto): TextRun[] {
  const chars = Array.from(seg.text);
  const segHighlights = props.highlights
    .filter((h) => h.segmentId === seg.segmentId && !h.stale && h.charEnd > h.charStart)
    .sort((a, b) => a.charStart - b.charStart || (b.charEnd - b.charStart) - (a.charEnd - a.charStart));

  if (segHighlights.length === 0) {
    return [{ text: seg.text, highlight: null }];
  }

  const runs: TextRun[] = [];
  let cursor = 0;
  for (const h of segHighlights) {
    const start = Math.max(cursor, Math.min(h.charStart, chars.length));
    const end = Math.max(start, Math.min(h.charEnd, chars.length));
    if (start > cursor) {
      runs.push({ text: chars.slice(cursor, start).join(''), highlight: null });
    }
    if (end > start) {
      runs.push({ text: chars.slice(start, end).join(''), highlight: h });
      cursor = end;
    }
  }
  if (cursor < chars.length) {
    runs.push({ text: chars.slice(cursor).join(''), highlight: null });
  }
  return runs;
}

// Convert UTF-16 DOM selection offset within a segment text container into exact Unicode scalar index (matching Rust char offsets)
function computeScalarOffset(container: HTMLElement, targetNode: Node, targetOffset: number): number {
  const range = document.createRange();
  range.selectNodeContents(container);
  range.setEnd(targetNode, targetOffset);
  const prefixText = range.toString();
  return Array.from(prefixText).length;
}

function clearPendingSelection() {
  pendingSelectionSeg = null;
  window.removeEventListener('mouseup', onWindowSelectionMouseUp);
}

function onSegmentMouseDown(seg: RtfSegmentDto, e: MouseEvent) {
  if (e.button !== 0 || e.detail >= 2 || !props.fragment?.rtfMeta.editable || showRenderedPreview.value) return;
  pendingSelectionSeg = seg;
  window.removeEventListener('mouseup', onWindowSelectionMouseUp);
  window.addEventListener('mouseup', onWindowSelectionMouseUp, { once: true });
}

function onWindowSelectionMouseUp() {
  const seg = pendingSelectionSeg;
  clearPendingSelection();
  if (seg) {
    processSegmentSelection(seg);
  }
}

function onSegmentMouseUp(seg: RtfSegmentDto, e?: MouseEvent) {
  if (e && e.detail >= 2) {
    clearPendingSelection();
    return;
  }
  if (pendingSelectionSeg && pendingSelectionSeg.segmentId !== seg.segmentId) {
    return;
  }
  if (pendingSelectionSeg) {
    clearPendingSelection();
  }
  processSegmentSelection(seg);
}

function openBindModalForRange(
  seg: RtfSegmentDto,
  charStart: number,
  charEnd: number,
  selectedText: string
) {
  if (!props.fragment?.rtfMeta.editable || showRenderedPreview.value) return;
  if (!selectedText.trim()) return;

  window.getSelection()?.removeAllRanges();

  // If user is currently rebinding a stale/active exact binding, complete immediately!
  if (props.rebindTargetBindingId !== null) {
    emit('complete-rebind', {
      bindingId: props.rebindTargetBindingId,
      segmentId: seg.segmentId,
      charStart,
      charEnd,
    });
    return;
  }

  const headerCtx = cellHeaderContextMap.value.get(seg.segmentId);

  bindSelection.value = {
    segmentId: seg.segmentId,
    segmentKind: seg.kind,
    segmentLabel: seg.label,
    inferredHeader: headerCtx?.label ?? '',
    inferredDescription: headerCtx?.description ?? '',
    charStart,
    charEnd,
    sourceText: selectedText,
  };
  bindModalOpen.value = true;
}

function quickBindSegment(seg: RtfSegmentDto) {
  if (!props.fragment?.rtfMeta.editable || showRenderedPreview.value) return;
  const range = trimmedScalarRange(seg.text);
  if (!range) return;
  openBindModalForRange(seg, range.charStart, range.charEnd, range.selectedText);
}

function onTableCellDblClick(cell: TableCellDto, e: MouseEvent) {
  if (!props.fragment?.rtfMeta.editable || showRenderedPreview.value) return;
  const target = e.target as HTMLElement | null;
  if (target?.closest('mark') || target?.closest('button')) return;
  for (const segId of cell.segmentIds) {
    const seg = segmentMap.value.get(segId);
    if (seg && seg.text.trim()) {
      quickBindSegment(seg);
      return;
    }
  }
}

function onSegmentDblClick(seg: RtfSegmentDto, e: MouseEvent) {
  if (!props.fragment?.rtfMeta.editable || showRenderedPreview.value) return;
  const target = e.target as HTMLElement | null;
  if (target?.closest('mark') || target?.closest('button')) return;
  quickBindSegment(seg);
}

function processSegmentSelection(seg: RtfSegmentDto) {
  if (!props.fragment?.rtfMeta.editable || showRenderedPreview.value) return;
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) return;

  const container = segmentTextEls.get(seg.segmentId);
  if (!container) return;
  const rawRange = sel.getRangeAt(0);
  if (!rawRange.intersectsNode(container)) {
    return;
  }

  // Clamp selection cleanly to this segment's text node bounds so slight mouse overshoot outside the text still works
  const segRange = document.createRange();
  segRange.selectNodeContents(container);
  const clamped = rawRange.cloneRange();
  if (clamped.compareBoundaryPoints(Range.START_TO_START, segRange) < 0) {
    clamped.setStart(segRange.startContainer, segRange.startOffset);
  }
  if (clamped.compareBoundaryPoints(Range.END_TO_END, segRange) > 0) {
    clamped.setEnd(segRange.endContainer, segRange.endOffset);
  }
  if (clamped.collapsed) return;

  const charStart = computeScalarOffset(container, clamped.startContainer, clamped.startOffset);
  const charEnd = computeScalarOffset(container, clamped.endContainer, clamped.endOffset);
  const chars = Array.from(seg.text);
  if (charEnd <= charStart || charStart < 0 || charEnd > chars.length) return;

  const selectedText = chars.slice(charStart, charEnd).join('');
  if (!selectedText.trim()) return;

  openBindModalForRange(seg, charStart, charEnd, selectedText);
}

function handleBindModalSubmit(payload: {
  variableId: number | null;
  newVarKey: string;
  newVarLabel: string;
  newVarDefault: string;
  newVarCategory: string;
  newVarDescription: string;
  mode: BindingMode;
  sourceText: string;
  scope: BindingScope;
  segmentId: number;
  charStart: number;
  charEnd: number;
}) {
  emit('create-binding', payload);
  bindModalOpen.value = false;
}

function scrollToSegment(segmentId: number) {
  activeTab.value = 'binding';
  nextTick(() => {
    const el = segmentRowEls.get(segmentId) ?? segmentTextEls.get(segmentId);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  });
}

onBeforeUnmount(() => {
  clearPendingSelection();
});

defineExpose({ scrollToSegment, clearImageCaches });
</script>

<template>
  <main class="flex h-full min-w-0 flex-1 flex-col overflow-hidden bg-slate-50/70">
    <!-- Empty state when no node is selected -->
    <div
      v-if="!node"
      class="flex flex-1 flex-col items-center justify-center p-8 text-center text-slate-400"
    >
      <Layers class="mb-3 h-12 w-12 text-slate-300" />
      <p class="text-sm font-medium text-slate-600">请在左侧选择一个章节节点，或新建章节</p>
      <p class="mt-1 text-xs">支持无限层级子标题，每个节点均可直接粘贴老说明书 RTF 片段</p>
    </div>

    <template v-else>
      <!-- Node Header Bar -->
      <div class="border-b border-slate-200 bg-white px-4 py-3">
        <div class="flex flex-wrap items-start justify-between gap-2.5">
          <div class="min-w-[160px] flex-1">
            <div class="flex flex-wrap items-center gap-1.5">
              <span
                v-if="nodePlatform"
                class="inline-flex shrink-0 items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-semibold ring-1"
                :class="getPlatformTheme(nodePlatform.color).softSurface"
                :title="`所属平台文件夹：${nodePlatform.name}`"
              >
                <span class="h-1.5 w-1.5 rounded-full" :class="getPlatformTheme(nodePlatform.color).dot" />
                {{ nodePlatform.code || nodePlatform.name }}
              </span>
              <span
                v-if="node.kind === 'parallel'"
                class="inline-flex shrink-0 items-center gap-1 rounded-full bg-violet-100 px-2 py-0.5 text-[11px] font-medium text-violet-700 ring-1 ring-violet-200/80"
                title="同级备选并行子章节"
              >
                <GitBranch class="h-3 w-3 shrink-0" />
                并行子章节
              </span>
              <h1 class="min-w-0 truncate text-base font-semibold text-slate-900">{{ node.title }}</h1>
              <span
                v-if="node.conditionNote"
                class="max-w-full truncate rounded-full bg-indigo-50 px-2.5 py-0.5 text-[11px] font-medium text-indigo-700 ring-1 ring-indigo-200/70"
                :title="node.conditionNote"
              >
                {{ node.conditionNote }}
              </span>
            </div>
            <div class="mt-1.5 flex flex-wrap items-center gap-1.5">
              <span
                v-for="tag in node.tags"
                :key="tag"
                class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium ring-1"
                :class="tagBadgeStyle(tag, false)"
              >
                <Tag class="h-2.5 w-2.5 opacity-75" />
                {{ tag }}
              </span>
              <button
                type="button"
                class="inline-flex items-center gap-0.5 rounded border border-dashed border-slate-300 bg-white px-1.5 py-0.5 text-[11px] text-slate-500 hover:border-blue-400 hover:bg-blue-50 hover:text-blue-600"
                @click="emit('manage-tags', node.id)"
              >
                <Plus class="h-2.5 w-2.5" />
                {{ node.tags.length > 0 ? '标签' : '添加标签' }}
              </button>
              <div
                class="inline-flex items-center gap-0.5 rounded-md bg-slate-100 p-0.5 text-[11px]"
                title="预设该章节在导出 Word 时的分栏数"
              >
                <button
                  type="button"
                  class="rounded px-1.5 py-0.5 font-medium transition-colors"
                  :class="
                    nodeLayoutColumns === 1
                      ? 'bg-white text-slate-800 shadow-2xs'
                      : 'text-slate-500 hover:text-slate-800'
                  "
                  @click="setNodeLayoutColumns(1)"
                >
                  单栏
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 font-medium transition-colors"
                  :class="
                    nodeLayoutColumns === 2
                      ? 'bg-indigo-600 text-white shadow-2xs'
                      : 'text-slate-500 hover:text-slate-800'
                  "
                  @click="setNodeLayoutColumns(2)"
                >
                  <Columns2 class="h-2.5 w-2.5" />
                  两栏
                </button>
              </div>
            </div>
          </div>

          <div class="flex max-w-full flex-wrap items-center gap-2">
            <button
              type="button"
              class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md bg-blue-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-blue-700 disabled:opacity-50"
              :disabled="loading"
              @click="emit('capture-clipboard')"
            >
              <ClipboardPaste class="h-3.5 w-3.5 shrink-0" />
              {{ fragment ? '重新从 WPS 剪贴板覆盖入库' : '从 WPS 剪贴板粘贴入库' }}
            </button>
            <button
              v-if="fragment"
              type="button"
              class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-600 hover:bg-slate-50"
              title="直接复制未替换的原始 RTF 母体"
              @click="emit('copy-raw')"
            >
              <Copy class="h-3.5 w-3.5 shrink-0" />
              复制原稿
            </button>
            <button
              v-if="fragment"
              type="button"
              class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-500 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
              title="清空此节点的片段"
              @click="emit('delete-fragment')"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <!-- Multilingual Fragment Tabs & Reference Toggle -->
        <div
          v-if="(languages?.length ?? 0) > 0"
          class="mt-2.5 flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 pt-2"
        >
          <div class="flex flex-wrap items-center gap-1">
            <span class="mr-1 inline-flex items-center gap-1 text-[11px] font-medium text-slate-400">
              <Globe class="h-3 w-3" />
              语种
            </span>
            <button
              v-for="lang in languages"
              :key="lang.code"
              type="button"
              class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors"
              :class="
                lang.code === effectiveLang
                  ? 'border-blue-500 bg-blue-600 text-white shadow-2xs'
                  : nodeAvailableLangs.has(lang.code)
                    ? 'border-emerald-200 bg-emerald-50/70 text-emerald-800 hover:border-emerald-300 hover:bg-emerald-100/70'
                    : 'border-slate-200 bg-white text-slate-500 hover:border-slate-300 hover:text-slate-800'
              "
              :title="
                nodeAvailableLangs.has(lang.code)
                  ? `${lang.name}（已录入正文）`
                  : `${lang.name}（尚未录入，点击切换后可采集）`
              "
              @click="emit('select-lang', lang.code)"
            >
              <span>{{ lang.name }}</span>
              <Check v-if="nodeAvailableLangs.has(lang.code)" class="h-3 w-3 shrink-0" />
              <Plus v-else class="h-2.5 w-2.5 shrink-0 opacity-60" />
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-0.5 rounded-md border border-dashed border-slate-300 px-2 py-0.5 text-[11px] text-slate-500 hover:border-blue-400 hover:text-blue-700"
              title="新增或管理自定义语种"
              @click="emit('manage-languages')"
            >
              <Plus class="h-3 w-3" />
              管理
            </button>
          </div>

          <button
            v-if="canCompareDefaultLang"
            type="button"
            class="inline-flex shrink-0 items-center gap-1 rounded-md border px-2.5 py-0.5 text-[11px] font-medium transition-colors"
            :class="
              showLangRefPane
                ? 'border-amber-300 bg-amber-50 text-amber-800'
                : 'border-slate-200 bg-white text-slate-600 hover:border-amber-300 hover:text-amber-700'
            "
            :title="`展开${defaultLangName}原稿与已标变量，便于边对照边编辑${activeLangName}`"
            @click="showLangRefPane = !showLangRefPane"
          >
            <PanelTop class="h-3 w-3" />
            对照{{ defaultLangName }}原稿
            <ChevronUp v-if="showLangRefPane" class="h-3 w-3" />
            <ChevronDown v-else class="h-3 w-3" />
          </button>
        </div>

        <!-- RTF Meta & View Tabs -->
        <div
          class="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 pt-2.5"
        >
          <div class="flex max-w-full flex-wrap items-center gap-1 rounded-lg bg-slate-100 p-0.5 text-xs">
            <button
              type="button"
              class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
              :class="activeTab === 'binding' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
              @click="activeTab = 'binding'"
            >
              <FileCode2 class="h-3.5 w-3.5 shrink-0" />
              标变量视图 (RTF 权威)
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
              :class="activeTab === 'html' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
              @click="activeTab = 'html'"
            >
              <Eye class="h-3.5 w-3.5 shrink-0" />
              图文视觉预览
              <span
                v-if="nodeLayoutColumns === 2"
                class="rounded bg-indigo-100 px-1 py-0 text-[9px] font-semibold text-indigo-700"
              >
                两栏
              </span>
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
              :class="activeTab === 'images' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
              @click="activeTab = 'images'"
            >
              <ImageIcon class="h-3.5 w-3.5 shrink-0" />
              本章图片
              <span
                v-if="fragment && hasLoadedCurrentImages"
                class="rounded-full px-1.5 py-0.1 text-[10px] font-semibold"
                :class="
                  activeTab === 'images'
                    ? 'bg-blue-100 text-blue-700'
                    : 'bg-slate-200/90 text-slate-600'
                "
              >
                {{ currentChapterImages.length }}
              </span>
              <span
                v-else-if="fragment?.rtfMeta.hasPictures"
                class="h-1.5 w-1.5 rounded-full bg-blue-500"
                title="该章节包含内嵌图片"
              />
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
              :class="activeTab === 'parallel_images' ? 'bg-white text-violet-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
              @click="activeTab = 'parallel_images'"
            >
              <Images class="h-3.5 w-3.5 shrink-0" />
              本章并行图片
              <span
                v-if="parallelImageBadgeCount > 0"
                class="rounded-full px-1.5 py-0.1 text-[10px] font-semibold"
                :class="
                  activeTab === 'parallel_images'
                    ? 'bg-violet-100 text-violet-700'
                    : 'bg-slate-200/90 text-slate-600'
                "
              >
                {{ parallelImageBadgeCount }}
              </span>
            </button>
          </div>

          <div v-if="fragment" class="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
            <span class="rounded bg-slate-100 px-2 py-0.5 font-mono">
              RTF {{ (fragment.rtfBytesLen / 1024).toFixed(1) }} KB
            </span>
            <span
              v-if="fragment.rtfMeta.hasTables"
              class="inline-flex items-center gap-1 rounded bg-emerald-50 px-2 py-0.5 text-emerald-700"
            >
              <Table2 class="h-3 w-3" />
              {{ fragment.rtfMeta.hasFloatingTables ? '浮动表格' : '表格' }}
            </span>
            <span
              v-if="fragment.rtfMeta.hasGroupShapes || shapeSegments.length > 0"
              class="inline-flex items-center gap-1 rounded bg-indigo-50 px-2 py-0.5 text-indigo-700"
            >
              <ImageIcon class="h-3 w-3" />
              组合图标注 ({{ shapeSegments.length }})
            </span>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded px-2 py-0.5 font-medium transition-colors"
              :class="
                fragment.globalDecoupled
                  ? 'bg-orange-100 text-orange-800 ring-1 ring-orange-200 hover:bg-orange-200/80'
                  : 'bg-teal-50 text-teal-700 ring-1 ring-teal-200/70 hover:bg-teal-100'
              "
              :title="
                fragment.globalDecoupled
                  ? '当前片段已整体解耦全文变量，点击恢复与全文变量的联动'
                  : '当前片段参与全文内变量联动，点击可单独解耦本片段'
              "
              @click="emit('toggle-fragment-decoupled', !fragment.globalDecoupled)"
            >
              <Unlink v-if="fragment.globalDecoupled" class="h-3 w-3 shrink-0" />
              <Globe v-else class="h-3 w-3 shrink-0" />
              <template v-if="fragment.globalDecoupled">
                已解耦全文{{ fragment.globalPotentialCount > 0 ? `（屏蔽 ${fragment.globalPotentialCount} 处）` : '' }}
              </template>
              <template v-else>
                全文联动{{ fragment.globalAffectedCount > 0 ? `（${fragment.globalAffectedCount} 处）` : '' }}
              </template>
            </button>
            <span
              v-if="!fragment.rtfMeta.editable"
              class="inline-flex items-center gap-1 rounded bg-amber-100 px-2 py-0.5 font-medium text-amber-800"
            >
              <AlertTriangle class="h-3 w-3" />
              只读保护（仅原样复用）
            </span>
          </div>
        </div>
      </div>

      <!-- Collapsible Default-Language Reference Comparison Pane -->
      <FragmentLangReferencePane
        v-if="showLangRefPane && canCompareDefaultLang && referenceFragment"
        :default-lang-name="defaultLangName"
        :reference-fragment="referenceFragment"
        :lang-ref-mode="langRefMode"
        :reference-html-src-doc="referenceHtmlSrcDoc"
        @update:lang-ref-mode="langRefMode = $event"
        @close="showLangRefPane = false"
      />

      <!-- Rebind banner -->
      <div
        v-if="rebindTargetBindingId !== null"
        class="flex flex-wrap items-center justify-between gap-2 border-b border-amber-200 bg-amber-50 px-4 py-2 text-xs text-amber-900"
      >
        <span class="min-w-0 flex-1 font-medium">
          正在重新划选精准锚点位置：请在下方「标变量视图」中用鼠标划选目标文字以完成定位。
        </span>
        <button
          type="button"
          class="shrink-0 whitespace-nowrap rounded border border-amber-300 bg-white px-2.5 py-0.5 text-amber-800 hover:bg-amber-100"
          @click="emit('cancel-rebind')"
        >
          取消重绑
        </button>
      </div>

      <!-- Body Content -->
      <div
        class="flex-1 min-h-0"
        :class="activeTab === 'binding' && fragment ? 'flex flex-col overflow-hidden' : 'overflow-y-auto p-4'"
      >
        <!-- Tab 4: Chapter Parallel Reserve Images (available even before RTF capture) -->
        <div v-if="activeTab === 'parallel_images'" class="mx-auto max-w-5xl">
          <ParallelImageGallery
            :key="node.id"
            :node-id="node.id"
            :chapter-title="node.title"
            :images="currentParallelImages"
            :loading="loadingParallelImages"
            :active="editorActive && activeTab === 'parallel_images' && !bindModalOpen"
            :error="parallelImagesError"
            @images-added="handleParallelImagesAdded"
            @image-deleted="handleParallelImageDeleted"
            @save-note="handleSaveParallelImageNote"
            @reload-requested="ensureParallelImagesLoaded(true, $event)"
            @notify="emit('notify', $event)"
          />
        </div>

        <!-- Empty Fragment Prompt -->
        <div
          v-else-if="!fragment"
          class="mx-auto mt-10 max-w-lg rounded-2xl border-2 border-dashed border-slate-300 bg-white p-10 text-center"
        >
          <ClipboardPaste class="mx-auto mb-3 h-10 w-10 text-blue-500" />
          <h3 class="text-sm font-semibold text-slate-800">
            此章节尚未录入「{{ activeLangName }}」说明书片段
          </h3>
          <p class="mt-2 text-xs leading-relaxed text-slate-500">
            在 WPS 中选中{{ activeLangName }}说明书片段（含浮动表格、组合标注图片）按
            <kbd class="rounded border border-slate-200 bg-slate-100 px-1.5 py-0.5 font-mono text-slate-700">Ctrl+C</kbd>
            ，然后点击下方按钮即可原格式入库。
          </p>
          <div class="mt-5 flex flex-wrap items-center justify-center gap-2.5">
            <button
              type="button"
              class="inline-flex items-center gap-2 rounded-lg bg-blue-600 px-5 py-2.5 text-sm font-medium text-white shadow-sm hover:bg-blue-700 disabled:opacity-50"
              :disabled="loading"
              @click="emit('capture-clipboard')"
            >
              <ClipboardPaste class="h-4 w-4" />
              从 WPS 剪贴板粘贴「{{ activeLangName }}」入库
            </button>
            <button
              v-if="isNonDefaultLang && hasDefaultLangFragment"
              type="button"
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-4 py-2.5 text-xs font-medium text-slate-700 shadow-2xs hover:bg-slate-50 disabled:opacity-50"
              :disabled="loading"
              :title="`复制${defaultLangName}原稿的 RTF 与图片作为起点（适合纯图/通用参数表章节）`"
              @click="emit('copy-from-default-lang')"
            >
              <Copy class="h-3.5 w-3.5 text-slate-500" />
              复制「{{ defaultLangName }}」模板
            </button>
          </div>
        </div>

        <!-- Tab 1: Authoritative RTF Binding View (with pinned toolbar + optional reference split pane) -->
        <template v-else-if="activeTab === 'binding'">
          <!-- Sticky Mode & Controls Bar -->
          <div class="shrink-0 border-b border-slate-200 bg-white px-4 py-2">
            <div class="mx-auto flex max-w-5xl flex-wrap items-center justify-between gap-2 text-xs">
              <div class="flex flex-wrap items-center gap-2">
                <!-- Layout vs Flat mode switcher -->
                <div
                  v-if="hasLayoutTables"
                  class="inline-flex items-center rounded-md bg-slate-100 p-0.5 text-[11px]"
                >
                  <button
                    type="button"
                    class="inline-flex items-center gap-1 rounded px-2 py-0.5 font-medium transition-colors"
                    :class="
                      bindingViewMode === 'layout'
                        ? 'bg-white text-blue-700 shadow-xs'
                        : 'text-slate-600 hover:text-slate-900'
                    "
                    title="按 RTF 真实行列与合并单元格展示表格"
                    @click="bindingViewMode = 'layout'"
                  >
                    <Table2 class="h-3 w-3" />
                    表格排版
                  </button>
                  <button
                    type="button"
                    class="inline-flex items-center gap-1 rounded px-2 py-0.5 font-medium transition-colors"
                    :class="
                      bindingViewMode === 'flat'
                        ? 'bg-white text-blue-700 shadow-xs'
                        : 'text-slate-600 hover:text-slate-900'
                    "
                    title="按原始 RTF 分段列表展示"
                    @click="bindingViewMode = 'flat'"
                  >
                    <List class="h-3 w-3" />
                    原始分段
                  </button>
                </div>

                <span class="text-slate-500">
                  <strong class="text-slate-700">快捷标变量：</strong>
                  <template v-if="useLayoutView && hasLayoutTables">
                    <span class="font-medium text-blue-600">双击单元格</span>或点「整格」快选整格，拖选文字可绑局部
                  </template>
                  <template v-else>
                    直接在下方文字中<span class="font-medium text-blue-600">划选词或数字</span>即可绑定
                  </template>
                </span>
              </div>

              <div class="flex flex-wrap items-center gap-2">
                <!-- Collapsible Reference Split Toggle -->
                <button
                  v-if="hasReferenceContent"
                  type="button"
                  class="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors"
                  :class="
                    showReferencePane
                      ? 'border-indigo-300 bg-indigo-50 text-indigo-700'
                      : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'
                  "
                  title="在标变量视图顶部展开原图或图文预览对照，边看图边标变量"
                  @click="toggleReferencePane()"
                >
                  <PanelTop class="h-3.5 w-3.5 shrink-0" />
                  对照原图 / 预览
                  <ChevronUp v-if="showReferencePane" class="h-3 w-3" />
                  <ChevronDown v-else class="h-3 w-3" />
                </button>

                <label class="inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-md border border-slate-200 bg-slate-50/70 px-2.5 py-1 font-medium text-slate-700 hover:bg-slate-100/80">
                  <input v-model="showRenderedPreview" type="checkbox" class="rounded border-slate-300 text-blue-600" />
                  <Sparkles class="h-3.5 w-3.5 text-amber-500" />
                  预览替换效果
                </label>
              </div>
            </div>
          </div>

          <!-- Pinned Collapsible Visual / Image Reference Split Pane -->
          <FragmentReferenceStrip
            v-if="showReferencePane && hasReferenceContent"
            :has-reference-images="hasReferenceImages"
            :has-reference-html="hasReferenceHtml"
            :reference-mode="referenceMode"
            :reference-height="referenceHeight"
            :has-loaded-current-images="hasLoadedCurrentImages"
            :current-chapter-images="currentChapterImages"
            :loading-chapter-images="loadingChapterImages"
            :chapter-images-error="chapterImagesError"
            :has-preview-html="Boolean(fragment.previewHtml)"
            :safe-html-src-doc="safeHtmlSrcDoc"
            :reset-key="node?.id"
            @update:reference-mode="referenceMode = $event"
            @update:reference-height="referenceHeight = $event"
            @close="showReferencePane = false"
          />

          <!-- Scrollable Binding Canvas -->
          <div class="flex-1 overflow-y-auto p-4">
            <div class="mx-auto max-w-5xl space-y-4">
              <!-- Parse warnings -->
              <div
                v-if="fragment.rtfMeta.parseWarnings.length > 0"
                class="rounded-lg border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-900 space-y-1"
              >
                <div class="font-semibold">RTF 解析提示：</div>
                <div v-for="(w, idx) in fragment.rtfMeta.parseWarnings" :key="idx">• {{ w }}</div>
              </div>

              <!-- Grouped Image Callouts Section (ShapeText) -->
              <section v-if="shapeSegments.length > 0" class="rounded-xl border border-indigo-200 bg-white shadow-xs">
                <div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-b border-indigo-100 bg-indigo-50/70 px-4 py-2">
                  <div class="flex items-center gap-2 text-xs font-semibold text-indigo-900">
                    <ImageIcon class="h-4 w-4 shrink-0 text-indigo-600" />
                    组合图片 / 图形标注文本框（{{ shapeSegments.length }} 个）
                  </div>
                  <div class="flex items-center gap-2.5">
                    <button
                      v-if="!showReferencePane && hasReferenceImages"
                      type="button"
                      class="inline-flex items-center gap-1 rounded bg-white px-2 py-0.5 text-[11px] font-medium text-indigo-700 ring-1 ring-indigo-200 hover:bg-indigo-50"
                      @click="toggleReferencePane('images')"
                    >
                      <PanelTop class="h-3 w-3" />
                      展开原图对照
                    </button>
                    <span class="text-[11px] text-indigo-600">双击标注框或划选即可绑定（默认单处精准）</span>
                  </div>
                </div>
                <div class="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-2.5 p-3.5">
                  <div
                    v-for="seg in shapeSegments"
                    :key="seg.segmentId"
                    :ref="(el) => setSegmentRowEl(seg.segmentId, el)"
                    class="group/shape relative rounded-lg border p-2.5 transition-all"
                    :class="
                      activeBindingSegmentIds.has(seg.segmentId)
                        ? 'border-amber-400 bg-amber-50/70 ring-1 ring-amber-300'
                        : highlightedSegmentIds.has(seg.segmentId)
                          ? 'border-indigo-300 bg-indigo-50/40'
                          : 'border-slate-200 bg-slate-50/70 hover:border-indigo-300'
                    "
                    @mousedown="onSegmentMouseDown(seg, $event)"
                    @mouseup="onSegmentMouseUp(seg, $event)"
                    @dblclick="onSegmentDblClick(seg, $event)"
                  >
                    <div class="mb-1 flex items-center justify-between gap-1 text-[10px] font-medium text-slate-400 select-none">
                      <span>{{ seg.label }}</span>
                      <div class="flex items-center gap-1">
                        <span
                          v-if="showRenderedPreview && (previewMap.get(seg.segmentId)?.changedCount ?? 0) > 0"
                          class="rounded bg-emerald-100 px-1.5 py-0.2 text-emerald-700"
                        >
                          已替换
                        </span>
                        <button
                          v-else-if="fragment.rtfMeta.editable && !showRenderedPreview && seg.text.trim()"
                          type="button"
                          class="rounded bg-indigo-600/90 px-1.5 py-0.2 text-[10px] font-medium text-white opacity-0 transition-opacity hover:bg-indigo-700 group-hover/shape:opacity-100"
                          @mousedown.stop.prevent
                          @click.stop="quickBindSegment(seg)"
                        >
                          {{ rebindTargetBindingId !== null ? '选此框' : '整框' }}
                        </button>
                      </div>
                    </div>
                    <div
                      v-if="showRenderedPreview && previewMap.has(seg.segmentId)"
                      class="whitespace-pre-wrap break-words font-mono text-sm text-emerald-800"
                    >
                      {{ previewMap.get(seg.segmentId)!.renderedText }}
                    </div>
                    <div
                      v-else
                      :ref="(el) => setSegmentTextEl(seg.segmentId, el)"
                      class="whitespace-pre-wrap break-words font-mono text-sm text-slate-900 cursor-text"
                    ><template v-for="(run, rIdx) in buildRuns(seg)" :key="rIdx"><mark
                      v-if="run.highlight"
                      class="rounded px-0.5 cursor-pointer transition-all"
                      :class="
                        run.highlight.bindingId === activeBindingId
                          ? 'bg-amber-300 text-slate-950 ring-2 ring-amber-500 font-semibold'
                          : 'bg-indigo-100 text-indigo-900 ring-1 ring-indigo-300'
                      "
                      @click.stop="emit('select-binding', run.highlight.bindingId)"
                      @dblclick.stop
                    >{{ run.text }}</mark><span v-else>{{ run.text }}</span></template></div>
                  </div>
                </div>
              </section>

              <!-- Body & Table Content: Layout View (2D RTF Tables + Paragraphs) -->
              <template v-if="useLayoutView">
                <div
                  v-if="bodySegments.length === 0 && renderedLayoutBlocks.length === 0"
                  class="rounded-xl border border-slate-200 bg-white p-6 text-center text-xs text-slate-400 shadow-xs"
                >
                  该片段无正文/表格文本（可能仅含图片或组合图形）。
                </div>

                <template v-for="(item, blockIdx) in renderedLayoutBlocks" :key="blockIdx">
                  <!-- Paragraph Block -->
                  <section
                    v-if="item.kind === 'paragraph'"
                    :ref="(el) => setSegmentRowEl(item.segmentId, el)"
                    class="group/para relative rounded-xl border border-slate-200 bg-white px-4 py-3 shadow-xs transition-colors hover:border-slate-300"
                    :class="
                      activeBindingSegmentIds.has(item.segmentId)
                        ? 'border-amber-400 bg-amber-50/40 ring-1 ring-amber-300'
                        : ''
                    "
                    @mousedown="onSegmentMouseDown(item.segment, $event)"
                    @mouseup="onSegmentMouseUp(item.segment, $event)"
                  >
                    <div class="mb-1 flex items-center justify-between gap-2 select-none">
                      <span class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-500">
                        {{ item.segment.label }}
                      </span>
                      <button
                        v-if="fragment.rtfMeta.editable && !showRenderedPreview && item.segment.text.trim()"
                        type="button"
                        class="inline-flex items-center gap-0.5 rounded bg-blue-50 px-1.5 py-0.5 text-[10px] font-medium text-blue-700 opacity-0 ring-1 ring-blue-200/80 transition-opacity hover:bg-blue-100 group-hover/para:opacity-100"
                        @mousedown.stop.prevent
                        @click.stop="quickBindSegment(item.segment)"
                      >
                        <MousePointerClick class="h-2.5 w-2.5" />
                        {{ rebindTargetBindingId !== null ? '选整段' : '整段设为变量' }}
                      </button>
                    </div>

                    <div
                      v-if="showRenderedPreview && previewMap.has(item.segmentId)"
                      class="whitespace-pre-wrap break-words text-sm leading-relaxed"
                      :class="
                        (previewMap.get(item.segmentId)?.changedCount ?? 0) > 0
                          ? 'rounded bg-emerald-50/70 px-2 py-1 text-emerald-900'
                          : 'text-slate-700'
                      "
                    >
                      {{ previewMap.get(item.segmentId)!.renderedText }}
                    </div>
                    <div
                      v-else
                      :ref="(el) => setSegmentTextEl(item.segmentId, el)"
                      class="whitespace-pre-wrap break-words text-sm leading-relaxed text-slate-800 cursor-text"
                    ><template v-for="(run, rIdx) in buildRuns(item.segment)" :key="rIdx"><mark
                      v-if="run.highlight"
                      class="rounded px-0.5 cursor-pointer transition-all"
                      :class="
                        run.highlight.bindingId === activeBindingId
                          ? 'bg-amber-300 text-slate-950 ring-2 ring-amber-500 font-semibold'
                          : 'bg-blue-100 text-blue-900 ring-1 ring-blue-300'
                      "
                      @click.stop="emit('select-binding', run.highlight.bindingId)"
                      @dblclick.stop
                    >{{ run.text }}</mark><span v-else>{{ run.text }}</span></template></div>
                  </section>

                  <!-- 2D RTF Table Block -->
                  <section
                    v-else
                    class="overflow-hidden rounded-xl border border-slate-200 bg-white shadow-xs"
                  >
                    <div class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/90 px-3.5 py-2">
                      <div class="flex flex-wrap items-center gap-2 text-xs">
                        <span class="inline-flex items-center gap-1.5 font-semibold text-slate-800">
                          <Table2 class="h-3.5 w-3.5 text-teal-600" />
                          表格 #{{ item.tableIndex }}
                        </span>
                        <span
                          class="rounded bg-slate-200/70 px-1.5 py-0.5 text-[10px] font-medium text-slate-600"
                        >
                          {{ item.stats.rowCount }} 行 × {{ item.stats.colCount }} 列
                        </span>
                        <span
                          v-if="item.stats.nonEmptyCellCount > 0"
                          class="rounded px-1.5 py-0.5 text-[10px] font-medium"
                          :class="
                            item.stats.boundCellCount > 0
                              ? 'bg-blue-100/80 text-blue-700'
                              : 'bg-slate-100 text-slate-500'
                          "
                        >
                          已绑 {{ item.stats.boundCellCount }} / {{ item.stats.nonEmptyCellCount }} 格
                        </span>
                      </div>
                      <span class="text-[11px] text-slate-400">
                        双击单元格或悬停点「整格」快速绑定 · 拖选可绑局部文字
                      </span>
                    </div>

                    <div class="overflow-x-auto p-3">
                      <table class="w-full min-w-[460px] border-collapse text-sm">
                        <colgroup v-if="item.columnWidthsPct.length > 0">
                          <col
                            v-for="(w, colIdx) in item.columnWidthsPct"
                            :key="colIdx"
                            :style="{ width: formatColumnWidth(w) }"
                          />
                        </colgroup>
                        <tbody>
                          <tr v-for="(row, rowIdx) in item.rows" :key="rowIdx">
                            <td
                              v-for="(cell, cellIdx) in row.cells"
                              :key="`${rowIdx}-${cell.colIndex}-${cellIdx}`"
                              :colspan="cell.colSpan"
                              :rowspan="cell.rowSpan"
                              class="group/cell relative border border-slate-300/90 px-2.5 py-2 align-middle transition-colors"
                              :class="getTableCellStateClass(cell)"
                              @dblclick="onTableCellDblClick(cell, $event)"
                            >
                              <div
                                v-if="cell.segmentIds.length === 0"
                                class="min-h-[1.25rem] select-none text-center text-[11px] text-slate-300"
                                title="空单元格"
                              >
                                &nbsp;
                              </div>
                              <div v-else class="space-y-1">
                                <template v-for="(segId, sIdx) in cell.segmentIds" :key="segId">
                                  <div
                                    v-if="segmentMap.has(segId)"
                                    :ref="(el) => setSegmentRowEl(segId, el)"
                                    class="relative"
                                    :class="sIdx > 0 ? 'border-t border-dashed border-slate-200 pt-1' : ''"
                                    @mousedown="onSegmentMouseDown(segmentMap.get(segId)!, $event)"
                                    @mouseup="onSegmentMouseUp(segmentMap.get(segId)!, $event)"
                                  >
                                    <!-- Floating hover badge + one-click whole-cell quick bind -->
                                    <div
                                      v-if="fragment.rtfMeta.editable && !showRenderedPreview && segmentMap.get(segId)!.text.trim()"
                                      class="pointer-events-none absolute -top-2 -right-2 z-10 flex items-center gap-0.5 opacity-0 transition-opacity group-hover/cell:pointer-events-auto group-hover/cell:opacity-100"
                                    >
                                      <span class="rounded bg-slate-800/80 px-1 py-0.2 font-mono text-[9px] text-white shadow-xs select-none">
                                        {{ getSegmentNumberTag(segmentMap.get(segId)!) }}
                                      </span>
                                      <button
                                        type="button"
                                        class="rounded bg-blue-600 px-1.5 py-0.2 text-[10px] font-medium text-white shadow-xs hover:bg-blue-700"
                                        :title="`一键绑定整格「${segmentMap.get(segId)!.text.trim()}」`"
                                        @mousedown.stop.prevent
                                        @click.stop="quickBindSegment(segmentMap.get(segId)!)"
                                      >
                                        {{ rebindTargetBindingId !== null ? '选此格' : '+整格' }}
                                      </button>
                                    </div>

                                    <!-- Rendered preview text -->
                                    <div
                                      v-if="showRenderedPreview && previewMap.has(segId)"
                                      class="whitespace-pre-wrap break-words leading-snug"
                                      :class="
                                        (previewMap.get(segId)?.changedCount ?? 0) > 0
                                          ? 'rounded bg-emerald-100/80 px-1.5 py-0.5 font-medium text-emerald-900'
                                          : 'text-slate-700'
                                      "
                                    >
                                      {{ previewMap.get(segId)!.renderedText }}
                                    </div>

                                    <!-- Authoritative RTF text with highlights -->
                                    <div
                                      v-else
                                      :ref="(el) => setSegmentTextEl(segId, el)"
                                      class="whitespace-pre-wrap break-words leading-snug text-slate-800 cursor-text"
                                    ><template v-for="(run, rIdx) in buildRuns(segmentMap.get(segId)!)" :key="rIdx"><mark
                                      v-if="run.highlight"
                                      class="rounded px-0.5 cursor-pointer transition-all"
                                      :class="
                                        run.highlight.bindingId === activeBindingId
                                          ? 'bg-amber-300 text-slate-950 ring-2 ring-amber-500 font-semibold'
                                          : 'bg-blue-100 text-blue-900 ring-1 ring-blue-300'
                                      "
                                      @click.stop="emit('select-binding', run.highlight.bindingId)"
                                      @dblclick.stop
                                    >{{ run.text }}</mark><span v-else>{{ run.text }}</span></template></div>
                                  </div>
                                </template>
                              </div>
                            </td>
                          </tr>
                        </tbody>
                      </table>
                    </div>
                  </section>
                </template>
              </template>

              <!-- Fallback Flat Body & Table Segments Section -->
              <section v-else class="rounded-xl border border-slate-200 bg-white shadow-xs">
                <div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-b border-slate-100 bg-slate-50/80 px-4 py-2">
                  <span class="text-xs font-semibold text-slate-700">
                    正文与表格段落（{{ bodySegments.length }} 段）
                  </span>
                  <span class="text-[11px] text-slate-400">跨段落与跨单元格天然隔离，防误匹配</span>
                </div>
                <div v-if="bodySegments.length === 0" class="p-6 text-center text-xs text-slate-400">
                  该片段无正文/表格文本（可能仅含图片或组合图形）。
                </div>
                <div v-else class="divide-y divide-slate-100">
                  <div
                    v-for="seg in bodySegments"
                    :key="seg.segmentId"
                    :ref="(el) => setSegmentRowEl(seg.segmentId, el)"
                    class="group/flatrow flex items-start gap-3 px-4 py-2.5 transition-colors hover:bg-slate-50/70"
                    @mousedown="onSegmentMouseDown(seg, $event)"
                    @mouseup="onSegmentMouseUp(seg, $event)"
                    @dblclick="seg.kind === 'table_cell' ? onSegmentDblClick(seg, $event) : undefined"
                  >
                    <span
                      class="mt-0.5 min-w-[5.25rem] shrink-0 whitespace-nowrap select-none rounded px-1.5 py-0.5 text-center text-[10px] font-medium"
                      :class="
                        seg.kind === 'table_cell'
                          ? 'bg-teal-50 text-teal-700 ring-1 ring-teal-200/60'
                          : 'bg-slate-100 text-slate-500'
                      "
                    >
                      {{ seg.label }}
                    </span>

                    <div
                      v-if="showRenderedPreview && previewMap.has(seg.segmentId)"
                      class="min-w-0 flex-1 whitespace-pre-wrap break-words text-sm leading-relaxed"
                      :class="(previewMap.get(seg.segmentId)?.changedCount ?? 0) > 0 ? 'text-emerald-900 bg-emerald-50/50 rounded px-2 py-0.5' : 'text-slate-700'"
                    >
                      {{ previewMap.get(seg.segmentId)!.renderedText }}
                    </div>
                    <div
                      v-else
                      :ref="(el) => setSegmentTextEl(seg.segmentId, el)"
                      class="min-w-0 flex-1 whitespace-pre-wrap break-words text-sm leading-relaxed text-slate-800 cursor-text"
                    ><template v-for="(run, rIdx) in buildRuns(seg)" :key="rIdx"><mark
                      v-if="run.highlight"
                      class="rounded px-0.5 cursor-pointer transition-all"
                      :class="
                        run.highlight.bindingId === activeBindingId
                          ? 'bg-amber-300 text-slate-950 ring-2 ring-amber-500 font-semibold'
                          : 'bg-blue-100 text-blue-900 ring-1 ring-blue-300'
                      "
                      @click.stop="emit('select-binding', run.highlight.bindingId)"
                      @dblclick.stop
                    >{{ run.text }}</mark><span v-else>{{ run.text }}</span></template></div>

                    <button
                      v-if="fragment.rtfMeta.editable && !showRenderedPreview && seg.text.trim()"
                      type="button"
                      class="mt-0.5 shrink-0 rounded bg-blue-50 px-1.5 py-0.5 text-[10px] font-medium text-blue-700 opacity-0 ring-1 ring-blue-200/80 transition-opacity hover:bg-blue-100 group-hover/flatrow:opacity-100"
                      @mousedown.stop.prevent
                      @click.stop="quickBindSegment(seg)"
                    >
                      {{ seg.kind === 'table_cell' ? '整格' : '整段' }}
                    </button>
                  </div>
                </div>
              </section>
            </div>
          </div>
        </template>

        <!-- Tab 2: Sandboxed Offline HTML Visual Preview -->
        <FragmentVisualPreviewPane
          v-else-if="activeTab === 'html'"
          :page-layout-summary="pageLayoutSummary"
          :node-layout-columns="nodeLayoutColumns"
          :has-preview-html="Boolean(fragment.previewHtml)"
          :original-text="fragment.plainText"
          :safe-html-src-doc="safeHtmlSrcDoc"
          @update-columns="setNodeLayoutColumns"
        />

        <!-- Tab 3: Chapter Pictures Gallery (Way B) -->
        <div v-else class="mx-auto max-w-5xl">
          <FragmentImageGallery
            :images="currentChapterImages"
            :loading="loadingChapterImages"
            :error="chapterImagesError"
            :chapter-title="node.title"
          />
        </div>
      </div>
    </template>

    <!-- Bind Variable Modal (triggered on mouse highlight or whole-cell quick bind) -->
    <FragmentBindingModal
      :open="bindModalOpen"
      :selection="bindSelection"
      :variables="variables"
      @close="bindModalOpen = false"
      @submit="handleBindModalSubmit"
    />
  </main>
</template>
