<script setup lang="ts">
import { computed, reactive, ref } from 'vue';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Check,
  CheckCircle2,
  Circle,
  Eye,
  EyeOff,
  FilePlus2,
  FileText,
  Folder,
  FolderOpen,
  GitBranch,
  ListTree,
  MessageSquarePlus,
  MessageSquareText,
  Pencil,
  Plus,
  Search,
  Tag,
  Trash2,
  X,
} from 'lucide-vue-next';
import type {
  LanguageDto,
  NodeSummary,
  PreassemblyNodeTaskDto,
  PreassemblyNoteDto,
  TreeNode,
} from '../../types/api';
import { parseTagInput, tagBadgeStyle } from '../../utils/tags';

const props = defineProps<{
  nodes: NodeSummary[];
  selectedNodeId: number | null;
  notes: PreassemblyNoteDto[];
  nodeTasks: PreassemblyNodeTaskDto[];
  languages?: LanguageDto[];
  activeLang?: string;
}>();

const emit = defineEmits<{
  (e: 'select-node', nodeId: number): void;
  (e: 'toggle-node-done', payload: { nodeId: number; done: boolean }): void;
  (e: 'toggle-node-included', payload: { nodeId: number; included: boolean }): void;
  (e: 'create-node', payload: { parentId: number | null; title: string; tags: string[] }): void;
  (e: 'update-node', payload: { id: number; title: string; conditionNote: string; tags: string[] }): void;
  (e: 'move-node', payload: { id: number; newParentId: number | null; newSortOrder: number }): void;
  (e: 'delete-node', node: NodeSummary): void;
  (e: 'add-gap-note', payload: {
    parentId: number | null;
    afterNodeId: number | null;
    beforeNodeId: number | null;
    anchorPreference: 'before' | 'after';
    body: string;
  }): void;
  (e: 'update-gap-note', payload: { note: PreassemblyNoteDto; body?: string; reply?: string; status?: 'pending' | 'done' }): void;
  (e: 'delete-gap-note', noteId: string): void;
  (e: 'create-node-from-gap', payload: { noteId: string; title: string }): void;
  (e: 'open-toc-import'): void;
}>();

type FilterMode = 'all' | 'pending' | 'with_notes';
const filterMode = ref<FilterMode>('all');

const langLabelMap = computed(() => {
  const map = new Map<string, string>();
  for (const l of props.languages ?? []) {
    map.set(l.code, l.shortLabel || l.code.toUpperCase());
  }
  return map;
});
const activeLangShort = computed(
  () => langLabelMap.value.get(props.activeLang ?? 'zh') ?? (props.activeLang ?? 'zh').toUpperCase(),
);
const searchQuery = ref('');
const exportScopeMode = ref(false);

// Inline create-node modal/row state
const showNewChapterForm = ref(false);
const newChapterParentId = ref<number | null>(null);
const newChapterTitle = ref('');
const newChapterTags = ref('');

// Inline edit node metadata modal
const editingNode = ref<NodeSummary | null>(null);
const editTitle = ref('');
const editConditionNote = ref('');
const editTags = ref('');

// Inline gap note composer
const composingGapSlot = ref<{
  key: string;
  label: string;
  parentId: number | null;
  afterNodeId: number | null;
  beforeNodeId: number | null;
  anchorPreference: 'before' | 'after';
} | null>(null);
const composingGapBody = ref('');

// Inline "create chapter from gap note" input
const convertingGapId = ref<string | null>(null);
const convertingGapTitle = ref('');

// Inline reply edit on gap note
const replyingGapId = ref<string | null>(null);
const replyGapDraft = reactive<Record<string, string>>({});

const taskByNodeId = computed(() => {
  const map = new Map<number, PreassemblyNodeTaskDto>();
  for (const t of props.nodeTasks) map.set(t.nodeId, t);
  return map;
});

function isNodeDone(nodeId: number): boolean {
  return taskByNodeId.value.get(nodeId)?.status === 'done';
}

function isNodeIncluded(nodeId: number): boolean {
  return taskByNodeId.value.get(nodeId)?.included ?? true;
}

const chapterNotesByNode = computed(() => {
  const map = new Map<number, PreassemblyNoteDto[]>();
  for (const n of props.notes) {
    if (n.kind === 'chapter' && n.nodeId !== null) {
      const list = map.get(n.nodeId) ?? [];
      list.push(n);
      map.set(n.nodeId, list);
    }
  }
  return map;
});

const gapNotes = computed(() =>
  props.notes
    .filter((n) => n.kind === 'gap')
    .sort((a, b) => a.sortOrder - b.sortOrder || a.createdAt.localeCompare(b.createdAt))
);

const orphanedChapterNotes = computed(() =>
  props.notes.filter((n) => n.kind === 'chapter' && n.nodeId === null)
);

// Build hierarchical preorder list with depth
interface FlatRow {
  node: NodeSummary;
  depth: number;
  siblingIndex: number;
  siblingCount: number;
  hasChildren: boolean;
}

