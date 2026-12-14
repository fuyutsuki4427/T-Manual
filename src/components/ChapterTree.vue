<script setup lang="ts">
import { computed, reactive, ref } from 'vue';
import {
  FolderPlus,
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

const searchQuery = ref('');
const filterMode = ref<'all' | 'with_fragment' | 'stale'>('all');
const expandedIds = reactive(new Set<number>());
const selectMode = ref(false);
const checkedIds = reactive(new Set<number>());
const draggedNodeId = ref<number | null>(null);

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
  const extra = node.children.length > 0 ? `及其下全部 ${node.children.length} 个子章节` : '';
  if (window.confirm(`确定要删除章节「${node.title}」${extra}吗？此操作不可撤销。`)) {
    emit('delete-node', node.id);
  }
}

function handleDrop(payload: { sourceId: number; targetNode: TreeNode; position: 'before' | 'inside' | 'after' }) {
  draggedNodeId.value = null;
  const { sourceId, targetNode, position } = payload;
  if (sourceId === targetNode.id) return;

  if (position === 'inside') {
    expandedIds.add(targetNode.id);
    emit('move-node', {
      id: sourceId,
      newParentId: targetNode.id,
      newSortOrder: targetNode.children.length,
    });
  } else {
    const siblings = props.nodes
      .filter((n) => n.parentId === targetNode.parentId && n.id !== sourceId)
      .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
    const idx = siblings.findIndex((n) => n.id === targetNode.id);
    const newOrder = position === 'before' ? Math.max(0, idx) : idx + 1;
    emit('move-node', {
      id: sourceId,
      newParentId: targetNode.parentId,
      newSortOrder: newOrder,
    });
  }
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
    <div class="flex-1 overflow-y-auto p-2 space-y-0.5" @dragend="draggedNodeId = null">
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
        :dragged-node-id="draggedNodeId"
        @select="emit('select', $event)"
        @toggle-expand="toggleExpand"
        @toggle-check="toggleCheck"
        @add-child="openCreateModal"
        @edit-node="openEditModal"
        @duplicate-node="handleDuplicate"
        @delete-node="handleDelete"
        @drag-start="draggedNodeId = $event"
        @drop-node="handleDrop"
      />
    </div>

    <!-- Footer Hint -->
    <div class="border-t border-slate-100 px-3 py-2 text-[11px] text-slate-400">
      支持拖拽排序或拖入其他章节成为子标题
    </div>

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
