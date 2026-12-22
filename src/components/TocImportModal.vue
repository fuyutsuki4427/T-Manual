<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronRight,
  ClipboardPaste,
  GitBranch,
  IndentDecrease,
  IndentIncrease,
  ListTree,
  Loader2,
  RotateCcw,
  Sparkles,
  Tag,
  Trash2,
  Undo2,
  X,
} from 'lucide-vue-next';
import { tocImportApi } from '../services/tauri';
import type {
  BatchCreateNodesResult,
  NodeKind,
  NodeSummary,
  PlatformDto,
  TocSkippedLineDto,
  WorkspaceTarget,
} from '../types/api';
import { parseTagInput } from '../utils/tags';

interface DraftTocItem {
  uid: string;
  title: string;
  depth: number;
  kind: NodeKind;
  pageNumber: string | null;
  inferredBy: string;
}

const props = defineProps<{
  open: boolean;
  target: WorkspaceTarget;
  existingNodes: NodeSummary[];
  selectedNodeId: number | null;
  platforms?: PlatformDto[];
  initialPlatformId?: number | null;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'imported', result: BatchCreateNodesResult): void;
  (e: 'notify', payload: { text: string; kind: 'success' | 'error' | 'info' }): void;
}>();

const rawText = ref('');
const keepNumbering = ref(true);
const cleanArtifacts = ref(true);
const inferHierarchy = ref(true);
const targetPlatformId = ref<number | null>(null);
const targetParentId = ref<number | null>(null);
const batchTagInput = ref('');

const defaultPlatformId = computed(
  () => props.platforms?.find((p) => p.isDefault)?.id ?? props.platforms?.[0]?.id ?? null,
);

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) return;
    const validInitial =
      props.initialPlatformId != null &&
      (props.platforms?.some((p) => p.id === props.initialPlatformId) ?? false)
        ? props.initialPlatformId
        : null;
    const preferred =
      validInitial ??
      props.existingNodes.find((n) => n.id === props.selectedNodeId)?.platformId ??
      defaultPlatformId.value;
    targetPlatformId.value = preferred;
    targetParentId.value = null;
  },
  { immediate: true },
);

watch(targetPlatformId, () => {
  if (targetParentId.value !== null) {
    const parent = props.existingNodes.find((n) => n.id === targetParentId.value);
    if (!parent || (targetPlatformId.value !== null && parent.platformId !== targetPlatformId.value)) {
      targetParentId.value = null;
    }
  }
});

const draftItems = ref<DraftTocItem[]>([]);
const skipped = ref<TocSkippedLineDto[]>([]);
const parseWarnings = ref<string[]>([]);
const showSkipped = ref(false);
const parsing = ref(false);
const readingClipboard = ref(false);
const committing = ref(false);

const textareaRef = ref<HTMLTextAreaElement | null>(null);
let parseTimer: number | null = null;
let parseSeq = 0;
let uidCounter = 0;

function nextUid(): string {
  uidCounter += 1;
  return `toc-${uidCounter}`;
}

const nonBlankSkipped = computed(() => skipped.value.filter((s) => s.reason !== '空行'));

const validItems = computed(() => draftItems.value.filter((item) => item.title.trim().length > 0));

const maxDepth = computed(() =>
  draftItems.value.reduce((acc, item) => Math.max(acc, item.depth), 0),
);

const parentOptions = computed(() => {
  const byParent = new Map<number | null, NodeSummary[]>();
  const scopedNodes =
    targetPlatformId.value !== null
      ? props.existingNodes.filter((n) => n.platformId === targetPlatformId.value)
      : props.existingNodes;
  for (const node of scopedNodes) {
    const list = byParent.get(node.parentId) ?? [];
    list.push(node);
    byParent.set(node.parentId, list);
  }
  for (const list of byParent.values()) {
    list.sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  }
  const result: Array<{ id: number; label: string }> = [];
  function walk(parentId: number | null, depth: number) {
    for (const node of byParent.get(parentId) ?? []) {
      const prefix = depth > 0 ? `${'　'.repeat(depth)}└ ` : '';
      const suffix = node.id === props.selectedNodeId ? '（当前选中）' : '';
      result.push({ id: node.id, label: `${prefix}${node.title}${suffix}` });
      walk(node.id, depth + 1);
    }
  }
  walk(null, 0);
  return result;
});

