<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  ExternalLink,
  FileText,
  GitBranch,
  Image as ImageIcon,
  IndentDecrease,
  IndentIncrease,
  Layers,
  Loader2,
  Pause,
  Play,
  Sparkles,
  Table2,
  Tag,
  Trash2,
  Wand2,
  X,
} from 'lucide-vue-next';
import { continuousCaptureApi, formatError } from '../services/tauri';
import type {
  CaptureContentKind,
  CaptureDraftItemDto,
  CommitCaptureResult,
  ContinuousCaptureStateDto,
  LanguageDto,
  NodeSummary,
  UpdateCaptureItemInput,
  WorkspaceTarget,
} from '../types/api';
import { tagBadgeStyle } from '../utils/tags';
import CaptureItemInspector from './CaptureItemInspector.vue';

const props = defineProps<{
  open: boolean;
  target: WorkspaceTarget;
  state: ContinuousCaptureStateDto | null;
  existingNodes: NodeSummary[];
  languages?: LanguageDto[];
  activeLang?: string;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'state-changed', state: ContinuousCaptureStateDto): void;
  (e: 'committed', result: CommitCaptureResult): void;
  (e: 'notify', payload: { text: string; kind: 'success' | 'error' | 'info' }): void;
}>();

const busy = ref(false);
const committing = ref(false);
const activeItemId = ref<string | null>(null);
const selectedIds = ref<Set<string>>(new Set());
const batchTagInput = ref('');
const targetParentId = ref<number | null>(null);
const commitLang = ref<string>(props.activeLang ?? 'zh');
const confirmClear = ref(false);

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      commitLang.value = props.activeLang ?? 'zh';
    }
  },
);
const draggingId = ref<string | null>(null);

const items = computed(() => props.state?.items ?? []);
const isCapturing = computed(() => props.state?.status === 'capturing');
const isPaused = computed(() => props.state?.status === 'paused');

const activeItem = computed<CaptureDraftItemDto | null>(() => {
  if (items.value.length === 0) return null;
  return items.value.find((i) => i.id === activeItemId.value) ?? items.value[0];
});

watch(
  () => items.value,
  (list) => {
    const idSet = new Set(list.map((i) => i.id));
    for (const id of Array.from(selectedIds.value)) {
      if (!idSet.has(id)) selectedIds.value.delete(id);
    }
    if (!activeItemId.value || !idSet.has(activeItemId.value)) {
      activeItemId.value = list.length > 0 ? list[0].id : null;
    }
    if (list.length === 0) confirmClear.value = false;
  },
  { immediate: true }
);

const allChecked = computed(
  () => items.value.length > 0 && selectedIds.value.size === items.value.length
);

const effectiveCommitItems = computed(() => {
  const pool =
    selectedIds.value.size > 0
      ? items.value.filter((i) => selectedIds.value.has(i.id))
      : items.value;
  return pool.filter((i) => i.targetMode !== 'discard');
});

const commitSummary = computed(() => {
  let chapters = 0;
  let attachImages = 0;
  let duplicates = 0;
  for (const item of effectiveCommitItems.value) {
    if (item.targetMode === 'chapter') chapters++;
    else if (item.targetMode === 'attach_parallel_image') attachImages++;
    if (item.duplicateInSessionOfId || item.duplicateInLibrary.length > 0) duplicates++;
  }
  return { chapters, attachImages, duplicates, total: effectiveCommitItems.value.length };
});

interface ParentOption {
  id: number;
  label: string;
}

const parentNodeOptions = computed<ParentOption[]>(() => {
  const byParent = new Map<number | null, NodeSummary[]>();
  for (const n of props.existingNodes) {
    const arr = byParent.get(n.parentId) ?? [];
    arr.push(n);
    byParent.set(n.parentId, arr);
  }
  for (const arr of byParent.values()) {
    arr.sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  }
  const out: ParentOption[] = [];
  const walk = (pid: number | null, depth: number) => {
    const children = byParent.get(pid) ?? [];
    for (const c of children) {
      const prefix = depth > 0 ? `${'　'.repeat(depth)}└ ` : '';
      out.push({ id: c.id, label: `${prefix}${c.title}` });
      walk(c.id, depth + 1);
    }
  };
  walk(null, 0);
  return out;
});