const flatRows = computed<FlatRow[]>(() => {
  const map = new Map<number, TreeNode>();
  const sorted = [...props.nodes].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  for (const n of sorted) map.set(n.id, { ...n, children: [] });
  const roots: TreeNode[] = [];
  for (const n of sorted) {
    const item = map.get(n.id)!;
    if (n.parentId !== null && map.has(n.parentId)) {
      map.get(n.parentId)!.children.push(item);
    } else {
      roots.push(item);
    }
  }

  const out: FlatRow[] = [];
  function walk(list: TreeNode[], depth: number) {
    list.forEach((node, idx) => {
      out.push({
        node,
        depth,
        siblingIndex: idx,
        siblingCount: list.length,
        hasChildren: node.children.length > 0,
      });
      walk(node.children, depth + 1);
    });
  }
  walk(roots, 0);
  return out;
});

const validNodeIdSet = computed(() => new Set(props.nodes.map((n) => n.id)));

// Resolve each gap note to a slot index in `flatRows` (0..flatRows.length, where i means right before flatRows[i], and flatRows.length means after last)
const gapNotesBySlotIndex = computed(() => {
  const buckets = new Map<number, PreassemblyNoteDto[]>();
  const unanchored: PreassemblyNoteDto[] = [];
  const rowIdxById = new Map<number, number>();
  flatRows.value.forEach((row, idx) => rowIdxById.set(row.node.id, idx));

  const pushBucket = (slotIdx: number, note: PreassemblyNoteDto) => {
    const arr = buckets.get(slotIdx) ?? [];
    arr.push(note);
    buckets.set(slotIdx, arr);
  };

  for (const note of gapNotes.value) {
    const hasBefore = note.beforeNodeId !== null && rowIdxById.has(note.beforeNodeId);
    const hasAfter = note.afterNodeId !== null && rowIdxById.has(note.afterNodeId);

    if (note.anchorPreference === 'before') {
      if (hasBefore) {
        pushBucket(rowIdxById.get(note.beforeNodeId!)!, note);
      } else if (hasAfter) {
        pushBucket(rowIdxById.get(note.afterNodeId!)! + 1, note);
      } else if (flatRows.value.length === 0) {
        pushBucket(0, note);
      } else {
        unanchored.push(note);
      }
    } else {
      if (hasAfter) {
        pushBucket(rowIdxById.get(note.afterNodeId!)! + 1, note);
      } else if (hasBefore) {
        pushBucket(rowIdxById.get(note.beforeNodeId!)!, note);
      } else if (flatRows.value.length === 0) {
        pushBucket(0, note);
      } else {
        unanchored.push(note);
      }
    }
  }
  return { buckets, unanchored };
});

function matchesSearchAndFilter(row: FlatRow): boolean {
  const q = searchQuery.value.trim().toLowerCase();
  const cNotes = chapterNotesByNode.value.get(row.node.id) ?? [];
  if (q) {
    const hitTitle = row.node.title.toLowerCase().includes(q);
    const hitTag = row.node.tags.some((t) => t.toLowerCase().includes(q));
    const hitNote = cNotes.some((n) => n.body.toLowerCase().includes(q));
    if (!hitTitle && !hitTag && !hitNote) return false;
  }
  if (filterMode.value === 'pending') {
    const hasPendingNote = cNotes.some((n) => n.status === 'pending');
    return !isNodeDone(row.node.id) || hasPendingNote;
  }
  if (filterMode.value === 'with_notes') {
    return cNotes.length > 0;
  }
  return true;
}

function gapMatchesFilter(note: PreassemblyNoteDto): boolean {
  const q = searchQuery.value.trim().toLowerCase();
  if (q && !note.body.toLowerCase().includes(q) && !note.reply.toLowerCase().includes(q)) {
    return false;
  }
  if (filterMode.value === 'pending') return note.status === 'pending';
  return true;
}

const isFiltered = computed(() => filterMode.value !== 'all' || searchQuery.value.trim().length > 0);

const doneCount = computed(
  () => props.nodes.filter((n) => isNodeDone(n.id)).length
);

const pendingNoteCount = computed(
  () => props.notes.filter((n) => n.status === 'pending' && n.body.trim().length > 0).length
);

const progressPct = computed(() => {
  if (props.nodes.length === 0) return 0;
  return Math.round((doneCount.value / props.nodes.length) * 100);
});

function openNewChapter(parentId: number | null) {
  newChapterParentId.value = parentId;
  newChapterTitle.value = '';
  newChapterTags.value = '';
  showNewChapterForm.value = true;
}

function submitNewChapter() {
  const title = newChapterTitle.value.trim();
  if (!title) return;
  emit('create-node', {
    parentId: newChapterParentId.value,
    title,
    tags: parseTagInput(newChapterTags.value),
  });
  showNewChapterForm.value = false;
  newChapterTitle.value = '';
  newChapterTags.value = '';
}

function openEditNode(node: NodeSummary) {
  editingNode.value = node;
  editTitle.value = node.title;
  editConditionNote.value = node.conditionNote;
  editTags.value = node.tags.join('，');
}

function submitEditNode() {
  if (!editingNode.value) return;
  const title = editTitle.value.trim();
  if (!title) return;
  emit('update-node', {
    id: editingNode.value.id,
    title,
    conditionNote: editConditionNote.value.trim(),
    tags: parseTagInput(editTags.value),
  });
  editingNode.value = null;
}

