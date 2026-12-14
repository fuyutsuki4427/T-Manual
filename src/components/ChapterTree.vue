<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref } from 'vue';
import {
  FolderPlus,
  GripVertical,
  ListChecks,
  Search,
  X,
} from 'lucide-vue-next';
import type { CreateNodeInput, NodeSummary, TreeNode, UpdateNodeInput } from '../types/api';
import TreeNodeItem from './TreeNodeItem.vue';

const props = defineProps<{
  nodes: NodeSummary[];
  selectedNodeId: number | null;
}>();

const emit = defineEmits<{
  (e: 'select', id: number): void;
  (e: 'create-node', input: CreateNodeInput): void;
  (e: 'update-node', input: UpdateNodeInput): void;
  (e: 'move-node', payload: { id: number; newParentId: number | null; newSortOrder: number }): void;
  (e: 'duplicate-node', id: number, includeChildren: boolean): void;
  (e: 'delete-node', id: number): void;
  (e: 'enqueue-nodes', nodeIds: number[]): void;
}>();

const LONG_PRESS_MS = 250;
const MOVE_CANCEL_PX = 6;
const AUTO_EXPAND_MS = 550;

const searchQuery = ref('');
const filterMode = ref<'all' | 'with_fragment' | 'stale'>('all');
const expandedIds = reactive(new Set<number>());
const selectMode = ref(false);
const checkedIds = reactive(new Set<number>());
const treeScrollRef = ref<HTMLElement | null>(null);

// Long-press pointer drag state
type DropTarget =
  | { type: 'node'; targetId: number; targetTitle: string; position: 'before' | 'inside' | 'after' }
  | { type: 'root-end' };

const pressingNodeId = ref<number | null>(null);
const dragState = reactive({
  active: false,
  sourceId: null as number | null,
  sourceTitle: '',
  pointerX: 0,
  pointerY: 0,
});
const dropTarget = ref<DropTarget | null>(null);

let pressStartX = 0;
let pressStartY = 0;
let pressCandidate: TreeNode | null = null;
let longPressTimer: ReturnType<typeof setTimeout> | null = null;
let autoExpandTimer: ReturnType<typeof setTimeout> | null = null;
let autoExpandNodeId: number | null = null;
let autoScrollRaf: number | null = null;
let blockedTargetIds = new Set<number>();
let suppressedClickUntil = 0;

// Node editor modal state
const modalOpen = ref(false);
const modalMode = ref<'create' | 'edit'>('create');
const modalForm = reactive({
  id: 0,
  parentId: null as number | null,
  title: '',
  conditionNote: '',
  tagsText: '',
});

const nodeById = computed(() => {
  const map = new Map<number, NodeSummary>();
  for (const n of props.nodes) map.set(n.id, n);
  return map;
});

const childrenCountById = computed(() => {
  const counts = new Map<number, number>();
  for (const n of props.nodes) {
    if (n.parentId !== null) {
      counts.set(n.parentId, (counts.get(n.parentId) ?? 0) + 1);
    }
  }
  return counts;
});

// Build nested tree from flat nodes
const treeRoots = computed<TreeNode[]>(() => {
  const map = new Map<number, TreeNode>();
  const sorted = [...props.nodes].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  for (const n of sorted) {
    map.set(n.id, { ...n, children: [] });
  }
  const roots: TreeNode[] = [];
  for (const n of sorted) {
    const item = map.get(n.id)!;
    if (n.parentId !== null && map.has(n.parentId)) {
      map.get(n.parentId)!.children.push(item);
    } else {
      roots.push(item);
    }
  }
  return roots;
});

function matchesFilter(node: TreeNode, q: string): boolean {
  const passesMode =
    filterMode.value === 'all' ||
    (filterMode.value === 'with_fragment' && node.hasFragment) ||
    (filterMode.value === 'stale' && node.staleBindingCount > 0);
  if (!passesMode) return false;
  if (!q) return true;
  const hay = `${node.title} ${node.conditionNote} ${node.tags.join(' ')} ${node.plainPreview}`.toLowerCase();
  return hay.includes(q);
}