// Determine whether each row has a non-root resolved parent (so parallel kind is valid)
const rowHasParent = computed(() => {
  const stack: number[] = [];
  return draftItems.value.map((item) => {
    const d = Math.max(0, Math.min(5, item.depth));
    while (stack.length > 0 && stack[stack.length - 1] >= d) {
      stack.pop();
    }
    const hasParent = stack.length > 0 || targetParentId.value !== null;
    stack.push(d);
    return hasParent;
  });
});

function formatErr(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object' && 'message' in err) {
    return String((err as { message: unknown }).message);
  }
  return String(err);
}

async function runParse() {
  const seq = ++parseSeq;
  const text = rawText.value;
  if (!text.trim()) {
    draftItems.value = [];
    skipped.value = [];
    parseWarnings.value = [];
    parsing.value = false;
    return;
  }
  parsing.value = true;
  try {
    const res = await tocImportApi.parseOutline(text, {
      stripNumbering: !keepNumbering.value,
      cleanArtifacts: cleanArtifacts.value,
      inferHierarchy: inferHierarchy.value,
    });
    if (seq !== parseSeq) return;
    draftItems.value = res.items.map((item) => ({
      uid: nextUid(),
      title: item.title,
      depth: Math.max(0, Math.min(5, item.depth)),
      kind: 'normal',
      pageNumber: item.pageNumber,
      inferredBy: item.inferredBy,
    }));
    skipped.value = res.skipped;
    parseWarnings.value = res.warnings;
  } catch (err) {
    if (seq !== parseSeq) return;
    emit('notify', { text: `目录解析失败：${formatErr(err)}`, kind: 'error' });
  } finally {
    if (seq === parseSeq) parsing.value = false;
  }
}

function scheduleParse(immediate = false) {
  if (parseTimer !== null) {
    window.clearTimeout(parseTimer);
    parseTimer = null;
  }
  if (immediate) {
    void runParse();
    return;
  }
  parseTimer = window.setTimeout(() => {
    parseTimer = null;
    void runParse();
  }, 160);
}

watch(rawText, () => scheduleParse(false));
watch([keepNumbering, cleanArtifacts, inferHierarchy], () => scheduleParse(true));
watch(targetParentId, () => {
  nextTick(() => {
    draftItems.value.forEach((item, idx) => {
      if (!rowHasParent.value[idx] && item.kind === 'parallel') {
        item.kind = 'normal';
      }
    });
  });
});

watch(
  () => props.open,
  async (isOpen) => {
    if (isOpen) {
      showSkipped.value = false;
      await nextTick();
      textareaRef.value?.focus();
    }
  },
);

async function handleReadClipboard() {
  readingClipboard.value = true;
  try {
    const text = await tocImportApi.readClipboardText();
    rawText.value = text;
    scheduleParse(true);
  } catch (err) {
    emit('notify', { text: formatErr(err), kind: 'error' });
  } finally {
    readingClipboard.value = false;
  }
}

function clearAll() {
  rawText.value = '';
  draftItems.value = [];
  skipped.value = [];
  parseWarnings.value = [];
  showSkipped.value = false;
  textareaRef.value?.focus();
}

function adjustDepth(index: number, delta: number) {
  const item = draftItems.value[index];
  if (!item) return;
  const next = Math.max(0, Math.min(5, item.depth + delta));
  item.depth = next;
  nextTick(() => {
    if (!rowHasParent.value[index] && item.kind === 'parallel') {
      item.kind = 'normal';
    }
  });
}

function moveItem(index: number, delta: number) {
  const target = index + delta;
  if (target < 0 || target >= draftItems.value.length) return;
  const [moved] = draftItems.value.splice(index, 1);
  draftItems.value.splice(target, 0, moved);
}

function toggleKind(index: number) {
  const item = draftItems.value[index];
  if (!item) return;
  if (item.kind === 'normal' && !rowHasParent.value[index]) {
    emit('notify', { text: '根目录下的章节不能设为并行章节，请先缩进或选择导入父章节', kind: 'info' });
    return;
  }
  item.kind = item.kind === 'parallel' ? 'normal' : 'parallel';
}