function moveSibling(row: FlatRow, delta: -1 | 1) {
  const nextIndex = row.siblingIndex + delta;
  if (nextIndex < 0 || nextIndex >= row.siblingCount) return;
  emit('move-node', {
    id: row.node.id,
    newParentId: row.node.parentId,
    newSortOrder: nextIndex,
  });
}

function openGapComposer(slotIdx: number) {
  const prevRow = slotIdx > 0 ? flatRows.value[slotIdx - 1] : null;
  const nextRow = slotIdx < flatRows.value.length ? flatRows.value[slotIdx] : null;
  const label =
    prevRow && nextRow
      ? `「${prevRow.node.title}」与「${nextRow.node.title}」之间`
      : nextRow
        ? `「${nextRow.node.title}」之前`
        : prevRow
          ? `「${prevRow.node.title}」之后`
          : '开篇位置';
  composingGapSlot.value = {
    key: `slot-${slotIdx}`,
    label,
    parentId: nextRow ? nextRow.node.parentId : prevRow ? prevRow.node.parentId : null,
    afterNodeId: prevRow ? prevRow.node.id : null,
    beforeNodeId: nextRow ? nextRow.node.id : null,
    anchorPreference: nextRow ? 'before' : 'after',
  };
  composingGapBody.value = '';
}

function submitGapComposer() {
  if (!composingGapSlot.value || !composingGapBody.value.trim()) return;
  emit('add-gap-note', {
    parentId: composingGapSlot.value.parentId,
    afterNodeId: composingGapSlot.value.afterNodeId,
    beforeNodeId: composingGapSlot.value.beforeNodeId,
    anchorPreference: composingGapSlot.value.anchorPreference,
    body: composingGapBody.value.trim(),
  });
  composingGapSlot.value = null;
  composingGapBody.value = '';
}

function startConvertGap(note: PreassemblyNoteDto) {
  convertingGapId.value = note.id;
  const firstLine = note.body.split(/\r?\n/)[0]?.trim() ?? '';
  convertingGapTitle.value = firstLine.length > 0 && firstLine.length <= 24 ? firstLine : '';
}

function submitConvertGap(noteId: string) {
  const title = convertingGapTitle.value.trim();
  if (!title) return;
  emit('create-node-from-gap', { noteId, title });
  convertingGapId.value = null;
  convertingGapTitle.value = '';
}

function startReplyGap(note: PreassemblyNoteDto) {
  replyingGapId.value = note.id;
  replyGapDraft[note.id] = note.reply;
}

function saveReplyGap(note: PreassemblyNoteDto) {
  emit('update-gap-note', {
    note,
    reply: (replyGapDraft[note.id] ?? '').trim(),
  });
  replyingGapId.value = null;
}

function openTagEditorForNode(nodeId: number) {
  const node = props.nodes.find((n) => n.id === nodeId);
  if (node) openEditNode(node);
}

defineExpose({
  openTagEditorForNode,
  validNodeIdSet,
});
</script>