function filterTree(items: TreeNode[], q: string): TreeNode[] {
  const out: TreeNode[] = [];
  for (const item of items) {
    const filteredChildren = filterTree(item.children, q);
    if (matchesFilter(item, q) || filteredChildren.length > 0) {
      out.push({ ...item, children: filteredChildren });
      if (q || filterMode.value !== 'all') {
        expandedIds.add(item.id);
      }
    }
  }
  return out;
}

const visibleTree = computed(() => filterTree(treeRoots.value, searchQuery.value.trim().toLowerCase()));

const dropTargetNodeId = computed(() =>
  dropTarget.value?.type === 'node' ? dropTarget.value.targetId : null
);
const dropTargetPosition = computed(() =>
  dropTarget.value?.type === 'node' ? dropTarget.value.position : null
);

const dragHintText = computed(() => {
  if (!dropTarget.value) return '拖至左侧章节目录松手放置（Esc 取消）';
  if (dropTarget.value.type === 'root-end') return '移至根目录末尾';
  const name = dropTarget.value.targetTitle;
  if (dropTarget.value.position === 'before') return `插到「${name}」上方`;
  if (dropTarget.value.position === 'after') return `插到「${name}」下方`;
  return `放入「${name}」作为子章节`;
});

function collectSubtreeIds(rootId: number): Set<number> {
  const blocked = new Set<number>([rootId]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const n of props.nodes) {
      if (n.parentId !== null && blocked.has(n.parentId) && !blocked.has(n.id)) {
        blocked.add(n.id);
        changed = true;
      }
    }
  }
  return blocked;
}

function clearAutoExpand() {
  if (autoExpandTimer !== null) {
    clearTimeout(autoExpandTimer);
    autoExpandTimer = null;
  }
  autoExpandNodeId = null;
}

function scheduleAutoExpand(nodeId: number) {
  if (autoExpandNodeId === nodeId) return;
  clearAutoExpand();
  if ((childrenCountById.value.get(nodeId) ?? 0) === 0 || expandedIds.has(nodeId)) return;
  autoExpandNodeId = nodeId;
  autoExpandTimer = setTimeout(() => {
    expandedIds.add(nodeId);
    autoExpandTimer = null;
    autoExpandNodeId = null;
  }, AUTO_EXPAND_MS);
}

function stopAutoScroll() {
  if (autoScrollRaf !== null) {
    cancelAnimationFrame(autoScrollRaf);
    autoScrollRaf = null;
  }
}

function runAutoScrollLoop() {
  stopAutoScroll();
  const step = () => {
    if (!dragState.active) {
      autoScrollRaf = null;
      return;
    }
    const el = treeScrollRef.value;
    if (el) {
      const rect = el.getBoundingClientRect();
      const edge = 36;
      if (
        dragState.pointerX >= rect.left - 24 &&
        dragState.pointerX <= rect.right + 24 &&
        dragState.pointerY >= rect.top - 16 &&
        dragState.pointerY <= rect.bottom + 24
      ) {
        if (dragState.pointerY < rect.top + edge) {
          const factor = Math.max(0.2, (rect.top + edge - dragState.pointerY) / edge);
          el.scrollTop -= Math.ceil(7 * factor);
          updateDropTarget(dragState.pointerX, dragState.pointerY);
        } else if (dragState.pointerY > rect.bottom - edge) {
          const factor = Math.max(0.2, (dragState.pointerY - (rect.bottom - edge)) / edge);
          el.scrollTop += Math.ceil(7 * factor);
          updateDropTarget(dragState.pointerX, dragState.pointerY);
        }
      }
    }
    autoScrollRaf = requestAnimationFrame(step);
  };
  autoScrollRaf = requestAnimationFrame(step);
}