function removeItem(index: number) {
  draftItems.value.splice(index, 1);
}

function flattenAll() {
  for (const item of draftItems.value) {
    item.depth = 0;
    if (targetParentId.value === null) item.kind = 'normal';
  }
}

function restoreSkippedLine(line: TocSkippedLineDto) {
  const trimmed = line.rawLine.trim();
  if (!trimmed) return;
  draftItems.value.push({
    uid: nextUid(),
    title: trimmed,
    depth: 0,
    kind: 'normal',
    pageNumber: null,
    inferredBy: 'flat',
  });
  skipped.value = skipped.value.filter((s) => s.lineNumber !== line.lineNumber);
}

function onRowKeydown(e: KeyboardEvent, index: number) {
  if (e.key === 'Tab') {
    e.preventDefault();
    adjustDepth(index, e.shiftKey ? -1 : 1);
  } else if (e.altKey && e.key === 'ArrowUp') {
    e.preventDefault();
    moveItem(index, -1);
  } else if (e.altKey && e.key === 'ArrowDown') {
    e.preventDefault();
    moveItem(index, 1);
  }
}

async function handleCommit() {
  const items = validItems.value;
  if (items.length === 0 || committing.value) return;
  committing.value = true;
  try {
    const sharedTags = parseTagInput(batchTagInput.value);
    const result = await tocImportApi.batchCreateNodes(props.target, {
      parentId: targetParentId.value,
      platformId: targetParentId.value === null ? targetPlatformId.value : undefined,
      items: items.map((item) => ({
        title: item.title.trim(),
        depth: item.depth,
        kind: item.kind,
        tags: sharedTags.length > 0 ? sharedTags : undefined,
      })),
    });
    emit('imported', result);
    rawText.value = '';
    draftItems.value = [];
    skipped.value = [];
    parseWarnings.value = [];
    batchTagInput.value = '';
    emit('close');
  } catch (err) {
    emit('notify', { text: `批量生成章节失败：${formatErr(err)}`, kind: 'error' });
  } finally {
    committing.value = false;
  }
}

function onWindowKeydown(e: KeyboardEvent) {
  if (props.open && e.key === 'Escape' && !committing.value) {
    emit('close');
  }
}

window.addEventListener('keydown', onWindowKeydown);
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onWindowKeydown);
  if (parseTimer !== null) window.clearTimeout(parseTimer);
});
</script>