<template>
  <aside class="flex h-full min-w-0 shrink-0 flex-col border-r border-slate-200 bg-white">
    <!-- Top Progress & Filter Header -->
    <div class="border-b border-slate-200 p-3 space-y-2.5">
      <div class="flex items-center justify-between gap-2">
        <span class="text-xs font-bold text-slate-800">预组章节与任务</span>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-medium transition-colors"
            :class="
              exportScopeMode
                ? 'border-blue-300 bg-blue-50 text-blue-700'
                : 'border-slate-200 bg-white text-slate-500 hover:bg-slate-50'
            "
            title="开启后可勾选/排除哪些章节纳入最终 Word 导出"
            @click="exportScopeMode = !exportScopeMode"
          >
            <Eye v-if="exportScopeMode" class="h-3 w-3" />
            <EyeOff v-else class="h-3 w-3" />
            导出范围
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-0.5 rounded border border-slate-200 bg-white px-2 py-0.5 text-[10px] font-medium text-slate-600 hover:border-blue-300 hover:text-blue-700"
            title="粘贴目录文本，自动清理点线与页码并批量生成章节树"
            @click="emit('open-toc-import')"
          >
            <ListTree class="h-3 w-3" />
            导入目录
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-0.5 rounded bg-blue-600 px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-blue-700"
            @click="openNewChapter(null)"
          >
            <Plus class="h-3 w-3" />
            新建章
          </button>
        </div>
      </div>

      <!-- Progress Bar -->
      <div class="space-y-1">
        <div class="flex items-center justify-between text-[11px]">
          <span class="font-medium text-slate-600">
            已完成 <strong class="text-emerald-700">{{ doneCount }}</strong> / {{ nodes.length }} 章
          </span>
          <span v-if="pendingNoteCount > 0" class="font-medium text-amber-700">
            待办备注 {{ pendingNoteCount }} 条
          </span>
          <span v-else class="text-emerald-600">备注已清零</span>
        </div>
        <div class="h-1.5 w-full overflow-hidden rounded-full bg-slate-100">
          <div
            class="h-full rounded-full bg-emerald-500 transition-all duration-300"
            :style="{ width: `${progressPct}%` }"
          />
        </div>
      </div>

      <!-- Search -->
      <div class="relative">
        <Search class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
        <input
          v-model="searchQuery"
          type="text"
          placeholder="搜索章节、标签或备注..."
          class="w-full rounded-md border border-slate-200 bg-slate-50 py-1 pr-7 pl-8 text-xs text-slate-800 placeholder:text-slate-400 focus:border-blue-500 focus:bg-white focus:outline-none"
        />
        <button
          v-if="searchQuery"
          type="button"
          class="absolute top-1/2 right-2 -translate-y-1/2 text-slate-400 hover:text-slate-600"
          @click="searchQuery = ''"
        >
          <X class="h-3 w-3" />
        </button>
      </div>

      <!-- Filter Pills -->
      <div class="grid grid-cols-3 gap-1 rounded-md bg-slate-100 p-0.5 text-[11px] font-medium">
        <button
          type="button"
          class="rounded py-1 transition-colors"
          :class="filterMode === 'all' ? 'bg-white text-slate-900 shadow-2xs' : 'text-slate-500 hover:text-slate-800'"
          @click="filterMode = 'all'"
        >
          全部
        </button>
        <button
          type="button"
          class="rounded py-1 transition-colors"
          :class="filterMode === 'pending' ? 'bg-white text-amber-700 shadow-2xs' : 'text-slate-500 hover:text-slate-800'"
          @click="filterMode = 'pending'"
        >
          待处理
        </button>
        <button
          type="button"
          class="rounded py-1 transition-colors"
          :class="filterMode === 'with_notes' ? 'bg-white text-indigo-700 shadow-2xs' : 'text-slate-500 hover:text-slate-800'"
          @click="filterMode = 'with_notes'"
        >
          有备注
        </button>
      </div>
    </div>

    <!-- Inline New Chapter Form -->
    <div v-if="showNewChapterForm" class="border-b border-blue-200 bg-blue-50/70 p-2.5 space-y-2">
      <div class="flex items-center justify-between text-[11px] font-semibold text-blue-900">
        <span>{{ newChapterParentId ? '新建子章节' : '新建顶层章节' }}</span>
        <button type="button" class="text-slate-400 hover:text-slate-600" @click="showNewChapterForm = false">
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
      <input
        v-model="newChapterTitle"
        type="text"
        autofocus
        placeholder="输入章节标题..."
        class="w-full rounded border border-blue-300 bg-white px-2 py-1 text-xs text-slate-900 focus:border-blue-500 focus:outline-none"
        @keydown.enter.prevent="submitNewChapter"
      />
      <input
        v-model="newChapterTags"
        type="text"
        placeholder="标签（可选，逗号分隔）"
        class="w-full rounded border border-slate-200 bg-white px-2 py-1 text-[11px] text-slate-700 focus:border-blue-500 focus:outline-none"
        @keydown.enter.prevent="submitNewChapter"
      />
      <div class="flex justify-end gap-1.5">
        <button
          type="button"
          class="rounded px-2 py-1 text-[11px] text-slate-500 hover:bg-white"
          @click="showNewChapterForm = false"
        >
          取消
        </button>
        <button
          type="button"
          class="rounded bg-blue-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-blue-700 disabled:opacity-40"
          :disabled="!newChapterTitle.trim()"
          @click="submitNewChapter"
        >
          创建
        </button>
      </div>
    </div>

    <!-- Scrollable Interleaved Tree + Gap Notes -->
    <div class="flex-1 overflow-x-hidden overflow-y-auto p-2 space-y-1">
      <template v-for="(row, rowIdx) in flatRows" :key="row.node.id">
        <!-- Gap Notes anchored BEFORE this chapter -->
        <template v-for="gn in (gapNotesBySlotIndex.buckets.get(rowIdx) ?? []).filter(gapMatchesFilter)" :key="gn.id">
          <div
            class="my-1.5 rounded-lg border p-2 text-xs transition-colors"
            :class="
              gn.status === 'done'
                ? 'border-emerald-200 bg-emerald-50/40 text-slate-500'
                : 'border-amber-300 bg-amber-50/90 text-amber-950 shadow-2xs'
            "
          >
            <div class="flex items-start justify-between gap-1.5">
              <div class="flex min-w-0 items-center gap-1 text-[10px] font-bold">
                <MessageSquarePlus
                  class="h-3 w-3 shrink-0"
                  :class="gn.status === 'done' ? 'text-emerald-600' : 'text-amber-600'"
                />
                <span>{{ gn.status === 'done' ? '已完成 · 章间备注' : '待处理 · 章间备注' }}</span>
              </div>
              <div class="flex shrink-0 items-center gap-0.5">
                <button
                  type="button"
                  class="rounded p-0.5 hover:bg-white/80"
                  :title="gn.status === 'done' ? '重新标为待处理' : '标记此备注已完成'"
                  @click="
                    emit('update-gap-note', {
                      note: gn,
                      status: gn.status === 'done' ? 'pending' : 'done',
                    })
                  "
                >
                  <CheckCircle2
                    class="h-3.5 w-3.5"
                    :class="gn.status === 'done' ? 'text-emerald-600' : 'text-amber-600'"
                  />
                </button>
                <button
                  type="button"
                  class="rounded p-0.5 text-slate-400 hover:bg-rose-100 hover:text-rose-600"
                  title="删除章间备注"
                  @click="emit('delete-gap-note', gn.id)"
                >
                  <Trash2 class="h-3 w-3" />
                </button>
              </div>
            </div>

            <p class="mt-1 whitespace-pre-wrap text-[11px] leading-relaxed">{{ gn.body }}</p>

            <p
              v-if="gn.reply && replyingGapId !== gn.id"
              class="mt-1 rounded bg-white/80 px-2 py-1 text-[10px] text-slate-600"
            >
              回复：{{ gn.reply }}
            </p>

            <!-- Inline Create Chapter From Gap Note -->
            <div v-if="convertingGapId === gn.id" class="mt-2 space-y-1.5 rounded border border-indigo-200 bg-white p-2">
              <div class="text-[10px] font-semibold text-indigo-800">在此位置新建正式章节</div>
              <input
                v-model="convertingGapTitle"
                type="text"
                autofocus
                placeholder="输入新章节标题..."
                class="w-full rounded border border-indigo-300 px-2 py-1 text-xs text-slate-900 focus:border-indigo-500 focus:outline-none"
                @keydown.enter.prevent="submitConvertGap(gn.id)"
              />
              <div class="flex justify-end gap-1">
                <button
                  type="button"
                  class="rounded px-2 py-0.5 text-[10px] text-slate-500 hover:bg-slate-100"
                  @click="convertingGapId = null"
                >
                  取消
                </button>
                <button
                  type="button"
                  class="rounded bg-indigo-600 px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-indigo-700 disabled:opacity-40"
                  :disabled="!convertingGapTitle.trim()"
                  @click="submitConvertGap(gn.id)"
                >
                  创建并关联备注
                </button>
              </div>
            </div>

            <!-- Inline Reply Editor -->
            <div v-else-if="replyingGapId === gn.id" class="mt-2 space-y-1.5 rounded border border-slate-200 bg-white p-1.5">
              <textarea
                v-model="replyGapDraft[gn.id]"
                rows="2"
                placeholder="填写处理回复..."
                class="w-full resize-none rounded border border-slate-200 px-1.5 py-1 text-[11px] text-slate-800 focus:border-blue-500 focus:outline-none"
              />
              <div class="flex justify-end gap-1">
                <button
                  type="button"
                  class="rounded px-2 py-0.5 text-[10px] text-slate-500 hover:bg-slate-100"
                  @click="replyingGapId = null"
                >
                  取消
                </button>
                <button
                  type="button"
                  class="rounded bg-blue-600 px-2 py-0.5 text-[10px] font-medium text-white hover:bg-blue-700"
                  @click="saveReplyGap(gn)"
                >
                  保存回复
                </button>
              </div>
            </div>

            <!-- Action buttons -->
            <div v-else class="mt-1.5 flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                class="inline-flex items-center gap-0.5 rounded bg-indigo-600 px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-indigo-700"
                @click="startConvertGap(gn)"
              >
                <FilePlus2 class="h-3 w-3" />
                在此新建章节
              </button>
              <button
                type="button"
                class="rounded border border-amber-300/80 bg-white px-1.5 py-0.5 text-[10px] font-medium text-amber-900 hover:bg-amber-100/60"
                @click="startReplyGap(gn)"
              >
                {{ gn.reply ? '修改回复' : '回复' }}
              </button>
            </div>
          </div>
        </template>

        <!-- Inline Gap Composer BEFORE this row (only when not filtered) -->
        <div
          v-if="!isFiltered && composingGapSlot?.key === `slot-${rowIdx}`"
          class="my-1.5 rounded-lg border border-indigo-300 bg-indigo-50/60 p-2 space-y-1.5"
        >
          <div class="text-[10px] font-semibold text-indigo-800">
            插入章间备注：{{ composingGapSlot.label }}
          </div>
          <textarea
            v-model="composingGapBody"
            rows="2"
            autofocus
            placeholder="填写章间协作说明..."
            class="w-full resize-y rounded border border-indigo-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-indigo-500 focus:outline-none"
          />
          <div class="flex justify-end gap-1.5">
            <button
              type="button"
              class="rounded px-2 py-0.5 text-[10px] text-slate-500 hover:bg-white"
              @click="composingGapSlot = null"
            >
              取消
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-0.5 rounded bg-indigo-600 px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-indigo-700 disabled:opacity-40"
              :disabled="!composingGapBody.trim()"
              @click="submitGapComposer"
            >
              <Check class="h-3 w-3" />
              保存
            </button>
          </div>
        </div>

        <!-- Chapter Node Row -->
        <div
          v-if="matchesSearchAndFilter(row)"
          class="group relative flex items-start gap-1.5 rounded-lg border px-2 py-1.5 text-sm transition-colors cursor-pointer"
          :class="[
            selectedNodeId === row.node.id
              ? 'border-blue-300 bg-blue-50/90 text-blue-950 shadow-2xs'
              : !isNodeIncluded(row.node.id)
                ? 'border-dashed border-slate-200 bg-slate-50/60 text-slate-400'
                : 'border-transparent text-slate-700 hover:border-slate-200 hover:bg-slate-50',
          ]"
          :style="{ marginLeft: `${Math.min(row.depth, 4) * 12}px` }"
          @click="emit('select-node', row.node.id)"
        >
          <!-- Export Include Toggle (shown in exportScopeMode or if excluded) -->
          <button
            v-if="exportScopeMode || !isNodeIncluded(row.node.id)"
            type="button"
            class="mt-0.5 shrink-0 rounded p-0.5 transition-colors"
            :class="isNodeIncluded(row.node.id) ? 'text-blue-600 hover:bg-blue-100' : 'text-slate-400 hover:bg-slate-200'"
            :title="isNodeIncluded(row.node.id) ? '已纳入 Word 导出（点击排除）' : '已排除出 Word 导出（点击恢复）'"
            @click.stop="
              emit('toggle-node-included', {
                nodeId: row.node.id,
                included: !isNodeIncluded(row.node.id),
              })
            "
          >
            <Eye v-if="isNodeIncluded(row.node.id)" class="h-3.5 w-3.5" />
            <EyeOff v-else class="h-3.5 w-3.5" />
          </button>

          <!-- Done / Pending Status Toggle -->
          <button
            type="button"
            class="mt-0.5 shrink-0 transition-colors"
            :class="
              isNodeDone(row.node.id)
                ? 'text-emerald-600 hover:text-emerald-700'
                : 'text-slate-300 hover:text-emerald-500'
            "
            :title="isNodeDone(row.node.id) ? '已完成（点击恢复待处理）' : '点击标记本章已完成'"
            @click.stop="
              emit('toggle-node-done', {
                nodeId: row.node.id,
                done: !isNodeDone(row.node.id),
              })
            "
          >
            <CheckCircle2 v-if="isNodeDone(row.node.id)" class="h-4 w-4" />
            <Circle v-else class="h-4 w-4" />
          </button>

          <!-- Node Type Icon -->
          <span class="mt-0.5 shrink-0">
            <GitBranch v-if="row.node.kind === 'parallel'" class="h-3.5 w-3.5 text-violet-600" />
            <FileText
              v-else-if="row.node.hasFragment"
              class="h-3.5 w-3.5"
              :class="isNodeDone(row.node.id) ? 'text-emerald-500' : 'text-blue-600'"
            />
            <FolderOpen v-else-if="row.hasChildren" class="h-3.5 w-3.5 text-slate-400" />
            <Folder v-else class="h-3.5 w-3.5 text-slate-400" />
          </span>

          <!-- Title, Badges & Tags -->
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1">
              <span
                class="truncate text-[13px]"
                :class="[
                  selectedNodeId === row.node.id ? 'font-semibold text-blue-950' : 'font-medium',
                  isNodeDone(row.node.id) ? 'text-slate-500' : '',
                  !isNodeIncluded(row.node.id) ? 'line-through' : '',
                ]"
              >
                {{ row.node.title }}
              </span>

              <span
                v-if="row.node.layoutColumns === 2"
                class="shrink-0 rounded bg-indigo-50 px-1 py-0 text-[9px] leading-4 font-semibold text-indigo-700 ring-1 ring-indigo-200/80"
                title="该章节已预设 Word 两栏排版"
              >
                两栏
              </span>

              <span
                v-if="(row.node.availableLangs?.length ?? 0) > 0 && !row.node.hasFragment"
                class="shrink-0 rounded bg-amber-50 px-1 py-0 text-[9px] leading-4 font-semibold text-amber-700 ring-1 ring-amber-200"
                :title="`该章节暂缺「${activeLangShort}」正文`"
              >
                缺{{ activeLangShort }}
              </span>
              <span
                v-else-if="(row.node.availableLangs?.length ?? 0) > 1"
                class="inline-flex shrink-0 items-center gap-0.5"
              >
                <span
                  v-for="code in (row.node.availableLangs ?? []).slice(0, 3)"
                  :key="code"
                  class="rounded-sm px-1 py-0 text-[9px] leading-4 font-semibold"
                  :class="code === (activeLang ?? 'zh') ? 'bg-blue-100 text-blue-700' : 'bg-slate-100 text-slate-500'"
                >
                  {{ langLabelMap.get(code) ?? code.toUpperCase() }}
                </span>
              </span>

              <span
                v-if="!isNodeIncluded(row.node.id)"
                class="shrink-0 rounded bg-slate-200 px-1 py-0.2 text-[9px] text-slate-600"
              >
                不导出
              </span>

              <!-- Chapter Notes Badge -->
              <span
                v-if="(chapterNotesByNode.get(row.node.id)?.length ?? 0) > 0"
                class="inline-flex shrink-0 items-center gap-0.5 rounded px-1 py-0.2 text-[10px] font-semibold"
                :class="
                  chapterNotesByNode.get(row.node.id)!.some((n) => n.status === 'pending')
                    ? 'bg-amber-100 text-amber-800'
                    : 'bg-emerald-100 text-emerald-700'
                "
                :title="`本章有 ${chapterNotesByNode.get(row.node.id)!.length} 条备注`"
              >
                <MessageSquareText class="h-2.5 w-2.5" />
                {{ chapterNotesByNode.get(row.node.id)!.length }}
              </span>

              <!-- Decouple / Stale Badges -->
              <span
                v-if="row.node.hasFragment && row.node.globalDecoupled"
                class="shrink-0 rounded bg-orange-100 px-1 py-0.2 text-[9px] font-medium text-orange-800"
              >
                解耦
              </span>
              <span
                v-if="row.node.staleBindingCount > 0"
                class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-100 px-1 py-0.2 text-[9px] font-medium text-amber-800"
              >
                <AlertTriangle class="h-2.5 w-2.5" />
                {{ row.node.staleBindingCount }}
              </span>
            </div>

            <!-- Tags -->
            <div v-if="row.node.tags.length > 0" class="mt-0.5 flex flex-wrap items-center gap-1">
              <span
                v-for="tag in row.node.tags"
                :key="tag"
                class="inline-flex max-w-[90px] items-center rounded px-1 py-0.2 text-[10px] font-medium ring-1"
                :class="tagBadgeStyle(tag, false)"
              >
                <span class="truncate">{{ tag }}</span>
              </span>
            </div>
          </div>

          <!-- Hover Quick Actions -->
          <div
            class="hidden shrink-0 items-center gap-0.5 rounded bg-white/95 p-0.5 shadow-xs ring-1 ring-slate-200 group-hover:flex"
            @click.stop
          >
            <button
              v-if="!isFiltered"
              type="button"
              class="rounded p-0.5 text-amber-600 hover:bg-amber-50"
              title="在此章前插入章间备注"
              @click="openGapComposer(rowIdx)"
            >
              <MessageSquarePlus class="h-3 w-3" />
            </button>
            <button
              type="button"
              class="rounded p-0.5 text-slate-500 hover:bg-slate-100 hover:text-blue-600"
              title="新增子章节"
              @click="openNewChapter(row.node.id)"
            >
              <Plus class="h-3 w-3" />
            </button>
            <button
              type="button"
              class="rounded p-0.5 text-slate-500 hover:bg-slate-100 hover:text-slate-800"
              title="编辑标题与标签"
              @click="openEditNode(row.node)"
            >
              <Pencil class="h-3 w-3" />
            </button>
            <button
              v-if="row.siblingIndex > 0"
              type="button"
              class="rounded p-0.5 text-slate-500 hover:bg-slate-100"
              title="上移"
              @click="moveSibling(row, -1)"
            >
              <ArrowUp class="h-3 w-3" />
            </button>
            <button
              v-if="row.siblingIndex < row.siblingCount - 1"
              type="button"
              class="rounded p-0.5 text-slate-500 hover:bg-slate-100"
              title="下移"
              @click="moveSibling(row, 1)"
            >
              <ArrowDown class="h-3 w-3" />
            </button>
            <button
              type="button"
              class="rounded p-0.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
              title="删除此章"
              @click="emit('delete-node', row.node)"
            >
              <Trash2 class="h-3 w-3" />
            </button>
          </div>
        </div>
      </template>

      <!-- Trailing Gap Notes (after last chapter) -->
      <template v-for="gn in (gapNotesBySlotIndex.buckets.get(flatRows.length) ?? []).filter(gapMatchesFilter)" :key="gn.id">
        <div
          class="my-1.5 rounded-lg border p-2 text-xs"
          :class="
            gn.status === 'done'
              ? 'border-emerald-200 bg-emerald-50/40 text-slate-500'
              : 'border-amber-300 bg-amber-50/90 text-amber-950 shadow-2xs'
          "
        >
          <div class="flex items-start justify-between gap-1.5">
            <span class="inline-flex items-center gap-1 text-[10px] font-bold">
              <MessageSquarePlus class="h-3 w-3 text-amber-600" />
              {{ gn.status === 'done' ? '已完成 · 文末章间备注' : '待处理 · 文末章间备注' }}
            </span>
            <div class="flex items-center gap-0.5">
              <button
                type="button"
                class="rounded p-0.5 hover:bg-white/80"
                @click="emit('update-gap-note', { note: gn, status: gn.status === 'done' ? 'pending' : 'done' })"
              >
                <CheckCircle2 class="h-3.5 w-3.5" :class="gn.status === 'done' ? 'text-emerald-600' : 'text-amber-600'" />
              </button>
              <button
                type="button"
                class="rounded p-0.5 text-slate-400 hover:bg-rose-100 hover:text-rose-600"
                @click="emit('delete-gap-note', gn.id)"
              >
                <Trash2 class="h-3 w-3" />
              </button>
            </div>
          </div>
          <p class="mt-1 whitespace-pre-wrap text-[11px] leading-relaxed">{{ gn.body }}</p>
          <div v-if="convertingGapId === gn.id" class="mt-2 space-y-1.5 rounded border border-indigo-200 bg-white p-2">
            <input
              v-model="convertingGapTitle"
              type="text"
              autofocus
              placeholder="输入新章节标题..."
              class="w-full rounded border border-indigo-300 px-2 py-1 text-xs"
              @keydown.enter.prevent="submitConvertGap(gn.id)"
            />
            <div class="flex justify-end gap-1">
              <button type="button" class="rounded px-2 py-0.5 text-[10px] text-slate-500" @click="convertingGapId = null">取消</button>
              <button
                type="button"
                class="rounded bg-indigo-600 px-2 py-0.5 text-[10px] font-semibold text-white"
                :disabled="!convertingGapTitle.trim()"
                @click="submitConvertGap(gn.id)"
              >
                创建
              </button>
            </div>
          </div>
          <div v-else class="mt-1.5">
            <button
              type="button"
              class="inline-flex items-center gap-0.5 rounded bg-indigo-600 px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-indigo-700"
              @click="startConvertGap(gn)"
            >
              <FilePlus2 class="h-3 w-3" />
              在此新建章节
            </button>
          </div>
        </div>
      </template>

      <!-- Trailing Composer -->
      <div
        v-if="!isFiltered && composingGapSlot?.key === `slot-${flatRows.length}`"
        class="my-1.5 rounded-lg border border-indigo-300 bg-indigo-50/60 p-2 space-y-1.5"
      >
        <div class="text-[10px] font-semibold text-indigo-800">在末尾追加章间备注</div>
        <textarea
          v-model="composingGapBody"
          rows="2"
          autofocus
          placeholder="填写章间协作说明..."
          class="w-full resize-y rounded border border-indigo-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-indigo-500 focus:outline-none"
        />
        <div class="flex justify-end gap-1.5">
          <button type="button" class="rounded px-2 py-0.5 text-[10px] text-slate-500" @click="composingGapSlot = null">取消</button>
          <button
            type="button"
            class="rounded bg-indigo-600 px-2 py-0.5 text-[10px] font-semibold text-white"
            :disabled="!composingGapBody.trim()"
            @click="submitGapComposer"
          >
            保存
          </button>
        </div>
      </div>

      <!-- Quick Button to append gap note at end -->
      <div v-if="!isFiltered" class="pt-1 text-center">
        <button
          type="button"
          class="inline-flex items-center gap-1 rounded-full border border-dashed border-slate-300 px-2.5 py-0.5 text-[10px] font-medium text-slate-500 hover:border-amber-400 hover:bg-amber-50 hover:text-amber-800"
          @click="openGapComposer(flatRows.length)"
        >
          <MessageSquarePlus class="h-3 w-3" />
          在末尾增加章间备注
        </button>
      </div>

      <!-- Unanchored / Orphaned Notes Safety Area (never silently lost!) -->
      <div
        v-if="gapNotesBySlotIndex.unanchored.length > 0 || orphanedChapterNotes.length > 0"
        class="mt-3 rounded-lg border border-rose-200 bg-rose-50/70 p-2 space-y-1.5"
      >
        <div class="text-[10px] font-bold text-rose-800">
          待定位备注（关联章节已删除，已安全保留）
        </div>
        <div
          v-for="note in [...gapNotesBySlotIndex.unanchored, ...orphanedChapterNotes]"
          :key="note.id"
          class="flex items-start justify-between gap-1.5 rounded bg-white p-1.5 text-[11px] text-slate-700"
        >
          <span class="whitespace-pre-wrap">{{ note.body }}</span>
          <button
            type="button"
            class="shrink-0 text-slate-400 hover:text-rose-600"
            @click="emit('delete-gap-note', note.id)"
          >
            <Trash2 class="h-3 w-3" />
          </button>
        </div>
      </div>
    </div>

    <!-- Node Metadata / Tag Edit Modal -->
    <div
      v-if="editingNode"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
      @click.self="editingNode = null"
    >
      <div class="w-full max-w-sm rounded-xl border border-slate-200 bg-white shadow-xl overflow-hidden">
        <div class="flex items-center justify-between border-b border-slate-100 px-4 py-3">
          <div class="flex items-center gap-1.5 text-sm font-bold text-slate-900">
            <Tag class="h-4 w-4 text-blue-600" />
            编辑章节标题与标签
          </div>
          <button type="button" class="text-slate-400 hover:text-slate-600" @click="editingNode = null">
            <X class="h-4 w-4" />
          </button>
        </div>
        <div class="p-4 space-y-3 text-xs">
          <div>
            <label class="mb-1 block font-medium text-slate-700">章节标题</label>
            <input
              v-model="editTitle"
              type="text"
              class="w-full rounded-md border border-slate-300 px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
            />
          </div>
          <div>
            <label class="mb-1 block font-medium text-slate-700">标签（逗号/空格/换行分隔）</label>
            <input
              v-model="editTags"
              type="text"
              placeholder="例如：液压, 必选, 新机型"
              class="w-full rounded-md border border-slate-300 px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
            />
          </div>
          <div>
            <label class="mb-1 block font-medium text-slate-700">章节适用条件说明（来自模板）</label>
            <input
              v-model="editConditionNote"
              type="text"
              class="w-full rounded-md border border-slate-300 px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
            />
          </div>
        </div>
        <div class="flex justify-end gap-2 border-t border-slate-100 bg-slate-50 px-4 py-2.5">
          <button
            type="button"
            class="rounded-md border border-slate-200 bg-white px-3 py-1.5 text-xs text-slate-600 hover:bg-slate-100"
            @click="editingNode = null"
          >
            取消
          </button>
          <button
            type="button"
            class="rounded-md bg-blue-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-blue-700 disabled:opacity-40"
            :disabled="!editTitle.trim()"
            @click="submitEditNode"
          >
            保存修改
          </button>
        </div>
      </div>
    </div>
  </aside>
</template>