function updateDropTarget(clientX: number, clientY: number) {
  const container = treeScrollRef.value;
  if (!container) {
    dropTarget.value = null;
    clearAutoExpand();
    return;
  }
  const cRect = container.getBoundingClientRect();
  if (
    clientX < cRect.left - 24 ||
    clientX > cRect.right + 24 ||
    clientY < cRect.top - 16 ||
    clientY > cRect.bottom + 24
  ) {
    dropTarget.value = null;
    clearAutoExpand();
    return;
  }

  const rows = Array.from(container.querySelectorAll<HTMLElement>('[data-tree-row-id]'));
  if (rows.length === 0) {
    dropTarget.value = null;
    clearAutoExpand();
    return;
  }

  let matchedRow: HTMLElement | null = null;
  let matchedRect: DOMRect | null = null;
  for (const row of rows) {
    const r = row.getBoundingClientRect();
    if (clientY >= r.top && clientY <= r.bottom) {
      matchedRow = row;
      matchedRect = r;
      break;
    }
  }

  if (matchedRow && matchedRect) {
    const rowId = Number(matchedRow.dataset.treeRowId);
    const targetNode = nodeById.value.get(rowId);
    if (!targetNode || blockedTargetIds.has(rowId)) {
      dropTarget.value = null;
      clearAutoExpand();
      return;
    }

    const ratio = (clientY - matchedRect.top) / Math.max(matchedRect.height, 1);
    let position: 'before' | 'inside' | 'after';
    if (ratio < 0.28) {
      position = 'before';
      clearAutoExpand();
    } else if (ratio > 0.72) {
      position = 'after';
      clearAutoExpand();
    } else {
      position = 'inside';
      scheduleAutoExpand(rowId);
    }

    dropTarget.value = {
      type: 'node',
      targetId: rowId,
      targetTitle: targetNode.title,
      position,
    };
    return;
  }

  clearAutoExpand();
  const firstRow = rows[0];
  const lastRow = rows[rows.length - 1];
  const firstRect = firstRow.getBoundingClientRect();
  const lastRect = lastRow.getBoundingClientRect();

  if (clientY < firstRect.top) {
    const firstId = Number(firstRow.dataset.treeRowId);
    const firstNode = nodeById.value.get(firstId);
    if (firstNode && !blockedTargetIds.has(firstId)) {
      dropTarget.value = {
        type: 'node',
        targetId: firstId,
        targetTitle: firstNode.title,
        position: 'before',
      };
      return;
    }
  } else if (clientY > lastRect.bottom) {
    dropTarget.value = { type: 'root-end' };
    return;
  }

  dropTarget.value = null;
}

function cleanupPointerDrag() {
  if (longPressTimer !== null) {
    clearTimeout(longPressTimer);
    longPressTimer = null;
  }
  clearAutoExpand();
  stopAutoScroll();
  pressingNodeId.value = null;
  pressCandidate = null;
  dragState.active = false;
  dragState.sourceId = null;
  dragState.sourceTitle = '';
  dropTarget.value = null;
  blockedTargetIds = new Set();
  document.body.classList.remove('select-none', 'cursor-grabbing');
  window.removeEventListener('pointermove', onWindowPointerMove);
  window.removeEventListener('pointerup', onWindowPointerUp);
  window.removeEventListener('pointercancel', onWindowPointerCancel);
  window.removeEventListener('keydown', onWindowKeyDown);
}

function commitDrop() {
  const sourceId = dragState.sourceId;
  const target = dropTarget.value;
  if (sourceId === null || !target) return;

  if (target.type === 'root-end') {
    const rootSiblings = props.nodes
      .filter((n) => n.parentId === null && n.id !== sourceId)
      .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
    emit('move-node', {
      id: sourceId,
      newParentId: null,
      newSortOrder: rootSiblings.length,
    });
    return;
  }

  const targetNode = nodeById.value.get(target.targetId);
  if (!targetNode || sourceId === targetNode.id || blockedTargetIds.has(targetNode.id)) return;

  if (target.position === 'inside') {
    expandedIds.add(targetNode.id);
    const childCount = props.nodes.filter(
      (n) => n.parentId === targetNode.id && n.id !== sourceId
    ).length;
    emit('move-node', {
      id: sourceId,
      newParentId: targetNode.id,
      newSortOrder: childCount,
    });
  } else {
    const siblings = props.nodes
      .filter((n) => n.parentId === targetNode.parentId && n.id !== sourceId)
      .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
    const idx = siblings.findIndex((n) => n.id === targetNode.id);
    const newOrder = target.position === 'before' ? Math.max(0, idx) : idx + 1;
    emit('move-node', {
      id: sourceId,
      newParentId: targetNode.parentId,
      newSortOrder: newOrder,
    });
  }
}