<template>
  <Teleport to="body">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4 backdrop-blur-[1px]"
      @mousedown.self="!committing && emit('close')"
    >
      <div class="flex h-[84vh] w-full max-w-6xl flex-col overflow-hidden rounded-xl border border-slate-200 bg-white shadow-2xl">
        <!-- Header -->
        <div class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
          <div class="flex items-center gap-2.5">
            <div class="flex h-8 w-8 items-center justify-center rounded-lg bg-blue-50 text-blue-600">
              <ListTree class="h-4 w-4" />
            </div>
            <div>
              <h3 class="text-sm font-semibold text-slate-900">从目录自动生成章节树</h3>
              <p class="text-[11px] text-slate-500">
                支持从 WPS / Word / PDF / Markdown 复制目录，自动清理点线与页码并识别层级
              </p>
            </div>
          </div>
          <button
            type="button"
            class="rounded-md p-1.5 text-slate-400 transition-colors hover:bg-slate-100 hover:text-slate-600"
            :disabled="committing"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <!-- Main 2-Column Body -->
        <div class="grid min-h-0 flex-1 grid-cols-1 divide-y divide-slate-200 lg:grid-cols-12 lg:divide-x lg:divide-y-0">
          <!-- Left: Raw TOC Paste & Options -->
          <div class="flex min-h-0 flex-col bg-slate-50/60 p-4 lg:col-span-5">
            <div class="mb-2 flex items-center justify-between gap-2">
              <span class="text-xs font-semibold text-slate-700">1. 粘贴目录内容</span>
              <div class="flex items-center gap-1.5">
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded-md border border-blue-200 bg-blue-50 px-2.5 py-1 text-xs font-medium text-blue-700 transition-colors hover:bg-blue-100 disabled:opacity-50"
                  :disabled="readingClipboard"
                  @click="handleReadClipboard"
                >
                  <Loader2 v-if="readingClipboard" class="h-3.5 w-3.5 animate-spin" />
                  <ClipboardPaste v-else class="h-3.5 w-3.5" />
                  读取剪贴板
                </button>
                <button
                  v-if="rawText"
                  type="button"
                  class="rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-600 hover:bg-slate-100"
                  @click="clearAll"
                >
                  清空
                </button>
              </div>
            </div>

            <textarea
              ref="textareaRef"
              v-model="rawText"
              spellcheck="false"
              placeholder="直接在此 Ctrl+V 粘贴目录文本，或点击右上角「读取剪贴板」&#10;&#10;示例：&#10;八、动力输出 PTO .............................................. 49&#10;8.1 PTO 的操作 ................................................ 49&#10;8.1.1 PTO 操纵杆 .............................................. 49&#10;13.3 每 50 小时 ............................................... 72"
              class="min-h-0 flex-1 resize-none rounded-lg border border-slate-300 bg-white p-3 font-mono text-xs leading-relaxed text-slate-800 placeholder:text-slate-400 focus:border-blue-500 focus:outline-none focus:ring-2 focus:ring-blue-500/15"
            />

            <!-- Options Bar -->
            <div class="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs text-slate-700">
              <label class="inline-flex cursor-pointer items-center gap-1.5 select-none">
                <input
                  v-model="keepNumbering"
                  type="checkbox"
                  class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
                />
                <span>保留章节编号</span>
              </label>
              <label class="inline-flex cursor-pointer items-center gap-1.5 select-none">
                <input
                  v-model="cleanArtifacts"
                  type="checkbox"
                  class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
                />
                <span>清理点线与页码</span>
              </label>
              <label class="inline-flex cursor-pointer items-center gap-1.5 select-none">
                <input
                  v-model="inferHierarchy"
                  type="checkbox"
                  class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
                />
                <span>自动识别层级</span>
              </label>
            </div>

            <!-- Collapsible Skipped Lines Summary -->
            <div
              v-if="nonBlankSkipped.length > 0"
              class="mt-2.5 overflow-hidden rounded-lg border border-amber-200/80 bg-amber-50/70"
            >
              <button
                type="button"
                class="flex w-full items-center justify-between px-3 py-1.5 text-left text-[11px] font-medium text-amber-800 hover:bg-amber-100/50"
                @click="showSkipped = !showSkipped"
              >
                <span class="inline-flex items-center gap-1.5">
                  <Sparkles class="h-3.5 w-3.5 text-amber-600" />
                  已自动过滤 {{ nonBlankSkipped.length }} 行无用数据（目录头/点线/页码/页眉）
                </span>
                <ChevronDown v-if="showSkipped" class="h-3.5 w-3.5" />
                <ChevronRight v-else class="h-3.5 w-3.5" />
              </button>
              <div
                v-if="showSkipped"
                class="max-h-32 divide-y divide-amber-200/60 overflow-y-auto border-t border-amber-200/70 bg-white/80 px-2.5 py-1 text-[11px]"
              >
                <div
                  v-for="line in nonBlankSkipped"
                  :key="line.lineNumber"
                  class="flex items-center justify-between gap-2 py-1"
                >
                  <div class="min-w-0 flex-1 truncate text-slate-600" :title="line.rawLine">
                    <span class="mr-1.5 rounded bg-amber-100 px-1 py-0.5 text-[10px] text-amber-800">{{ line.reason }}</span>
                    <span>{{ line.rawLine }}</span>
                  </div>
                  <button
                    type="button"
                    class="inline-flex shrink-0 items-center gap-0.5 rounded px-1.5 py-0.5 text-[10px] font-medium text-blue-600 hover:bg-blue-50"
                    title="如误过滤，点击恢复到右侧章节列表"
                    @click="restoreSkippedLine(line)"
                  >
                    <Undo2 class="h-3 w-3" />
                    恢复
                  </button>
                </div>
              </div>
            </div>
          </div>

          <!-- Right: Live Editable Tree Preview -->
          <div class="flex min-h-0 flex-col bg-white p-4 lg:col-span-7">
            <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <span class="text-xs font-semibold text-slate-700">2. 预览与微调章节树</span>
                <span
                  v-if="draftItems.length > 0"
                  class="rounded-full bg-blue-50 px-2 py-0.5 text-[11px] font-medium text-blue-700"
                >
                  共 {{ validItems.length }} 章 · {{ maxDepth + 1 }} 级
                </span>
                <Loader2 v-if="parsing" class="h-3.5 w-3.5 animate-spin text-blue-500" />
              </div>
              <div v-if="draftItems.length > 0" class="flex items-center gap-1.5">
                <button
                  type="button"
                  class="rounded border border-slate-200 px-2 py-1 text-[11px] text-slate-600 hover:bg-slate-50"
                  title="将所有条目拉平为同级章节"
                  @click="flattenAll"
                >
                  全部拉平
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded border border-slate-200 px-2 py-1 text-[11px] text-slate-600 hover:bg-slate-50"
                  title="按左侧目录重新解析"
                  @click="scheduleParse(true)"
                >
                  <RotateCcw class="h-3 w-3" />
                  重新识别
                </button>
              </div>
            </div>

            <div
              v-if="parseWarnings.length > 0"
              class="mb-2 flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-[11px] text-amber-800"
            >
              <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" />
              <div class="space-y-0.5">
                <div v-for="(w, idx) in parseWarnings" :key="idx">{{ w }}</div>
              </div>
            </div>

            <!-- Preview List -->
            <div class="min-h-0 flex-1 overflow-y-auto rounded-lg border border-slate-200 bg-slate-50/40 p-2">
              <div
                v-if="draftItems.length === 0"
                class="flex h-full flex-col items-center justify-center gap-2 text-center text-slate-400"
              >
                <ListTree class="h-9 w-9 text-slate-300" />
                <p class="text-xs font-medium text-slate-500">在左侧粘贴目录后，这里会实时生成可微调的章节树</p>
                <p class="text-[11px] text-slate-400">
                  编辑标题时可用 <kbd class="rounded border border-slate-300 bg-white px-1 py-0.5 font-mono text-[10px]">Tab</kbd> /
                  <kbd class="rounded border border-slate-300 bg-white px-1 py-0.5 font-mono text-[10px]">Shift+Tab</kbd> 调整层级
                </p>
              </div>

              <div v-else class="space-y-1">
                <div
                  v-for="(item, index) in draftItems"
                  :key="item.uid"
                  class="group flex items-center gap-1.5 rounded-md border border-transparent bg-white px-2 py-1 shadow-2xs transition-colors hover:border-blue-200"
                  :style="{ marginLeft: `${item.depth * 20}px` }"
                >
                  <span
                    class="w-7 shrink-0 rounded px-1 py-0.5 text-center font-mono text-[10px] font-semibold"
                    :class="
                      item.depth === 0
                        ? 'bg-blue-100 text-blue-700'
                        : item.depth === 1
                          ? 'bg-emerald-100 text-emerald-700'
                          : item.depth === 2
                            ? 'bg-violet-100 text-violet-700'
                            : 'bg-slate-100 text-slate-600'
                    "
                  >
                    L{{ item.depth + 1 }}
                  </span>

                  <input
                    v-model="item.title"
                    type="text"
                    class="min-w-0 flex-1 rounded border border-transparent bg-transparent px-1.5 py-0.5 text-xs text-slate-800 focus:border-blue-400 focus:bg-blue-50/30 focus:outline-none"
                    :class="!item.title.trim() ? 'border-rose-300 bg-rose-50/40' : ''"
                    placeholder="章节名称不能为空"
                    @keydown="onRowKeydown($event, index)"
                  />

                  <span
                    v-if="item.pageNumber"
                    class="hidden shrink-0 rounded bg-slate-100 px-1.5 py-0.5 font-mono text-[10px] text-slate-400 sm:inline"
                    :title="`已清理页码：${item.pageNumber}`"
                  >
                    p.{{ item.pageNumber }}
                  </span>

                  <button
                    type="button"
                    class="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium transition-colors"
                    :class="
                      item.kind === 'parallel'
                        ? 'bg-amber-100 text-amber-800 hover:bg-amber-200'
                        : rowHasParent[index]
                          ? 'text-slate-400 opacity-0 hover:bg-slate-100 hover:text-slate-700 group-hover:opacity-100'
                          : 'hidden'
                    "
                    :title="item.kind === 'parallel' ? '当前为并行章节，点击切换为常规章节' : '切换为并行章节（多配置选配分支）'"
                    @click="toggleKind(index)"
                  >
                    <span class="inline-flex items-center gap-0.5">
                      <GitBranch class="h-3 w-3" />
                      {{ item.kind === 'parallel' ? '并行' : '常规' }}
                    </span>
                  </button>

                  <div class="flex shrink-0 items-center gap-0.5 opacity-60 transition-opacity group-hover:opacity-100">
                    <button
                      type="button"
                      class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800 disabled:opacity-30"
                      title="升级（Shift+Tab）"
                      :disabled="item.depth <= 0"
                      @click="adjustDepth(index, -1)"
                    >
                      <IndentDecrease class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800 disabled:opacity-30"
                      title="降级为子章节（Tab）"
                      :disabled="item.depth >= 5"
                      @click="adjustDepth(index, 1)"
                    >
                      <IndentIncrease class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800 disabled:opacity-30"
                      title="上移（Alt+↑）"
                      :disabled="index === 0"
                      @click="moveItem(index, -1)"
                    >
                      <ArrowUp class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800 disabled:opacity-30"
                      title="下移（Alt+↓）"
                      :disabled="index === draftItems.length - 1"
                      @click="moveItem(index, 1)"
                    >
                      <ArrowDown class="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      class="rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                      title="删除此行"
                      @click="removeItem(index)"
                    >
                      <Trash2 class="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            </div>

            <!-- Keyboard Tip + Optional Shared Tags -->
            <div class="mt-2.5 flex flex-wrap items-center justify-between gap-2 text-[11px] text-slate-500">
              <div class="flex min-w-[200px] flex-1 items-center gap-1.5">
                <Tag class="h-3.5 w-3.5 shrink-0 text-slate-400" />
                <input
                  v-model="batchTagInput"
                  type="text"
                  placeholder="可选：为本次生成的章节统一添加标签（逗号分隔，如 TE系列, 欧标）"
                  class="w-full rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs text-slate-700 placeholder:text-slate-400 focus:border-blue-500 focus:bg-white focus:outline-none"
                />
              </div>
              <span class="hidden text-[11px] text-slate-400 xl:inline">
                快捷键：Tab / Shift+Tab 调层级 · Alt+↑↓ 排序
              </span>
            </div>
          </div>
        </div>

        <!-- Footer -->
        <div class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-200 bg-slate-50 px-5 py-3">
          <div class="flex flex-wrap items-center gap-2 text-xs">
            <template v-if="(platforms?.length ?? 0) > 0">
              <label class="shrink-0 font-medium text-slate-600">目标平台：</label>
              <select
                v-model="targetPlatformId"
                class="max-w-[170px] rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-800 focus:border-blue-500 focus:outline-none"
              >
                <option v-for="p in platforms" :key="p.id" :value="p.id">
                  {{ p.name }}{{ p.code ? ` (${p.code})` : '' }}
                </option>
              </select>
            </template>
            <label class="shrink-0 font-medium text-slate-600">导入位置：</label>
            <select
              v-model="targetParentId"
              class="max-w-xs rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
            >
              <option :value="null">平台根目录末尾（作为顶级章节）</option>
              <option v-for="opt in parentOptions" :key="opt.id" :value="opt.id">
                {{ opt.label }}
              </option>
            </select>
          </div>

          <div class="flex items-center gap-2">
            <button
              type="button"
              class="rounded-md border border-slate-300 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
              :disabled="committing"
              @click="emit('close')"
            >
              取消
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1.5 rounded-md bg-blue-600 px-4 py-1.5 text-xs font-semibold text-white shadow-xs transition-colors hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-50"
              :disabled="validItems.length === 0 || committing || parsing"
              @click="handleCommit"
            >
              <Loader2 v-if="committing" class="h-3.5 w-3.5 animate-spin" />
              <ListTree v-else class="h-3.5 w-3.5" />
              {{ committing ? '正在生成...' : `生成 ${validItems.length} 个章节` }}
            </button>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