function kindBadge(kind: CaptureContentKind): { label: string; cls: string } {
  switch (kind) {
    case 'rtf_table':
      return { label: '表格', cls: 'bg-amber-50 text-amber-700 border-amber-200' };
    case 'rtf_mixed':
      return { label: '图文', cls: 'bg-sky-50 text-sky-700 border-sky-200' };
    case 'rtf_image_only':
      return { label: '图段', cls: 'bg-violet-50 text-violet-700 border-violet-200' };
    case 'pure_image':
      return { label: '纯图', cls: 'bg-fuchsia-50 text-fuchsia-700 border-fuchsia-200' };
    default:
      return { label: '文本', cls: 'bg-slate-100 text-slate-600 border-slate-200' };
  }
}

async function runMutation(fn: () => Promise<ContinuousCaptureStateDto>, successMsg?: string) {
  if (busy.value) return;
  busy.value = true;
  try {
    const next = await fn();
    emit('state-changed', next);
    if (successMsg) emit('notify', { text: successMsg, kind: 'success' });
  } catch (err) {
    emit('notify', { text: formatError(err), kind: 'error' });
  } finally {
    busy.value = false;
  }
}

function toggleSelectAll() {
  if (allChecked.value) {
    selectedIds.value = new Set();
  } else {
    selectedIds.value = new Set(items.value.map((i) => i.id));
  }
}