function onWindowPointerMove(e: PointerEvent) {
  if (!dragState.active) {
    const dist = Math.hypot(e.clientX - pressStartX, e.clientY - pressStartY);
    if (dist > MOVE_CANCEL_PX) {
      cleanupPointerDrag();
    }
    return;
  }
  e.preventDefault();
  dragState.pointerX = e.clientX;
  dragState.pointerY = e.clientY;
  updateDropTarget(e.clientX, e.clientY);
}

function onWindowPointerUp() {
  if (dragState.active) {
    suppressedClickUntil = Date.now() + 260;
    commitDrop();
  }
  cleanupPointerDrag();
}

function onWindowPointerCancel() {
  if (dragState.active) {
    suppressedClickUntil = Date.now() + 260;
  }
  cleanupPointerDrag();
}

function onWindowKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape' && (dragState.active || pressingNodeId.value !== null)) {
    e.preventDefault();
    if (dragState.active) {
      suppressedClickUntil = Date.now() + 260;
    }
    cleanupPointerDrag();
  }
}

function handleRowPointerDown(payload: { node: TreeNode; event: PointerEvent }) {
  if (modalOpen.value) return;
  cleanupPointerDrag();
  const { node, event } = payload;
  pressCandidate = node;
  pressStartX = event.clientX;
  pressStartY = event.clientY;
  pressingNodeId.value = node.id;

  window.addEventListener('pointermove', onWindowPointerMove, { passive: false });
  window.addEventListener('pointerup', onWindowPointerUp);
  window.addEventListener('pointercancel', onWindowPointerCancel);
  window.addEventListener('keydown', onWindowKeyDown);

  longPressTimer = setTimeout(() => {
    if (!pressCandidate) return;
    longPressTimer = null;
    dragState.active = true;
    dragState.sourceId = pressCandidate.id;
    dragState.sourceTitle = pressCandidate.title;
    dragState.pointerX = pressStartX;
    dragState.pointerY = pressStartY;
    blockedTargetIds = collectSubtreeIds(pressCandidate.id);
    document.body.classList.add('select-none', 'cursor-grabbing');
    updateDropTarget(pressStartX, pressStartY);
    runAutoScrollLoop();
  }, LONG_PRESS_MS);
}

onBeforeUnmount(() => {
  cleanupPointerDrag();
});

function handleSelectNode(id: number) {
  if (Date.now() < suppressedClickUntil || dragState.active) return;
  emit('select', id);
}

function toggleExpand(id: number) {
  if (expandedIds.has(id)) expandedIds.delete(id);
  else expandedIds.add(id);
}

function toggleCheck(id: number) {
  if (checkedIds.has(id)) checkedIds.delete(id);
  else checkedIds.add(id);
}

function openCreateModal(parentId: number | null) {
  modalMode.value = 'create';
  modalForm.id = 0;
  modalForm.parentId = parentId;
  modalForm.title = '';
  modalForm.conditionNote = '';
  modalForm.tagsText = '';
  modalOpen.value = true;
}

function openEditModal(node: TreeNode) {
  modalMode.value = 'edit';
  modalForm.id = node.id;
  modalForm.parentId = node.parentId;
  modalForm.title = node.title;
  modalForm.conditionNote = node.conditionNote;
  modalForm.tagsText = node.tags.join(', ');
  modalOpen.value = true;
}

function submitModal() {
  const title = modalForm.title.trim();
  if (!title) return;
  const tags = modalForm.tagsText
    .split(/[,，\s]+/)
    .map((t) => t.trim())
    .filter(Boolean);

  if (modalMode.value === 'create') {
    if (modalForm.parentId !== null) expandedIds.add(modalForm.parentId);
    emit('create-node', {
      parentId: modalForm.parentId,
      title,
      conditionNote: modalForm.conditionNote.trim(),
      tags,
    });
  } else {
    emit('update-node', {
      id: modalForm.id,
      title,
      conditionNote: modalForm.conditionNote.trim(),
      tags,
    });
  }
  modalOpen.value = false;
}

function handleDuplicate(node: TreeNode) {
  const hasChildren = node.children.length > 0;
  emit('duplicate-node', node.id, hasChildren);
}

function handleDelete(node: TreeNode) {
  emit('delete-node', node.id);
}

