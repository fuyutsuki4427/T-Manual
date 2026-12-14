<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue';
import {
  AlertTriangle,
  Check,
  ClipboardPaste,
  Copy,
  Eye,
  FileCode2,
  GitBranch,
  Image as ImageIcon,
  Layers,
  Plus,
  Sparkles,
  Table2,
  Tag,
  Trash2,
  X,
} from 'lucide-vue-next';
import { api, formatError } from '../services/tauri';
import { tagBadgeStyle } from '../utils/tags';
import FragmentImageGallery from './FragmentImageGallery.vue';
import type {
  BindingMode,
  BindingScope,
  FragmentDetail,
  FragmentImageDto,
  MatchHighlightDto,
  NodeSummary,
  RenderPreviewResult,
  RtfSegmentDto,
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
}>();

const emit = defineEmits<{
  (e: 'capture-clipboard'): void;
  (e: 'copy-raw'): void;
  (e: 'delete-fragment'): void;
  (e: 'create-binding', payload: {
    variableId: number | null;
    newVarKey: string;
    newVarLabel: string;
    newVarDefault: string;
    newVarCategory: string;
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
  (e: 'manage-tags', nodeId: number): void;
  (e: 'toggle-tag-filter', tag: string): void;
}>();

const activeTab = ref<'binding' | 'html' | 'images'>('binding');
const showRenderedPreview = ref(false);
const segmentRowEls = new Map<number, HTMLElement>();
const segmentTextEls = new Map<number, HTMLElement>();
let pendingSelectionSeg: RtfSegmentDto | null = null;

// Chapter images cache keyed by fragment contentHash (on-demand extraction)
const chapterImageCache = reactive<Record<string, FragmentImageDto[]>>({});
const loadingChapterImages = ref(false);
const chapterImagesError = ref<string | null>(null);
let imageLoadSeq = 0;

const currentChapterImages = computed<FragmentImageDto[]>(() => {
  const hash = props.fragment?.contentHash;
  if (!hash) return [];
  return chapterImageCache[hash] ?? [];
});

const hasLoadedCurrentImages = computed(() => {
  const hash = props.fragment?.contentHash;
  return Boolean(hash && hash in chapterImageCache);
});

async function ensureChapterImagesLoaded() {
  const nodeId = props.node?.id;
  const frag = props.fragment;
  if (nodeId === undefined || !frag) return;
  if (frag.contentHash in chapterImageCache) {
    chapterImagesError.value = null;
    return;
  }
  const seq = ++imageLoadSeq;
  loadingChapterImages.value = true;
  chapterImagesError.value = null;
  try {
    const imgs = await api.listFragmentImages(nodeId);
    if (seq !== imageLoadSeq) return;
    chapterImageCache[frag.contentHash] = imgs;
  } catch (err) {
    if (seq === imageLoadSeq) {
      chapterImagesError.value = formatError(err);
    }
  } finally {
    if (seq === imageLoadSeq) {
      loadingChapterImages.value = false;
    }
  }
}

watch([activeTab, () => props.fragment?.contentHash], ([tab]) => {
  if (tab === 'images') {
    void ensureChapterImagesLoaded();
  }
});

// Selection popover state
const bindModalOpen = ref(false);
const selInfo = reactive({
  segmentId: 0,
  segmentKind: 'body' as RtfSegmentDto['kind'],
  segmentLabel: '',
  charStart: 0,
  charEnd: 0,
  sourceText: '',
});

const bindForm = reactive({
  createNew: true,
  existingVariableId: null as number | null,
  newKey: '',
  newLabel: '',
  newDefault: '',
  newCategory: '通用',
  mode: 'global_text' as BindingMode,
  scope: 'all' as BindingScope,
});

watch(
  () => props.node?.id,
  () => {
    clearPendingSelection();
    activeTab.value = 'binding';
    showRenderedPreview.value = false;
    bindModalOpen.value = false;
  }
);

const bodySegments = computed(() =>
  (props.fragment?.segments ?? []).filter((s) => s.kind !== 'shape_text')
);
const shapeSegments = computed(() =>
  (props.fragment?.segments ?? []).filter((s) => s.kind === 'shape_text')
);

const previewMap = computed(() => {
  const m = new Map<number, { originalText: string; renderedText: string; changedCount: number }>();
  if (props.renderPreview) {
    for (const sp of props.renderPreview.segmentPreviews) {
      m.set(sp.segmentId, sp);
    }
  }
  return m;
});

// Sandboxed HTML document with strict CSP (no scripts, only inline styles + data: images)
const safeHtmlSrcDoc = computed(() => {
  if (!props.fragment?.previewHtml) return '';
  return `<!doctype html>
<html>
<head>
<meta charset="utf-8" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline';" />
<style>
  body { font-family: "Microsoft YaHei", SimSun, sans-serif; font-size: 13px; line-height: 1.5; color: #1e293b; padding: 16px; margin: 0; background: #fff; }
  table { border-collapse: collapse; max-width: 100%; }
  td, th { border: 1px solid #cbd5e1; padding: 4px 8px; }
  img { max-width: 100%; height: auto; }
</style>
</head>
<body>${props.fragment.previewHtml}</body>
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
  if (e.button !== 0 || !props.fragment?.rtfMeta.editable || showRenderedPreview.value) return;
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

function onSegmentMouseUp(seg: RtfSegmentDto) {
  if (pendingSelectionSeg && pendingSelectionSeg.segmentId !== seg.segmentId) {
    return;
  }
  if (pendingSelectionSeg) {
    clearPendingSelection();
  }
  processSegmentSelection(seg);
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

  sel.removeAllRanges();

  // If user is currently rebinding a stale exact binding, complete immediately!
  if (props.rebindTargetBindingId !== null) {
    emit('complete-rebind', {
      bindingId: props.rebindTargetBindingId,
      segmentId: seg.segmentId,
      charStart,
      charEnd,
    });
    return;
  }

  selInfo.segmentId = seg.segmentId;
  selInfo.segmentKind = seg.kind;
  selInfo.segmentLabel = seg.label;
  selInfo.charStart = charStart;
  selInfo.charEnd = charEnd;
  selInfo.sourceText = selectedText;

  // Smart default: exact_occurrence for grouped shape callouts or pure numbers / short labels
  const isNumericOrShort = /^\d+([.-]\d+)?$/.test(selectedText.trim()) || selectedText.trim().length <= 2;
  bindForm.mode = seg.kind === 'shape_text' || isNumericOrShort ? 'exact_occurrence' : 'global_text';
  bindForm.scope = seg.kind === 'shape_text' ? 'shape_only' : 'all';

  // Auto-match existing variable if same defaultValue or label
  const matchedVar = props.variables.find(
    (v) => v.defaultValue === selectedText || v.label === selectedText
  );
  if (matchedVar) {
    bindForm.createNew = false;
    bindForm.existingVariableId = matchedVar.id;
  } else {
    bindForm.createNew = true;
    bindForm.existingVariableId = props.variables[0]?.id ?? null;
    const baseKey = seg.kind === 'shape_text' ? `callout_${selectedText.trim()}` : `var_${Date.now().toString().slice(-4)}`;
    bindForm.newKey = baseKey.replace(/[^a-zA-Z0-9_\u4e00-\u9fa5-]/g, '_');
    bindForm.newLabel = seg.kind === 'shape_text' ? `标注 ${selectedText.trim()}` : selectedText.trim().slice(0, 16);
    bindForm.newDefault = selectedText;
    bindForm.newCategory = seg.kind === 'shape_text' ? '图片标注' : '机型参数';
  }

  bindModalOpen.value = true;
}

function submitBind() {
  if (!bindForm.createNew && !bindForm.existingVariableId) return;
  if (bindForm.createNew && (!bindForm.newKey.trim() || !bindForm.newLabel.trim())) return;

  emit('create-binding', {
    variableId: bindForm.createNew ? null : bindForm.existingVariableId,
    newVarKey: bindForm.newKey.trim(),
    newVarLabel: bindForm.newLabel.trim(),
    newVarDefault: bindForm.newDefault,
    newVarCategory: bindForm.newCategory.trim() || '通用',
    mode: bindForm.mode,
    sourceText: selInfo.sourceText,
    scope: bindForm.scope,
    segmentId: selInfo.segmentId,
    charStart: selInfo.charStart,
    charEnd: selInfo.charEnd,
  });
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

defineExpose({ scrollToSegment });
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
              <button
                v-for="tag in node.tags"
                :key="tag"
                type="button"
                class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] font-medium ring-1 transition-colors"
                :class="tagBadgeStyle(tag, false)"
                :title="`点击在左侧按标签「${tag}」筛选`"
                @click="emit('toggle-tag-filter', tag)"
              >
                <Tag class="h-2.5 w-2.5 opacity-75" />
                {{ tag }}
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-0.5 rounded border border-dashed border-slate-300 bg-white px-1.5 py-0.5 text-[11px] text-slate-500 hover:border-blue-400 hover:bg-blue-50 hover:text-blue-600"
                @click="emit('manage-tags', node.id)"
              >
                <Plus class="h-2.5 w-2.5" />
                {{ node.tags.length > 0 ? '标签' : '添加标签' }}
              </button>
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

        <!-- RTF Meta & View Tabs -->
        <div
          v-if="fragment"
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
                v-if="hasLoadedCurrentImages"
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
                v-else-if="fragment.rtfMeta.hasPictures"
                class="h-1.5 w-1.5 rounded-full bg-blue-500"
                title="该章节包含内嵌图片"
              />
            </button>
          </div>

          <div class="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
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

      <!-- Rebind banner -->
      <div
        v-if="rebindTargetBindingId !== null"
        class="flex flex-wrap items-center justify-between gap-2 border-b border-amber-200 bg-amber-50 px-4 py-2 text-xs text-amber-900"
      >
        <span class="min-w-0 flex-1 font-medium">
          正在重新定位失效绑定：请在下方「标变量视图」中用鼠标划选新的目标文字以完成重绑。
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
      <div class="flex-1 overflow-y-auto p-4">
        <!-- Empty Fragment Prompt -->
        <div
          v-if="!fragment"
          class="mx-auto mt-10 max-w-lg rounded-2xl border-2 border-dashed border-slate-300 bg-white p-10 text-center"
        >
          <ClipboardPaste class="mx-auto mb-3 h-10 w-10 text-blue-500" />
          <h3 class="text-sm font-semibold text-slate-800">此章节尚未录入说明书片段</h3>
          <p class="mt-2 text-xs leading-relaxed text-slate-500">
            在 WPS 中选中老说明书片段（含浮动表格、组合标注图片）按
            <kbd class="rounded border border-slate-200 bg-slate-100 px-1.5 py-0.5 font-mono text-slate-700">Ctrl+C</kbd>
            ，然后点击下方按钮即可原格式入库。
          </p>
          <button
            type="button"
            class="mt-5 inline-flex items-center gap-2 rounded-lg bg-blue-600 px-5 py-2.5 text-sm font-medium text-white shadow-sm hover:bg-blue-700 disabled:opacity-50"
            :disabled="loading"
            @click="emit('capture-clipboard')"
          >
            <ClipboardPaste class="h-4 w-4" />
            从 WPS 剪贴板粘贴入库
          </button>
        </div>

        <!-- Tab 1: Authoritative RTF Binding View -->
        <div v-else-if="activeTab === 'binding'" class="mx-auto max-w-4xl space-y-4">
          <!-- Mode toggle bar -->
          <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs">
            <span class="min-w-[200px] flex-1 text-slate-600">
              <strong class="text-slate-800">操作提示：</strong>
              直接在下方文字中<span class="font-medium text-blue-600">用鼠标划选任意词或数字</span>，即可绑定为变量（组合图标注默认锁定单处精准位置，防误伤正文）。
            </span>
            <label class="inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap font-medium text-slate-700">
              <input v-model="showRenderedPreview" type="checkbox" class="rounded border-slate-300 text-blue-600" />
              <Sparkles class="h-3.5 w-3.5 text-amber-500" />
              预览替换效果
            </label>
          </div>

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
              <span class="text-[11px] text-indigo-600">每个标注框独立隔离，默认单处精准替换</span>
            </div>
            <div class="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-2.5 p-3.5">
              <div
                v-for="seg in shapeSegments"
                :key="seg.segmentId"
                :ref="(el) => setSegmentRowEl(seg.segmentId, el)"
                class="rounded-lg border border-slate-200 bg-slate-50/70 p-2.5 transition-all hover:border-indigo-300"
                @mousedown="onSegmentMouseDown(seg, $event)"
                @mouseup="onSegmentMouseUp(seg)"
              >
                <div class="mb-1 flex items-center justify-between text-[10px] font-medium text-slate-400 select-none">
                  <span>{{ seg.label }}</span>
                  <span
                    v-if="showRenderedPreview && (previewMap.get(seg.segmentId)?.changedCount ?? 0) > 0"
                    class="rounded bg-emerald-100 px-1.5 py-0.2 text-emerald-700"
                  >
                    已替换
                  </span>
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
                >{{ run.text }}</mark><span v-else>{{ run.text }}</span></template></div>
              </div>
            </div>
          </section>

          <!-- Body & Table Segments Section -->
          <section class="rounded-xl border border-slate-200 bg-white shadow-xs">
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
                class="flex items-start gap-3 px-4 py-2.5 transition-colors hover:bg-slate-50/70"
                @mousedown="onSegmentMouseDown(seg, $event)"
                @mouseup="onSegmentMouseUp(seg)"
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
                >{{ run.text }}</mark><span v-else>{{ run.text }}</span></template></div>
              </div>
            </div>
          </section>
        </div>

        <!-- Tab 2: Sandboxed Offline HTML Visual Preview -->
        <div v-else-if="activeTab === 'html'" class="mx-auto flex h-full max-w-4xl flex-col gap-3">
          <div class="rounded-lg border border-blue-100 bg-blue-50/70 px-3.5 py-2 text-xs text-blue-800">
            此视图为离线图文预览（已剥离脚本与外链、在无权限沙箱内渲染，并自动从 RTF 原稿回填内嵌图片）；标记变量请切回「标变量视图」。
          </div>
          <div
            v-if="!fragment.previewHtml"
            class="flex flex-1 items-center justify-center rounded-xl border border-slate-200 bg-white p-10 text-xs text-slate-400"
          >
            此次从 WPS 复制的内容未包含 HTML 预览缓存（不影响原生 RTF 储存与高保真复制，可切至「本章图片」查看内嵌图片）。
          </div>
          <iframe
            v-else
            sandbox=""
            :srcdoc="safeHtmlSrcDoc"
            class="min-h-[520px] flex-1 w-full rounded-xl border border-slate-200 bg-white shadow-xs"
            title="离线图文视觉预览"
          />
        </div>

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

    <!-- Bind Variable Modal (triggered on mouse highlight) -->
    <div
      v-if="bindModalOpen"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
      @click.self="bindModalOpen = false"
    >
      <div class="w-full max-w-md rounded-xl bg-white p-5 shadow-xl ring-1 ring-slate-200">
        <div class="mb-3 flex items-center justify-between">
          <h3 class="text-base font-semibold text-slate-900">将选中内容设为变量</h3>
          <button type="button" class="text-slate-400 hover:text-slate-600" @click="bindModalOpen = false">
            <X class="h-4 w-4" />
          </button>
        </div>

        <div class="mb-4 rounded-lg bg-slate-50 p-3 text-xs ring-1 ring-slate-200/80">
          <div class="text-slate-500">来源位置：{{ selInfo.segmentLabel }}</div>
          <div class="mt-1 font-mono text-sm font-semibold text-blue-700 break-all">
            "{{ selInfo.sourceText }}"
          </div>
        </div>

        <form class="space-y-3.5 text-xs" @submit.prevent="submitBind">
          <!-- Mode -->
          <div>
            <label class="mb-1.5 block font-medium text-slate-700">替换模式</label>
            <div class="grid grid-cols-2 gap-2">
              <button
                type="button"
                class="rounded-lg border p-2 text-left transition-colors"
                :class="
                  bindForm.mode === 'exact_occurrence'
                    ? 'border-blue-500 bg-blue-50 text-blue-900'
                    : 'border-slate-200 text-slate-600 hover:bg-slate-50'
                "
                @click="bindForm.mode = 'exact_occurrence'"
              >
                <div class="font-semibold">单处精准锚点</div>
                <div class="mt-0.5 text-[10px] opacity-80">仅替换这一处，绝不误伤其他数字</div>
              </button>
              <button
                type="button"
                class="rounded-lg border p-2 text-left transition-colors"
                :class="
                  bindForm.mode === 'global_text'
                    ? 'border-blue-500 bg-blue-50 text-blue-900'
                    : 'border-slate-200 text-slate-600 hover:bg-slate-50'
                "
                @click="bindForm.mode = 'global_text'"
              >
                <div class="font-semibold">片段内同名替换</div>
                <div class="mt-0.5 text-[10px] opacity-80">适合型号/电压等重复出现的参数</div>
              </button>
            </div>
          </div>

          <!-- Scope (only for global_text) -->
          <div v-if="bindForm.mode === 'global_text'">
            <label class="mb-1 block font-medium text-slate-700">替换范围</label>
            <select
              v-model="bindForm.scope"
              class="w-full rounded-md border border-slate-300 px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
            >
              <option value="all">全部（正文 + 表格 + 组合图标注）</option>
              <option value="body_only">仅正文与表格（不碰组合图标注）</option>
              <option value="shape_only">仅组合图标注框</option>
            </select>
          </div>

          <!-- Variable selection or creation -->
          <div>
            <div class="mb-1.5 flex items-center gap-3">
              <label class="inline-flex cursor-pointer items-center gap-1.5 font-medium text-slate-700">
                <input v-model="bindForm.createNew" type="radio" :value="true" />
                新建变量
              </label>
              <label
                v-if="variables.length > 0"
                class="inline-flex cursor-pointer items-center gap-1.5 font-medium text-slate-700"
              >
                <input v-model="bindForm.createNew" type="radio" :value="false" />
                绑定已有变量 ({{ variables.length }})
              </label>
            </div>

            <div v-if="!bindForm.createNew" class="space-y-2">
              <select
                v-model="bindForm.existingVariableId"
                class="w-full rounded-md border border-slate-300 px-2.5 py-2 text-xs focus:border-blue-500 focus:outline-none"
              >
                <option v-for="v in variables" :key="v.id" :value="v.id">
                  [{{ v.category }}] {{ v.label }} ({{ v.key }}) — 默认: {{ v.defaultValue }}
                </option>
              </select>
            </div>

            <div v-else class="grid grid-cols-2 gap-2.5 rounded-lg border border-slate-200 bg-slate-50/70 p-3">
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">变量显示名 *</label>
                <input
                  v-model="bindForm.newLabel"
                  type="text"
                  required
                  placeholder="例如：额定电压"
                  class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">变量标识 Key *</label>
                <input
                  v-model="bindForm.newKey"
                  type="text"
                  required
                  placeholder="例如：rated_voltage"
                  class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 font-mono text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">默认值</label>
                <input
                  v-model="bindForm.newDefault"
                  type="text"
                  class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">分组</label>
                <input
                  v-model="bindForm.newCategory"
                  type="text"
                  placeholder="机型参数 / 图片标注"
                  class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
            </div>
          </div>

          <div class="flex justify-end gap-2 pt-2">
            <button
              type="button"
              class="rounded-md border border-slate-200 px-3.5 py-1.5 text-xs text-slate-600 hover:bg-slate-50"
              @click="bindModalOpen = false"
            >
              取消
            </button>
            <button
              type="submit"
              class="inline-flex items-center gap-1 rounded-md bg-blue-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
            >
              <Check class="h-3.5 w-3.5" />
              确认绑定
            </button>
          </div>
        </form>
      </div>
    </div>
  </main>
</template>