function toggleSelectOne(id: string) {
  const next = new Set(selectedIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  selectedIds.value = next;
}

async function handleStartOrResumeFloating() {
  if (isPaused.value) {
    await runMutation(async () => {
      await continuousCaptureApi.toggleFloatingWindow(true);
      return await continuousCaptureApi.resume();
    }, '已继续连续采集');
  } else {
    await runMutation(
      () =>
        continuousCaptureApi.start(
          props.target,
          props.state?.captureImages ?? true,
          true
        ),
      '已开启连续采集悬浮窗，切回 WPS 直接 Ctrl+C 即可'
    );
  }
}

async function handlePause() {
  await runMutation(() => continuousCaptureApi.pause(), '已暂停连续采集');
}

async function handleToggleCaptureImages() {
  const nextVal = !(props.state?.captureImages ?? true);
  await runMutation(() => continuousCaptureApi.setOptions(nextVal));
}

async function handleUpdateItem(input: UpdateCaptureItemInput) {
  await runMutation(() => continuousCaptureApi.updateItem(input));
}

async function handleTitleKeydown(ev: KeyboardEvent, item: CaptureDraftItemDto) {
  if (ev.key === 'Tab') {
    ev.preventDefault();
    const delta = ev.shiftKey ? -1 : 1;
    const nextDepth = Math.min(4, Math.max(0, item.depth + delta));
    if (nextDepth !== item.depth) {
      await handleUpdateItem({ id: item.id, depth: nextDepth });
    }
  }
}

async function handleAutoInferHierarchy() {
  await runMutation(
    () => continuousCaptureApi.autoInferHierarchy(),
    '已根据标题编号重新推测章节层级'
  );
}

function targetBatchIds(): string[] {
  if (selectedIds.value.size > 0) return Array.from(selectedIds.value);
  return activeItem.value ? [activeItem.value.id] : [];
}

async function handleBatchDepth(delta: number) {
  const ids = targetBatchIds();
  if (ids.length === 0) return;
  await runMutation(() =>
    continuousCaptureApi.batchUpdateItems({ ids, depthDelta: delta })
  );
}

async function handleBatchNodeKind(nodeKind: 'normal' | 'parallel') {
  const ids = targetBatchIds();
  if (ids.length === 0) return;
  await runMutation(
    () => continuousCaptureApi.batchUpdateItems({ ids, nodeKind }),
    nodeKind === 'parallel' ? `已将 ${ids.length} 项设为并行章节` : `已将 ${ids.length} 项设为常规章节`
  );
}

async function handleBatchAddTag() {
  const tag = batchTagInput.value.trim();
  const ids = targetBatchIds();
  if (!tag || ids.length === 0) return;
  batchTagInput.value = '';
  await runMutation(
    () => continuousCaptureApi.batchUpdateItems({ ids, addTags: [tag] }),
    `已为 ${ids.length} 项添加标签「${tag}」`
  );
}

async function handleDeleteSelected() {
  const ids = targetBatchIds();
  if (ids.length === 0) return;
  await runMutation(
    () => continuousCaptureApi.deleteItems(ids),
    `已删除 ${ids.length} 条暂存记录`
  );
  selectedIds.value = new Set();
}

async function handleDeleteSingle(id: string) {
  await runMutation(() => continuousCaptureApi.deleteItems([id]));
}

async function handleClearAll() {
  if (!confirmClear.value) {
    confirmClear.value = true;
    return;
  }
  confirmClear.value = false;
  await runMutation(() => continuousCaptureApi.clearSession(), '已清空连续采集暂存区');
  selectedIds.value = new Set();
}

async function handleMoveItem(index: number, delta: -1 | 1) {
  const targetIdx = index + delta;
  if (targetIdx < 0 || targetIdx >= items.value.length) return;
  const order = items.value.map((i) => i.id);
  const [moved] = order.splice(index, 1);
  order.splice(targetIdx, 0, moved);
  await runMutation(() => continuousCaptureApi.reorderItems(order));
}

function handleDragStart(id: string) {
  draggingId.value = id;
}

async function handleDropOn(targetId: string) {
  const srcId = draggingId.value;
  draggingId.value = null;
  if (!srcId || srcId === targetId) return;
  const order = items.value.map((i) => i.id);
  const srcIdx = order.indexOf(srcId);
  const dstIdx = order.indexOf(targetId);
  if (srcIdx === -1 || dstIdx === -1) return;
  order.splice(srcIdx, 1);
  order.splice(dstIdx, 0, srcId);
  await runMutation(() => continuousCaptureApi.reorderItems(order));
}

async function handleCommit() {
  if (committing.value || commitSummary.value.total === 0) return;
  committing.value = true;
  try {
    const itemIds =
      selectedIds.value.size > 0
        ? items.value.filter((i) => selectedIds.value.has(i.id)).map((i) => i.id)
        : null;
    const result = await continuousCaptureApi.commitSession({
      target: props.target,
      targetParentId: targetParentId.value,
      itemIds,
      clearCommitted: true,
      lang: commitLang.value,
    });
    selectedIds.value = new Set();
    emit('state-changed', result.state);
    emit('committed', result);
  } catch (err) {
    emit('notify', { text: `批量入库失败：${formatError(err)}`, kind: 'error' });
  } finally {
    committing.value = false;
  }
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 p-4 backdrop-blur-[1px]"
    @mousedown.self="emit('close')"
  >
    <div
      class="flex h-[88vh] w-[94vw] max-w-[1360px] flex-col overflow-hidden rounded-xl bg-white shadow-2xl ring-1 ring-slate-200"
    >
      <!-- Top Header -->
      <div class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200 bg-slate-50 px-5 py-3">
        <div class="flex items-center gap-3 min-w-0">
          <div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-blue-600 text-white shadow-xs">
            <Sparkles class="h-4 w-4" />
          </div>
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <h2 class="text-sm font-bold text-slate-900">连续采集 · 批量整理台</h2>
              <span
                class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
                :class="
                  isCapturing
                    ? 'bg-emerald-100 text-emerald-700'
                    : isPaused
                      ? 'bg-amber-100 text-amber-700'
                      : 'bg-slate-200 text-slate-600'
                "
              >
                <span
                  class="h-1.5 w-1.5 rounded-full"
                  :class="isCapturing ? 'bg-emerald-500 animate-pulse' : isPaused ? 'bg-amber-500' : 'bg-slate-400'"
                />
                {{ isCapturing ? '悬浮采集中' : isPaused ? '已暂停' : '待采集' }}
              </span>
              <span class="text-xs text-slate-500">暂存 {{ items.length }} 条</span>
            </div>
            <p class="text-[11px] text-slate-500">
              在 WPS 里连续选中按 Ctrl+C 自动收集，回到此处统一调层级、改标题、去重、打标签并批量入库。
            </p>
          </div>
        </div>

        <div class="flex shrink-0 items-center gap-2">
          <label
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-700 hover:bg-slate-50"
            title="开启后，在 WPS 中复制纯图片也会收入暂存区，可在整理台挂为相邻章节的并行备选图"
          >
            <input
              type="checkbox"
              :checked="state?.captureImages ?? true"
              class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600"
              :disabled="busy"
              @change="handleToggleCaptureImages"
            />
            收纯图片
          </label>

          <button
            v-if="isCapturing"
            type="button"
            class="inline-flex items-center gap-1.5 rounded-md border border-amber-300 bg-amber-50 px-3 py-1.5 text-xs font-semibold text-amber-700 hover:bg-amber-100"
            :disabled="busy"
            @click="handlePause"
          >
            <Pause class="h-3.5 w-3.5" />
            暂停采集
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-md bg-blue-600 px-3 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-blue-700 disabled:opacity-50"
            :disabled="busy"
            @click="handleStartOrResumeFloating"
          >
            <Play v-if="!isCapturing" class="h-3.5 w-3.5" />
            <ExternalLink v-else class="h-3.5 w-3.5" />
            {{ isCapturing ? '显示悬浮窗' : isPaused ? '继续悬浮采集' : '开启悬浮采集' }}
          </button>

          <button
            type="button"
            class="rounded-md p-1.5 text-slate-400 hover:bg-slate-200/70 hover:text-slate-700"
            title="关闭整理台（暂存内容保留）"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>
      </div>

      <!-- Auto-paused notice -->
      <div
        v-if="state?.autoPausedReason"
        class="flex shrink-0 items-center gap-2 border-b border-amber-200 bg-amber-50 px-5 py-2 text-xs text-amber-800"
      >
        <AlertTriangle class="h-4 w-4 shrink-0 text-amber-600" />
        <span>{{ state.autoPausedReason }}</span>
      </div>

      <!-- Main Split Workspace -->
      <div class="flex min-h-0 flex-1 overflow-hidden">
        <!-- Left List & Batch Controls -->
        <div class="flex min-w-0 flex-[3] flex-col overflow-hidden border-r border-slate-200">
          <!-- Batch Action Bar -->
          <div class="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-white px-4 py-2">
            <div class="flex flex-wrap items-center gap-1.5">
              <label class="inline-flex cursor-pointer items-center gap-1.5 pr-1 text-xs text-slate-600">
                <input
                  type="checkbox"
                  :checked="allChecked"
                  class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600"
                  :disabled="items.length === 0"
                  @change="toggleSelectAll"
                />
                <span>{{ selectedIds.size > 0 ? `已选 ${selectedIds.size}` : '全选' }}</span>
              </label>

              <button
                type="button"
                class="inline-flex items-center gap-1 rounded border border-indigo-200 bg-indigo-50 px-2 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100 disabled:opacity-40"
                :disabled="busy || items.length === 0"
                title="根据章节编号（如 第1章、1.、1.1、1.1.1）自动设置层级缩进"
                @click="handleAutoInferHierarchy"
              >
                <Wand2 class="h-3 w-3" />
                自动推测层级
              </button>

              <div class="inline-flex items-center rounded border border-slate-200 bg-slate-50">
                <button
                  type="button"
                  class="px-1.5 py-1 text-slate-600 hover:bg-slate-200/70 disabled:opacity-40"
                  :disabled="busy || targetBatchIds().length === 0"
                  title="升级一层（Shift+Tab）"
                  @click="handleBatchDepth(-1)"
                >
                  <IndentDecrease class="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  class="border-l border-slate-200 px-1.5 py-1 text-slate-600 hover:bg-slate-200/70 disabled:opacity-40"
                  :disabled="busy || targetBatchIds().length === 0"
                  title="降级一层（Tab）"
                  @click="handleBatchDepth(1)"
                >
                  <IndentIncrease class="h-3.5 w-3.5" />
                </button>
              </div>

              <button
                type="button"
                class="inline-flex items-center gap-1 rounded border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-40"
                :disabled="busy || targetBatchIds().length === 0"
                @click="handleBatchNodeKind('normal')"
              >
                <Layers class="h-3 w-3 text-blue-600" />
                常规
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded border border-violet-200 bg-violet-50 px-2 py-1 text-[11px] font-medium text-violet-700 hover:bg-violet-100 disabled:opacity-40"
                :disabled="busy || targetBatchIds().length === 0"
                @click="handleBatchNodeKind('parallel')"
              >
                <GitBranch class="h-3 w-3" />
                并行
              </button>

              <div class="inline-flex items-center gap-1">
                <input
                  v-model="batchTagInput"
                  type="text"
                  placeholder="批量加标签"
                  class="w-24 rounded border border-slate-300 px-2 py-1 text-[11px] text-slate-800 focus:border-blue-500 focus:outline-none"
                  :disabled="busy || targetBatchIds().length === 0"
                  @keydown.enter.prevent="handleBatchAddTag"
                />
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-40"
                  :disabled="busy || !batchTagInput.trim() || targetBatchIds().length === 0"
                  @click="handleBatchAddTag"
                >
                  <Tag class="h-3 w-3" />
                  添加
                </button>
              </div>
            </div>

            <div class="flex items-center gap-1.5">
              <button
                v-if="selectedIds.size > 0"
                type="button"
                class="inline-flex items-center gap-1 rounded border border-rose-200 bg-rose-50 px-2 py-1 text-[11px] font-medium text-rose-700 hover:bg-rose-100"
                :disabled="busy"
                @click="handleDeleteSelected"
              >
                <Trash2 class="h-3 w-3" />
                删除所选
              </button>

              <button
                type="button"
                class="inline-flex items-center gap-1 rounded border px-2 py-1 text-[11px] font-medium disabled:opacity-40"
                :class="
                  confirmClear
                    ? 'border-rose-600 bg-rose-600 text-white hover:bg-rose-700'
                    : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'
                "
                :disabled="busy || items.length === 0"
                @click="handleClearAll"
                @mouseleave="confirmClear = false"
              >
                <Trash2 class="h-3 w-3" />
                {{ confirmClear ? '确认清空全部？' : '清空暂存' }}
              </button>
            </div>
          </div>

          <!-- Staged Items List -->
          <div class="min-h-0 flex-1 overflow-y-auto bg-slate-50/40 p-3 space-y-1.5">
            <div
              v-if="items.length === 0"
              class="flex h-full flex-col items-center justify-center gap-3 text-center text-slate-400"
            >
              <Sparkles class="h-10 w-10 text-blue-300" />
              <div class="space-y-1">
                <p class="text-sm font-semibold text-slate-700">暂存区还是空的</p>
                <p class="max-w-md text-xs text-slate-500">
                  点击右上角「开启悬浮采集」，弹出迷你置顶小窗后回到 WPS，一路选中章节按 Ctrl+C 即可自动收录到这里。
                </p>
              </div>
              <button
                type="button"
                class="mt-1 inline-flex items-center gap-1.5 rounded-md bg-blue-600 px-4 py-2 text-xs font-semibold text-white shadow-xs hover:bg-blue-700"
                @click="handleStartOrResumeFloating"
              >
                <Play class="h-3.5 w-3.5" />
                立即开启悬浮采集
              </button>
            </div>

            <div
              v-for="(item, index) in items"
              :key="item.id"
              draggable="true"
              class="group flex items-center gap-2 rounded-lg border bg-white px-2.5 py-2 transition-all"
              :class="[
                activeItem?.id === item.id
                  ? 'border-blue-400 ring-2 ring-blue-100'
                  : 'border-slate-200 hover:border-slate-300',
                item.targetMode === 'discard' ? 'opacity-55' : '',
              ]"
              :style="{ marginLeft: `${item.targetMode === 'chapter' ? item.depth * 22 : 12}px` }"
              @click="activeItemId = item.id"
              @dragstart="handleDragStart(item.id)"
              @dragover.prevent
              @drop.prevent="handleDropOn(item.id)"
            >
              <input
                type="checkbox"
                :checked="selectedIds.has(item.id)"
                class="h-3.5 w-3.5 shrink-0 rounded border-slate-300 text-blue-600"
                @click.stop
                @change="toggleSelectOne(item.id)"
              />

              <span class="w-5 shrink-0 font-mono text-[10px] text-slate-400">
                {{ String(index + 1).padStart(2, '0') }}
              </span>

              <span
                class="inline-flex shrink-0 items-center gap-0.5 rounded border px-1.5 py-0.5 text-[10px] font-medium"
                :class="kindBadge(item.contentKind).cls"
              >
                <Table2 v-if="item.contentKind === 'rtf_table'" class="h-2.5 w-2.5" />
                <ImageIcon v-else-if="item.contentKind === 'pure_image' || item.contentKind === 'rtf_image_only'" class="h-2.5 w-2.5" />
                <FileText v-else class="h-2.5 w-2.5" />
                {{ kindBadge(item.contentKind).label }}
              </span>

              <!-- Inline Editable Title -->
              <input
                type="text"
                :value="item.title"
                class="min-w-0 flex-1 rounded border border-transparent bg-transparent px-1.5 py-0.5 text-xs font-medium text-slate-800 hover:border-slate-200 focus:border-blue-400 focus:bg-white focus:outline-none"
                title="可直接修改标题；按 Tab / Shift+Tab 调整层级"
                @click.stop="activeItemId = item.id"
                @keydown="handleTitleKeydown($event, item)"
                @change="handleUpdateItem({ id: item.id, title: ($event.target as HTMLInputElement).value })"
              />

              <!-- Mode / Kind Pill -->
              <span
                v-if="item.contentKind === 'pure_image' && item.targetMode === 'attach_parallel_image'"
                class="shrink-0 rounded bg-fuchsia-50 px-1.5 py-0.5 text-[10px] font-medium text-fuchsia-700 ring-1 ring-fuchsia-200"
              >
                挂并行图
              </span>
              <span
                v-else-if="item.targetMode === 'discard'"
                class="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-500"
              >
                跳过
              </span>
              <span
                v-else-if="item.nodeKind === 'parallel'"
                class="shrink-0 rounded bg-violet-50 px-1.5 py-0.5 text-[10px] font-medium text-violet-700 ring-1 ring-violet-200"
              >
                并行
              </span>

              <!-- Duplicate warning -->
              <span
                v-if="item.duplicateInSessionOfId || item.duplicateInLibrary.length > 0"
                class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-semibold text-amber-700 ring-1 ring-amber-200"
                :title="
                  item.duplicateInLibrary.length > 0
                    ? `库中已有相同内容：${item.duplicateInLibrary.map((d) => d.title).join('、')}`
                    : '本次采集队列中已有相同内容'
                "
              >
                <AlertTriangle class="h-2.5 w-2.5" />
                {{ item.duplicateInLibrary.length > 0 ? '库重' : '队列重' }}
              </span>

              <!-- Tags preview (up to 2) -->
              <div v-if="item.tags.length > 0" class="hidden sm:flex shrink-0 items-center gap-1">
                <span
                  v-for="tag in item.tags.slice(0, 2)"
                  :key="tag"
                  class="rounded-full border px-1.5 py-0.2 text-[10px]"
                  :style="tagBadgeStyle(tag)"
                >
                  {{ tag }}
                </span>
                <span v-if="item.tags.length > 2" class="text-[10px] text-slate-400">
                  +{{ item.tags.length - 2 }}
                </span>
              </div>

              <!-- Row Reorder & Delete -->
              <div class="flex shrink-0 items-center gap-0.5 opacity-60 group-hover:opacity-100">
                <button
                  type="button"
                  class="rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700 disabled:opacity-30"
                  :disabled="busy || index === 0"
                  title="上移"
                  @click.stop="handleMoveItem(index, -1)"
                >
                  <ArrowUp class="h-3 w-3" />
                </button>
                <button
                  type="button"
                  class="rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700 disabled:opacity-30"
                  :disabled="busy || index === items.length - 1"
                  title="下移"
                  @click.stop="handleMoveItem(index, 1)"
                >
                  <ArrowDown class="h-3 w-3" />
                </button>
                <button
                  type="button"
                  class="rounded p-0.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                  :disabled="busy"
                  title="删除此条"
                  @click.stop="handleDeleteSingle(item.id)"
                >
                  <Trash2 class="h-3 w-3" />
                </button>
              </div>
            </div>
          </div>
        </div>

        <!-- Right Preview & Inspector -->
        <div class="min-w-0 flex-[2] overflow-hidden">
          <CaptureItemInspector
            :item="activeItem"
            :all-items="items"
            :existing-nodes="existingNodes"
            :busy="busy || committing"
            @update-item="handleUpdateItem"
          />
        </div>
      </div>

      <!-- Bottom Commit Footer -->
      <div class="flex shrink-0 flex-wrap items-center justify-between gap-3 border-t border-slate-200 bg-slate-50 px-5 py-3">
        <div class="flex flex-wrap items-center gap-3">
          <div class="flex items-center gap-2 text-xs">
            <label class="font-medium text-slate-700">导入到位置：</label>
            <select
              v-model="targetParentId"
              class="max-w-[240px] rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              :disabled="committing"
            >
              <option :value="null">根目录（作为顶级章节）</option>
              <option v-for="opt in parentNodeOptions" :key="opt.id" :value="opt.id">
                {{ opt.label }}
              </option>
            </select>
          </div>

          <div v-if="(languages?.length ?? 0) > 0" class="flex items-center gap-1.5 text-xs">
            <label class="font-medium text-slate-700">入库语种：</label>
            <select
              v-model="commitLang"
              class="rounded-md border border-slate-300 bg-white px-2 py-1.5 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              :disabled="committing"
            >
              <option v-for="l in languages" :key="l.code" :value="l.code">
                {{ l.name }} ({{ l.code }})
              </option>
            </select>
          </div>

          <div class="flex items-center gap-2 text-xs text-slate-500">
            <span>将新建 <strong class="text-slate-800">{{ commitSummary.chapters }}</strong> 章</span>
            <span v-if="commitSummary.attachImages > 0">
              · 挂载 <strong class="text-fuchsia-700">{{ commitSummary.attachImages }}</strong> 张并行图
            </span>
            <span v-if="commitSummary.duplicates > 0" class="text-amber-700">
              · 含 {{ commitSummary.duplicates }} 条重复提醒
            </span>
          </div>
        </div>

        <div class="flex items-center gap-2">
          <button
            type="button"
            class="rounded-md border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
            @click="emit('close')"
          >
            稍后整理
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-md bg-emerald-600 px-4 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-emerald-700 disabled:opacity-50"
            :disabled="committing || commitSummary.total === 0"
            @click="handleCommit"
          >
            <Loader2 v-if="committing" class="h-3.5 w-3.5 animate-spin" />
            <CheckCircle2 v-else class="h-3.5 w-3.5" />
            {{
              committing
                ? '正在写入模板库…'
                : selectedIds.size > 0
                  ? `入库所选 (${commitSummary.total} 项)`
                  : `全部入库 (${commitSummary.total} 项)`
            }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