function enqueueSelected() {
  // Collect checked IDs in tree traversal order!
  const ordered: number[] = [];
  function walk(list: TreeNode[]) {
    for (const n of list) {
      if (checkedIds.has(n.id) && n.hasFragment) ordered.push(n.id);
      walk(n.children);
    }
  }
  walk(treeRoots.value);
  if (ordered.length > 0) {
    emit('enqueue-nodes', ordered);
    checkedIds.clear();
    selectMode.value = false;
  }
}

function expandAll() {
  for (const n of props.nodes) expandedIds.add(n.id);
}

defineExpose({ expandAll });
</script>

<template>
  <aside class="flex h-full w-76 shrink-0 flex-col border-r border-slate-200 bg-white">
    <!-- Top Controls -->
    <div class="border-b border-slate-200 p-3 space-y-2.5">
      <div class="flex items-center justify-between">
        <h2 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
          章节模板目录 ({{ nodes.length }})
        </h2>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded px-2 py-1 text-xs font-medium transition-colors"
            :class="selectMode ? 'bg-blue-600 text-white' : 'text-slate-600 hover:bg-slate-100'"
            title="批量勾选章节加入按序复制队列"
            @click="selectMode = !selectMode; if (!selectMode) checkedIds.clear()"
          >
            <ListChecks class="h-3.5 w-3.5" />
            多选
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded bg-blue-600 px-2 py-1 text-xs font-medium text-white hover:bg-blue-700"
            @click="openCreateModal(null)"
          >
            <FolderPlus class="h-3.5 w-3.5" />
            新建章
          </button>
        </div>
      </div>

      <!-- Search -->
      <div class="relative">
        <Search class="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
        <input
          v-model="searchQuery"
          type="text"
          placeholder="搜索章节、机型条件、正文..."
          class="w-full rounded-md border border-slate-200 bg-slate-50 py-1.5 pl-8 pr-7 text-xs text-slate-800 placeholder-slate-400 focus:border-blue-500 focus:bg-white focus:outline-none"
        />
        <button
          v-if="searchQuery"
          type="button"
          class="absolute right-2 top-2 text-slate-400 hover:text-slate-600"
          @click="searchQuery = ''"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>

      <!-- Quick filter pills -->
      <div class="flex items-center gap-1 text-[11px]">
        <button
          type="button"
          class="rounded px-2 py-0.5 transition-colors"
          :class="filterMode === 'all' ? 'bg-slate-800 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
          @click="filterMode = 'all'"
        >
          全部
        </button>
        <button
          type="button"
          class="rounded px-2 py-0.5 transition-colors"
          :class="filterMode === 'with_fragment' ? 'bg-emerald-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
          @click="filterMode = 'with_fragment'"
        >
          已有片段
        </button>
        <button
          type="button"
          class="rounded px-2 py-0.5 transition-colors"
          :class="filterMode === 'stale' ? 'bg-amber-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
          @click="filterMode = 'stale'"
        >
          需重新确认
        </button>
      </div>
    </div>

    <!-- Multi-select action bar -->
    <div
      v-if="selectMode"
      class="flex items-center justify-between border-b border-blue-100 bg-blue-50/70 px-3 py-2 text-xs text-blue-900"
    >
      <span>已勾选 {{ checkedIds.size }} 个片段</span>
      <button
        type="button"
        class="rounded bg-blue-600 px-2.5 py-1 font-medium text-white hover:bg-blue-700 disabled:opacity-40"
        :disabled="checkedIds.size === 0"
        @click="enqueueSelected"
      >
        加入复制队列
      </button>
    </div>

    <!-- Tree List -->
    <div ref="treeScrollRef" class="flex-1 overflow-y-auto p-2 space-y-0.5">
      <div
        v-if="visibleTree.length === 0"
        class="flex flex-col items-center justify-center py-14 text-center text-xs text-slate-400"
      >
        <p class="mb-2">暂无匹配的章节模板</p>
        <button
          v-if="nodes.length === 0"
          type="button"
          class="rounded-md bg-blue-600 px-3 py-1.5 text-white hover:bg-blue-700"
          @click="openCreateModal(null)"
        >
          + 创建第一个章节
        </button>
      </div>
      <TreeNodeItem
        v-for="root in visibleTree"
        :key="root.id"
        :node="root"
        :depth="0"
        :selected-node-id="selectedNodeId"
        :expanded-ids="expandedIds"
        :select-mode="selectMode"
        :checked-ids="checkedIds"
        :pressing-node-id="pressingNodeId"
        :dragged-node-id="dragState.active ? dragState.sourceId : null"
        :drop-target-node-id="dropTargetNodeId"
        :drop-target-position="dropTargetPosition"
        @select="handleSelectNode"
        @toggle-expand="toggleExpand"
        @toggle-check="toggleCheck"
        @add-child="openCreateModal"
        @edit-node="openEditModal"
        @duplicate-node="handleDuplicate"
        @delete-node="handleDelete"
        @row-pointer-down="handleRowPointerDown"
      />

      <!-- Root-level drop target hint at list bottom -->
      <div
        v-if="dragState.active && visibleTree.length > 0"
        class="mt-2 rounded-md border border-dashed px-2.5 py-2 text-center text-[11px] transition-colors"
        :class="
          dropTarget?.type === 'root-end'
            ? 'border-blue-500 bg-blue-50 font-medium text-blue-700'
            : 'border-slate-200 text-slate-400'
        "
      >
        {{ dropTarget?.type === 'root-end' ? '松手移至根目录末尾' : '拖到此处可移至根目录末尾' }}
      </div>
    </div>

    <!-- Footer Hint -->
    <div class="border-t border-slate-100 px-3 py-2 text-[11px] text-slate-400">
      长按章节可拖拽排序，或拖入其他章节成为子标题
    </div>

    <!-- Floating Drag Ghost -->
    <Teleport to="body">
      <div
        v-if="dragState.active"
        class="pointer-events-none fixed z-[60] max-w-xs rounded-lg border border-blue-200 bg-white/95 px-3 py-2 shadow-xl backdrop-blur-xs"
        :style="{ left: `${dragState.pointerX + 14}px`, top: `${dragState.pointerY + 14}px` }"
      >
        <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-900">
          <GripVertical class="h-3.5 w-3.5 shrink-0 text-blue-600" />
          <span class="truncate">{{ dragState.sourceTitle }}</span>
        </div>
        <div class="mt-1 truncate text-[11px] text-blue-600">
          {{ dragHintText }}
        </div>
      </div>
    </Teleport>

    <!-- Create / Edit Node Modal -->
    <div
      v-if="modalOpen"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
      @click.self="modalOpen = false"
    >
      <div class="w-full max-w-md rounded-xl bg-white p-5 shadow-xl ring-1 ring-slate-200">
        <div class="mb-4 flex items-center justify-between">
          <h3 class="text-base font-semibold text-slate-900">
            {{ modalMode === 'create' ? (modalForm.parentId ? '新建子章节' : '新建根章节') : '编辑章节信息' }}
          </h3>
          <button type="button" class="text-slate-400 hover:text-slate-600" @click="modalOpen = false">
            <X class="h-4 w-4" />
          </button>
        </div>

        <form class="space-y-3.5" @submit.prevent="submitModal">
          <div>
            <label class="mb-1 block text-xs font-medium text-slate-700">章节标题 *</label>
            <input
              v-model="modalForm.title"
              type="text"
              required
              autofocus
              placeholder="例如：1.2 电气参数表（水冷高配版）"
              class="w-full rounded-md border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-medium text-slate-700">适用机型 / 条件备注</label>
            <input
              v-model="modalForm.conditionNote"
              type="text"
              placeholder="例如：仅适用于 380V 出口机型"
              class="w-full rounded-md border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none"
            />
          </div>

          <div>
            <label class="mb-1 block text-xs font-medium text-slate-700">标签（逗号或空格分隔）</label>
            <input
              v-model="modalForm.tagsText"
              type="text"
              placeholder="例如：参数表, 高配, 出口"
              class="w-full rounded-md border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none"
            />
          </div>

          <div class="flex justify-end gap-2 pt-2">
            <button
              type="button"
              class="rounded-md border border-slate-200 px-3.5 py-1.5 text-sm text-slate-600 hover:bg-slate-50"
              @click="modalOpen = false"
            >
              取消
            </button>
            <button
              type="submit"
              class="rounded-md bg-blue-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-blue-700"
            >
              {{ modalMode === 'create' ? '创建' : '保存' }}
            </button>
          </div>
        </form>
      </div>
    </div>
  </aside>
</template>
