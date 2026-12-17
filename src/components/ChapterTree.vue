<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import {
  Check,
  ChevronDown,
  ChevronRight,
  Columns2,
  CornerDownRight,
  Eye,
  EyeOff,
  FolderPlus,
  GitBranch,
  GripVertical,
  ListChecks,
  ListTree,
  Pencil,
  Plus,
  Search,
  SlidersHorizontal,
  Tag,
  Trash2,
  X,
} from 'lucide-vue-next';
import type {
  CreateNodeInput,
  LanguageDto,
  LayoutColumns,
  NodeKind,
  NodeSummary,
  TreeNode,
  UpdateNodeInput,
} from '../types/api';
import { normalizeLayoutColumns } from '../utils/wordLayout';
import { normalizeTags, parseTagInput, tagBadgeStyle } from '../utils/tags';
import TreeNodeItem from './TreeNodeItem.vue';

const props = defineProps<{
  nodes: NodeSummary[];
  selectedNodeId: number | null;
  languages?: LanguageDto[];
  activeLang?: string;
}>();

const emit = defineEmits<{
  (e: 'select', id: number): void;
  (e: 'create-node', input: CreateNodeInput): void;
  (e: 'update-node', input: UpdateNodeInput): void;
  (e: 'move-node', payload: { id: number; newParentId: number | null; newSortOrder: number }): void;
  (e: 'duplicate-node', id: number, includeChildren: boolean): void;
  (e: 'delete-node', id: number): void;
  (e: 'enqueue-nodes', nodeIds: number[]): void;
  (e: 'rename-tag', oldTag: string, newTag: string): void;
  (e: 'delete-tag', tag: string): void;
  (e: 'modal-open-change', open: boolean): void;
  (e: 'open-toc-import'): void;
}>();

const LONG_PRESS_MS = 250;
const MOVE_CANCEL_PX = 6;
const AUTO_EXPAND_MS = 550;
const SIDEBAR_TAG_PREFS_KEY = 't-manual:sidebar-tag-prefs:v1';

function loadTagPrefs(): { filterExpanded: boolean; showNodeTags: boolean } {
  try {
    const raw = window.localStorage.getItem(SIDEBAR_TAG_PREFS_KEY);
    if (!raw) return { filterExpanded: false, showNodeTags: true };
    const parsed = JSON.parse(raw) as { filterExpanded?: unknown; showNodeTags?: unknown };
    return {
      filterExpanded: typeof parsed.filterExpanded === 'boolean' ? parsed.filterExpanded : false,
      showNodeTags: typeof parsed.showNodeTags === 'boolean' ? parsed.showNodeTags : true,
    };
  } catch {
    return { filterExpanded: false, showNodeTags: true };
  }
}

const initTagPrefs = loadTagPrefs();
const tagFilterExpanded = ref(initTagPrefs.filterExpanded);
const showNodeTags = ref(initTagPrefs.showNodeTags);

watch([tagFilterExpanded, showNodeTags], ([expanded, show]) => {
  try {
    window.localStorage.setItem(
      SIDEBAR_TAG_PREFS_KEY,
      JSON.stringify({ filterExpanded: expanded, showNodeTags: show })
    );
  } catch {
    // Ignore storage errors
  }
});

const searchQuery = ref('');
const filterMode = ref<'all' | 'with_fragment' | 'missing_lang' | 'parallel' | 'global_affected' | 'decoupled' | 'stale'>('all');
const selectedTags = reactive(new Set<string>());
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
  kind: 'normal' as NodeKind,
  layoutColumns: 1 as LayoutColumns,
  title: '',
  conditionNote: '',
  tags: [] as string[],
  tagDraft: '',
});

// Floating "Create next-level chapter" choice menu
const addMenu = reactive({
  open: false,
  parentId: 0,
  parentTitle: '',
  left: 0,
  top: 0,
});
const addMenuRef = ref<HTMLElement | null>(null);

// Quick chapter tag editor modal state
const tagEditorOpen = ref(false);
const tagEditorNodeId = ref<number | null>(null);
const tagEditorTags = ref<string[]>([]);
const tagEditorDraft = ref('');

// Global custom tag manager modal state
const tagManagerOpen = ref(false);
const renamingTag = ref<string | null>(null);
const renameTagDraft = ref('');

watch(
  [modalOpen, tagEditorOpen, tagManagerOpen],
  ([a, b, c]) => {
    emit('modal-open-change', a || b || c);
  },
  { immediate: true }
);

const nodeById = computed(() => {
  const map = new Map<number, NodeSummary>();
  for (const n of props.nodes) map.set(n.id, n);
  return map;
});

const tagEditorNode = computed(() =>
  tagEditorNodeId.value !== null ? (nodeById.value.get(tagEditorNodeId.value) ?? null) : null
);

const allTagStats = computed(() => {
  const counts = new Map<string, number>();
  for (const n of props.nodes) {
    for (const raw of n.tags) {
      const tag = raw.trim();
      if (!tag) continue;
      counts.set(tag, (counts.get(tag) ?? 0) + 1);
    }
  }
  return Array.from(counts.entries())
    .map(([name, count]) => ({ name, count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name, 'zh-CN'));
});

watch(allTagStats, (stats) => {
  const valid = new Set(stats.map((s) => s.name));
  for (const tag of Array.from(selectedTags)) {
    if (!valid.has(tag)) selectedTags.delete(tag);
  }
  if (renamingTag.value && !valid.has(renamingTag.value)) {
    renamingTag.value = null;
    renameTagDraft.value = '';
  }
});

const hasActiveFilters = computed(
  () => Boolean(searchQuery.value.trim()) || filterMode.value !== 'all' || selectedTags.size > 0
);

const parallelNodesCount = computed(
  () => props.nodes.filter((n) => n.kind === 'parallel').length
);
const activeLangShortLabel = computed(() => {
  const code = props.activeLang ?? 'zh';
  return props.languages?.find((l) => l.code === code)?.shortLabel ?? code.toUpperCase();
});
const missingActiveLangCount = computed(
  () => props.nodes.filter((n) => (n.availableLangs?.length ?? 0) > 0 && !n.hasFragment).length
);
const globalAffectedNodesCount = computed(
  () => props.nodes.filter((n) => n.hasFragment && !n.globalDecoupled && n.globalAffectedCount > 0).length
);
const decoupledNodesCount = computed(
  () => props.nodes.filter((n) => n.hasFragment && (n.globalDecoupled || n.decoupledGlobalBindingCount > 0)).length
);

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

function matchesFilter(node: TreeNode, q: string, effectiveTags: ReadonlySet<string>): boolean {
  const passesMode =
    filterMode.value === 'all' ||
    (filterMode.value === 'with_fragment' && node.hasFragment) ||
    (filterMode.value === 'missing_lang' && (node.availableLangs?.length ?? 0) > 0 && !node.hasFragment) ||
    (filterMode.value === 'parallel' && node.kind === 'parallel') ||
    (filterMode.value === 'global_affected' && node.hasFragment && !node.globalDecoupled && node.globalAffectedCount > 0) ||
    (filterMode.value === 'decoupled' && node.hasFragment && (node.globalDecoupled || node.decoupledGlobalBindingCount > 0)) ||
    (filterMode.value === 'stale' && node.staleBindingCount > 0);
  if (!passesMode) return false;
  if (selectedTags.size > 0) {
    for (const requiredTag of selectedTags) {
      if (!effectiveTags.has(requiredTag)) return false;
    }
  }
  if (!q) return true;
  const hay = `${node.title} ${node.conditionNote} ${node.tags.join(' ')} ${node.plainPreview}`.toLowerCase();
  return hay.includes(q);
}

function filterTree(
  items: TreeNode[],
  q: string,
  ancestorTags: ReadonlySet<string> = new Set()
): TreeNode[] {
  const out: TreeNode[] = [];
  for (const item of items) {
    const effectiveTags = new Set(ancestorTags);
    for (const tag of item.tags) effectiveTags.add(tag);

    const filteredChildren = filterTree(item.children, q, effectiveTags);
    if (matchesFilter(item, q, effectiveTags) || filteredChildren.length > 0) {
      out.push({ ...item, children: filteredChildren });
      if (q || filterMode.value !== 'all' || selectedTags.size > 0) {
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
  if (dropTarget.value.type === 'root-end') {
    const source = dragState.sourceId !== null ? nodeById.value.get(dragState.sourceId) : null;
    return source?.kind === 'parallel'
      ? '移至根目录末尾（转为常规根章节）'
      : '移至根目录末尾';
  }
  const name = dropTarget.value.targetTitle;
  if (dropTarget.value.position === 'before') return `插到「${name}」上方`;
  if (dropTarget.value.position === 'after') return `插到「${name}」下方`;
  return `放入「${name}」作为下一级章节`;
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

function closeAddMenu() {
  if (!addMenu.open) return;
  addMenu.open = false;
  window.removeEventListener('pointerdown', onAddMenuOutsidePointerDown, true);
  window.removeEventListener('keydown', onAddMenuKeyDown);
}

function onAddMenuOutsidePointerDown(e: PointerEvent) {
  const target = e.target as Node | null;
  if (target && addMenuRef.value?.contains(target)) return;
  closeAddMenu();
}

function onAddMenuKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault();
    closeAddMenu();
  }
}

function openAddMenu(payload: { node: TreeNode; anchorRect: DOMRect }) {
  if (addMenu.open && addMenu.parentId === payload.node.id) {
    closeAddMenu();
    return;
  }
  closeAddMenu();
  const menuWidth = 232;
  const menuHeight = 132;
  const maxLeft = Math.max(8, window.innerWidth - menuWidth - 8);
  const maxTop = Math.max(8, window.innerHeight - menuHeight - 8);
  addMenu.parentId = payload.node.id;
  addMenu.parentTitle = payload.node.title;
  addMenu.left = Math.min(Math.max(8, payload.anchorRect.left), maxLeft);
  addMenu.top = Math.min(payload.anchorRect.bottom + 6, maxTop);
  addMenu.open = true;
  window.addEventListener('pointerdown', onAddMenuOutsidePointerDown, true);
  window.addEventListener('keydown', onAddMenuKeyDown);
}

function chooseAddNextLevel(kind: NodeKind) {
  const parentId = addMenu.parentId;
  closeAddMenu();
  openCreateModal(parentId, kind);
}

function handleRowPointerDown(payload: { node: TreeNode; event: PointerEvent }) {
  if (modalOpen.value || tagEditorOpen.value || tagManagerOpen.value || addMenu.open) return;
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
  closeAddMenu();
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

function toggleTagFilter(tag: string) {
  const clean = tag.trim();
  if (!clean) return;
  if (selectedTags.has(clean)) selectedTags.delete(clean);
  else selectedTags.add(clean);
}

function clearTagFilter() {
  selectedTags.clear();
}

function resetAllFilters() {
  searchQuery.value = '';
  filterMode.value = 'all';
  selectedTags.clear();
}

function addModalTagDraft() {
  const added = parseTagInput(modalForm.tagDraft);
  if (added.length > 0) {
    modalForm.tags = normalizeTags([...modalForm.tags, ...added]);
  }
  modalForm.tagDraft = '';
}

function toggleModalTag(tag: string) {
  if (modalForm.tags.includes(tag)) {
    modalForm.tags = modalForm.tags.filter((t) => t !== tag);
  } else {
    modalForm.tags = normalizeTags([...modalForm.tags, tag]);
  }
}

function openCreateModal(parentId: number | null, kind: NodeKind = 'normal') {
  closeAddMenu();
  modalMode.value = 'create';
  modalForm.id = 0;
  modalForm.parentId = parentId;
  modalForm.kind = parentId === null ? 'normal' : kind;
  modalForm.layoutColumns = 1;
  modalForm.title = '';
  modalForm.conditionNote = '';
  modalForm.tags = [];
  modalForm.tagDraft = '';
  modalOpen.value = true;
}

function openEditModal(node: TreeNode) {
  closeAddMenu();
  modalMode.value = 'edit';
  modalForm.id = node.id;
  modalForm.parentId = node.parentId;
  modalForm.kind = node.parentId === null ? 'normal' : node.kind;
  modalForm.layoutColumns = normalizeLayoutColumns(node.layoutColumns);
  modalForm.title = node.title;
  modalForm.conditionNote = node.conditionNote;
  modalForm.tags = normalizeTags(node.tags);
  modalForm.tagDraft = '';
  modalOpen.value = true;
}

function submitModal() {
  const title = modalForm.title.trim();
  if (!title) return;
  addModalTagDraft();
  const tags = normalizeTags(modalForm.tags);
  const kind: NodeKind = modalForm.parentId === null ? 'normal' : modalForm.kind;
  const layoutColumns: LayoutColumns = normalizeLayoutColumns(modalForm.layoutColumns);

  if (modalMode.value === 'create') {
    if (modalForm.parentId !== null) expandedIds.add(modalForm.parentId);
    emit('create-node', {
      parentId: modalForm.parentId,
      kind,
      layoutColumns,
      title,
      conditionNote: modalForm.conditionNote.trim(),
      tags,
    });
  } else {
    emit('update-node', {
      id: modalForm.id,
      kind,
      layoutColumns,
      title,
      conditionNote: modalForm.conditionNote.trim(),
      tags,
    });
  }
  modalOpen.value = false;
}

function openTagEditor(target: TreeNode | number) {
  const id = typeof target === 'number' ? target : target.id;
  const node = nodeById.value.get(id);
  if (!node) return;
  tagEditorNodeId.value = node.id;
  tagEditorTags.value = normalizeTags(node.tags);
  tagEditorDraft.value = '';
  tagEditorOpen.value = true;
}

function addTagEditorDraft() {
  const added = parseTagInput(tagEditorDraft.value);
  if (added.length > 0) {
    tagEditorTags.value = normalizeTags([...tagEditorTags.value, ...added]);
  }
  tagEditorDraft.value = '';
}

function toggleTagInEditor(tag: string) {
  if (tagEditorTags.value.includes(tag)) {
    tagEditorTags.value = tagEditorTags.value.filter((t) => t !== tag);
  } else {
    tagEditorTags.value = normalizeTags([...tagEditorTags.value, tag]);
  }
}

function submitTagEditor() {
  if (tagEditorNodeId.value === null) return;
  addTagEditorDraft();
  emit('update-node', {
    id: tagEditorNodeId.value,
    tags: normalizeTags(tagEditorTags.value),
  });
  tagEditorOpen.value = false;
}

function openTagManager() {
  renamingTag.value = null;
  renameTagDraft.value = '';
  tagManagerOpen.value = true;
}

function startRenameTag(tag: string) {
  renamingTag.value = tag;
  renameTagDraft.value = tag;
}

function confirmRenameTag() {
  const oldTag = renamingTag.value;
  const newTag = renameTagDraft.value.trim();
  if (!oldTag || !newTag) return;
  if (oldTag === newTag) {
    renamingTag.value = null;
    renameTagDraft.value = '';
    return;
  }
  if (selectedTags.has(oldTag)) {
    selectedTags.delete(oldTag);
    selectedTags.add(newTag);
  }
  emit('rename-tag', oldTag, newTag);
  renamingTag.value = null;
  renameTagDraft.value = '';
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

defineExpose({ expandAll, toggleTagFilter, openTagEditor });
</script>

<template>
  <aside class="flex h-full min-w-0 shrink-0 flex-col bg-white">
    <!-- Top Controls -->
    <div class="border-b border-slate-200 p-3 space-y-2.5">
      <div class="flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5">
        <h2 class="min-w-0 truncate text-xs font-semibold uppercase tracking-wider text-slate-500">
          章节模板目录 ({{ nodes.length }})
        </h2>
        <div class="flex shrink-0 items-center gap-1">
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded px-2 py-1 text-xs font-medium transition-colors"
            :class="selectMode ? 'bg-blue-600 text-white' : 'text-slate-600 hover:bg-slate-100'"
            title="批量勾选章节加入按序复制队列"
            @click="selectMode = !selectMode; if (!selectMode) checkedIds.clear()"
          >
            <ListChecks class="h-3.5 w-3.5 shrink-0" />
            多选
          </button>
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded px-2 py-1 text-xs font-medium text-slate-600 transition-colors hover:bg-slate-100 hover:text-blue-700"
            title="粘贴目录文本，自动清理点线与页码并批量生成章节树"
            @click="emit('open-toc-import')"
          >
            <ListTree class="h-3.5 w-3.5 shrink-0" />
            导入目录
          </button>
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded bg-blue-600 px-2 py-1 text-xs font-medium text-white hover:bg-blue-700"
            @click="openCreateModal(null)"
          >
            <FolderPlus class="h-3.5 w-3.5 shrink-0" />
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
      <div class="flex flex-wrap items-center gap-1 text-[11px]">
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
          v-if="missingActiveLangCount > 0 || filterMode === 'missing_lang'"
          type="button"
          class="rounded px-2 py-0.5 transition-colors"
          :class="filterMode === 'missing_lang' ? 'bg-amber-600 text-white' : 'bg-amber-50 text-amber-700 hover:bg-amber-100'"
          :title="`筛选已有其他语种内容、但尚未录入「${activeLangShortLabel}」的章节`"
          @click="filterMode = 'missing_lang'"
        >
          缺{{ activeLangShortLabel }} ({{ missingActiveLangCount }})
        </button>
        <button
          type="button"
          class="rounded px-2 py-0.5 transition-colors"
          :class="filterMode === 'parallel' ? 'bg-violet-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
          @click="filterMode = 'parallel'"
        >
          并行{{ parallelNodesCount > 0 ? ` (${parallelNodesCount})` : '' }}
        </button>
        <button
          type="button"
          class="rounded px-2 py-0.5 transition-colors"
          :class="filterMode === 'global_affected' ? 'bg-teal-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
          @click="filterMode = 'global_affected'"
        >
          全局影响{{ globalAffectedNodesCount > 0 ? ` (${globalAffectedNodesCount})` : '' }}
        </button>
        <button
          type="button"
          class="rounded px-2 py-0.5 transition-colors"
          :class="filterMode === 'decoupled' ? 'bg-orange-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
          @click="filterMode = 'decoupled'"
        >
          已解耦{{ decoupledNodesCount > 0 ? ` (${decoupledNodesCount})` : '' }}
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

      <!-- Custom Tag Filter Bar (Pinned Only) -->
      <div
        v-if="allTagStats.length > 0"
        class="border-t border-slate-100 pt-2 space-y-1.5"
      >
        <div class="flex items-center justify-between gap-1.5 text-[11px]">
          <button
            type="button"
            class="inline-flex min-w-0 items-center gap-1 rounded px-1 py-0.5 font-medium text-slate-600 transition-colors hover:bg-slate-100 hover:text-slate-900"
            :title="tagFilterExpanded ? '收起标签筛选面板' : '展开按标签筛选'"
            @click="tagFilterExpanded = !tagFilterExpanded"
          >
            <ChevronDown v-if="tagFilterExpanded" class="h-3 w-3 shrink-0 text-slate-400" />
            <ChevronRight v-else class="h-3 w-3 shrink-0 text-slate-400" />
            <Tag class="h-3 w-3 shrink-0 text-slate-400" />
            <span class="truncate">标签筛选</span>
            <span class="shrink-0 text-[10px] font-normal text-slate-400">({{ allTagStats.length }})</span>
            <span
              v-if="selectedTags.size > 0"
              class="shrink-0 rounded-full bg-blue-100 px-1.5 py-0 text-[10px] font-semibold text-blue-700"
            >
              已选 {{ selectedTags.size }}
            </span>
          </button>
          <div class="flex shrink-0 items-center gap-1.5">
            <button
              v-if="selectedTags.size > 0"
              type="button"
              class="whitespace-nowrap text-[11px] font-medium text-blue-600 hover:text-blue-800"
              @click="clearTagFilter"
            >
              清除
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-0.5 rounded px-1 py-0.5 text-[10px] transition-colors"
              :class="showNodeTags ? 'text-slate-500 hover:bg-slate-100 hover:text-slate-800' : 'bg-slate-100 text-slate-400 hover:text-slate-700'"
              :title="showNodeTags ? '隐藏目录行内标签（更简洁）' : '在目录行内显示精简标签'"
              @click="showNodeTags = !showNodeTags"
            >
              <Eye v-if="showNodeTags" class="h-3 w-3 shrink-0" />
              <EyeOff v-else class="h-3 w-3 shrink-0" />
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-0.5 whitespace-nowrap rounded px-1 py-0.5 text-[11px] text-slate-400 hover:bg-slate-100 hover:text-slate-700"
              title="重命名或删除自定义标签"
              @click="openTagManager"
            >
              <SlidersHorizontal class="h-3 w-3 shrink-0" />
              管理
            </button>
          </div>
        </div>

        <!-- Compact active tag pills when filter panel is collapsed -->
        <div
          v-if="!tagFilterExpanded && selectedTags.size > 0"
          class="flex flex-wrap items-center gap-1"
        >
          <button
            v-for="tag in Array.from(selectedTags)"
            :key="tag"
            type="button"
            class="inline-flex max-w-full items-center gap-0.5 rounded px-1.5 py-0 text-[10px] leading-4 font-medium ring-1 transition-colors"
            :class="tagBadgeStyle(tag, true)"
            :title="`点击取消按「${tag}」筛选`"
            @click="toggleTagFilter(tag)"
          >
            <span class="truncate">{{ tag }}</span>
            <X class="h-2.5 w-2.5 shrink-0 opacity-85" />
          </button>
        </div>

        <!-- Expandable pinned tag filter chips -->
        <div
          v-if="tagFilterExpanded"
          class="flex max-h-20 flex-wrap gap-1 overflow-y-auto rounded-md bg-slate-50/80 p-1.5 ring-1 ring-slate-100"
        >
          <button
            v-for="item in allTagStats"
            :key="item.name"
            type="button"
            class="inline-flex max-w-full items-center gap-1 rounded px-1.5 py-0.5 text-[10px] leading-tight font-medium ring-1 transition-colors"
            :class="tagBadgeStyle(item.name, selectedTags.has(item.name))"
            :title="selectedTags.has(item.name) ? `取消筛选「${item.name}」` : `筛选带「${item.name}」标签的大章节与子章节`"
            @click="toggleTagFilter(item.name)"
          >
            <span class="truncate">{{ item.name }}</span>
            <span class="text-[9px] opacity-75">{{ item.count }}</span>
          </button>
        </div>
      </div>
    </div>

    <!-- Multi-select action bar -->
    <div
      v-if="selectMode"
      class="flex flex-wrap items-center justify-between gap-2 border-b border-blue-100 bg-blue-50/70 px-3 py-2 text-xs text-blue-900"
    >
      <span class="whitespace-nowrap">已勾选 {{ checkedIds.size }} 个片段</span>
      <button
        type="button"
        class="shrink-0 whitespace-nowrap rounded bg-blue-600 px-2.5 py-1 font-medium text-white hover:bg-blue-700 disabled:opacity-40"
        :disabled="checkedIds.size === 0"
        @click="enqueueSelected"
      >
        加入复制队列
      </button>
    </div>

    <!-- Tree List -->
    <div ref="treeScrollRef" class="flex-1 overflow-x-hidden overflow-y-auto p-2 space-y-0.5" @scroll="closeAddMenu">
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
        <button
          v-else-if="hasActiveFilters"
          type="button"
          class="rounded-md border border-slate-200 bg-white px-3 py-1.5 text-slate-600 hover:bg-slate-50"
          @click="resetAllFilters"
        >
          清除搜索与筛选条件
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
        :active-tags="selectedTags"
        :show-node-tags="showNodeTags"
        :pressing-node-id="pressingNodeId"
        :dragged-node-id="dragState.active ? dragState.sourceId : null"
        :drop-target-node-id="dropTargetNodeId"
        :drop-target-position="dropTargetPosition"
        :languages="languages"
        :active-lang="activeLang"
        @select="handleSelectNode"
        @toggle-expand="toggleExpand"
        @toggle-check="toggleCheck"
        @open-add-menu="openAddMenu"
        @manage-tags="openTagEditor"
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

    <!-- Next-Level Chapter Type Popover -->
    <Teleport to="body">
      <div
        v-if="addMenu.open"
        ref="addMenuRef"
        class="fixed z-[55] w-58 rounded-xl border border-slate-200 bg-white p-1.5 shadow-xl ring-1 ring-slate-900/5"
        :style="{ left: `${addMenu.left}px`, top: `${addMenu.top}px` }"
      >
        <div class="truncate border-b border-slate-100 px-2 py-1 text-[11px] font-medium text-slate-400">
          在「{{ addMenu.parentTitle }}」下新建
        </div>
        <button
          type="button"
          class="mt-1 flex w-full items-start gap-2 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-blue-50"
          @click="chooseAddNextLevel('normal')"
        >
          <CornerDownRight class="mt-0.5 h-4 w-4 shrink-0 text-blue-600" />
          <div class="min-w-0">
            <div class="text-xs font-semibold text-slate-900">新建子章节</div>
            <div class="text-[11px] leading-snug text-slate-500">常规下级目录，顺延说明书结构</div>
          </div>
        </button>
        <button
          type="button"
          class="mt-0.5 flex w-full items-start gap-2 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-violet-50"
          @click="chooseAddNextLevel('parallel')"
        >
          <GitBranch class="mt-0.5 h-4 w-4 shrink-0 text-violet-600" />
          <div class="min-w-0">
            <div class="text-xs font-semibold text-violet-900">新建并行子章节</div>
            <div class="text-[11px] leading-snug text-slate-500">同级备选版本（如多套规格参数）</div>
          </div>
        </button>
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
            {{
              modalMode === 'create'
                ? modalForm.parentId === null
                  ? '新建根章节'
                  : modalForm.kind === 'parallel'
                    ? '新建并行子章节'
                    : '新建子章节'
                : '编辑章节信息'
            }}
          </h3>
          <button type="button" class="text-slate-400 hover:text-slate-600" @click="modalOpen = false">
            <X class="h-4 w-4" />
          </button>
        </div>

        <form class="space-y-3.5" @submit.prevent="submitModal">
          <div v-if="modalForm.parentId !== null">
            <label class="mb-1.5 block text-xs font-medium text-slate-700">章节类型</label>
            <div class="grid grid-cols-2 gap-2">
              <button
                type="button"
                class="flex items-start gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors"
                :class="
                  modalForm.kind === 'normal'
                    ? 'border-blue-500 bg-blue-50/70 ring-1 ring-blue-200'
                    : 'border-slate-200 bg-white hover:bg-slate-50'
                "
                @click="modalForm.kind = 'normal'"
              >
                <CornerDownRight
                  class="mt-0.5 h-3.5 w-3.5 shrink-0"
                  :class="modalForm.kind === 'normal' ? 'text-blue-600' : 'text-slate-400'"
                />
                <div class="min-w-0">
                  <div class="text-xs font-semibold text-slate-900">常规子章节</div>
                  <div class="text-[10px] text-slate-500">常规下级目录</div>
                </div>
              </button>
              <button
                type="button"
                class="flex items-start gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors"
                :class="
                  modalForm.kind === 'parallel'
                    ? 'border-violet-500 bg-violet-50/80 ring-1 ring-violet-200'
                    : 'border-slate-200 bg-white hover:bg-slate-50'
                "
                @click="modalForm.kind = 'parallel'"
              >
                <GitBranch
                  class="mt-0.5 h-3.5 w-3.5 shrink-0"
                  :class="modalForm.kind === 'parallel' ? 'text-violet-600' : 'text-slate-400'"
                />
                <div class="min-w-0">
                  <div class="text-xs font-semibold text-violet-950">并行子章节</div>
                  <div class="text-[10px] text-slate-500">同级备选版本</div>
                </div>
              </button>
            </div>
          </div>

          <div>
            <label class="mb-1 block text-xs font-medium text-slate-700">章节标题 *</label>
            <input
              v-model="modalForm.title"
              type="text"
              required
              autofocus
              :placeholder="
                modalForm.kind === 'parallel'
                  ? '例如：规格参数（水冷高配版 380V）'
                  : '例如：1.2 电气参数表（水冷高配版）'
              "
              class="w-full rounded-md border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none"
            />
          </div>

          <div>
            <label class="mb-1.5 block text-xs font-medium text-slate-700">Word 导出分栏</label>
            <div class="grid grid-cols-2 gap-2">
              <button
                type="button"
                class="flex items-start gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors"
                :class="
                  modalForm.layoutColumns === 1
                    ? 'border-blue-500 bg-blue-50/70 ring-1 ring-blue-200'
                    : 'border-slate-200 bg-white hover:bg-slate-50'
                "
                @click="modalForm.layoutColumns = 1"
              >
                <div class="min-w-0">
                  <div class="text-xs font-semibold text-slate-900">单栏（默认）</div>
                  <div class="text-[10px] text-slate-500">通栏常规排版</div>
                </div>
              </button>
              <button
                type="button"
                class="flex items-start gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors"
                :class="
                  modalForm.layoutColumns === 2
                    ? 'border-indigo-500 bg-indigo-50/80 ring-1 ring-indigo-200'
                    : 'border-slate-200 bg-white hover:bg-slate-50'
                "
                @click="modalForm.layoutColumns = 2"
              >
                <Columns2
                  class="mt-0.5 h-3.5 w-3.5 shrink-0"
                  :class="modalForm.layoutColumns === 2 ? 'text-indigo-600' : 'text-slate-400'"
                />
                <div class="min-w-0">
                  <div class="text-xs font-semibold text-indigo-950">两栏</div>
                  <div class="text-[10px] text-slate-500">导出自动分节并设等宽两栏</div>
                </div>
              </button>
            </div>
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
            <label class="mb-1 block text-xs font-medium text-slate-700">自定义标签</label>
            <div v-if="modalForm.tags.length > 0" class="mb-2 flex flex-wrap gap-1.5">
              <span
                v-for="tag in modalForm.tags"
                :key="tag"
                class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-xs font-medium ring-1"
                :class="tagBadgeStyle(tag, false)"
              >
                <span>{{ tag }}</span>
                <button
                  type="button"
                  class="rounded-full p-0.5 opacity-70 hover:opacity-100"
                  :title="`移除标签「${tag}」`"
                  @click="toggleModalTag(tag)"
                >
                  <X class="h-3 w-3" />
                </button>
              </span>
            </div>
            <div class="flex items-center gap-1.5">
              <input
                v-model="modalForm.tagDraft"
                type="text"
                placeholder="输入自定义标签后回车或点添加（支持逗号分隔）"
                class="min-w-0 flex-1 rounded-md border border-slate-300 px-3 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                @keydown.enter.prevent="addModalTagDraft"
              />
              <button
                type="button"
                class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
                @click="addModalTagDraft"
              >
                <Plus class="h-3.5 w-3.5" />
                添加
              </button>
            </div>
            <div v-if="allTagStats.length > 0" class="mt-2">
              <div class="mb-1 text-[11px] text-slate-400">已有标签（点击快速添加/取消）：</div>
              <div class="flex max-h-20 flex-wrap gap-1 overflow-y-auto">
                <button
                  v-for="item in allTagStats"
                  :key="item.name"
                  type="button"
                  class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium ring-1 transition-colors"
                  :class="tagBadgeStyle(item.name, modalForm.tags.includes(item.name))"
                  @click="toggleModalTag(item.name)"
                >
                  <span>{{ item.name }}</span>
                </button>
              </div>
            </div>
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

    <!-- Quick Chapter Tag Editor Modal -->
    <div
      v-if="tagEditorOpen && tagEditorNode"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
      @click.self="tagEditorOpen = false"
    >
      <div class="w-full max-w-md rounded-xl bg-white p-5 shadow-xl ring-1 ring-slate-200">
        <div class="mb-3 flex items-start justify-between gap-2">
          <div class="min-w-0">
            <div class="flex items-center gap-1.5">
              <Tag class="h-4 w-4 shrink-0 text-blue-600" />
              <h3 class="truncate text-base font-semibold text-slate-900">管理章节标签</h3>
              <span
                class="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium"
                :class="
                  tagEditorNode.kind === 'parallel'
                    ? 'bg-violet-100 text-violet-700'
                    : 'bg-slate-100 text-slate-600'
                "
              >
                {{
                  tagEditorNode.parentId === null
                    ? '大章节'
                    : tagEditorNode.kind === 'parallel'
                      ? '并行子章节'
                      : '子章节'
                }}
              </span>
            </div>
            <p class="mt-0.5 truncate text-xs text-slate-500">{{ tagEditorNode.title }}</p>
          </div>
          <button type="button" class="text-slate-400 hover:text-slate-600" @click="tagEditorOpen = false">
            <X class="h-4 w-4" />
          </button>
        </div>

        <form class="space-y-3.5" @submit.prevent="submitTagEditor">
          <div>
            <div class="mb-1.5 text-xs font-medium text-slate-700">当前标签</div>
            <div v-if="tagEditorTags.length > 0" class="flex flex-wrap gap-1.5">
              <span
                v-for="tag in tagEditorTags"
                :key="tag"
                class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-xs font-medium ring-1"
                :class="tagBadgeStyle(tag, false)"
              >
                <span>{{ tag }}</span>
                <button
                  type="button"
                  class="rounded-full p-0.5 opacity-70 hover:opacity-100"
                  :title="`移除标签「${tag}」`"
                  @click="toggleTagInEditor(tag)"
                >
                  <X class="h-3 w-3" />
                </button>
              </span>
            </div>
            <div
              v-else
              class="rounded-md border border-dashed border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-400"
            >
              暂未添加标签，可在下方输入自定义标签或点选已有标签。
            </div>
          </div>

          <div>
            <label class="mb-1 block text-xs font-medium text-slate-700">新增自定义标签</label>
            <div class="flex items-center gap-1.5">
              <input
                v-model="tagEditorDraft"
                type="text"
                autofocus
                placeholder="输入新标签名，按回车添加（支持逗号分隔多个）"
                class="min-w-0 flex-1 rounded-md border border-slate-300 px-3 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                @keydown.enter.prevent="addTagEditorDraft"
              />
              <button
                type="button"
                class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
                @click="addTagEditorDraft"
              >
                <Plus class="h-3.5 w-3.5" />
                添加
              </button>
            </div>
          </div>

          <div v-if="allTagStats.length > 0">
            <div class="mb-1.5 text-xs font-medium text-slate-700">已有标签（点击快速切换）</div>
            <div class="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto rounded-lg border border-slate-100 bg-slate-50/70 p-2">
              <button
                v-for="item in allTagStats"
                :key="item.name"
                type="button"
                class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-xs font-medium ring-1 transition-colors"
                :class="tagBadgeStyle(item.name, tagEditorTags.includes(item.name))"
                @click="toggleTagInEditor(item.name)"
              >
                <Check v-if="tagEditorTags.includes(item.name)" class="h-3 w-3" />
                <span>{{ item.name }}</span>
                <span class="text-[10px] opacity-75">{{ item.count }}</span>
              </button>
            </div>
          </div>

          <div class="flex justify-end gap-2 pt-1">
            <button
              type="button"
              class="rounded-md border border-slate-200 px-3.5 py-1.5 text-sm text-slate-600 hover:bg-slate-50"
              @click="tagEditorOpen = false"
            >
              取消
            </button>
            <button
              type="submit"
              class="rounded-md bg-blue-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-blue-700"
            >
              保存标签
            </button>
          </div>
        </form>
      </div>
    </div>

    <!-- Global Custom Tag Manager Modal -->
    <div
      v-if="tagManagerOpen"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
      @click.self="tagManagerOpen = false"
    >
      <div class="w-full max-w-md rounded-xl bg-white p-5 shadow-xl ring-1 ring-slate-200">
        <div class="mb-3 flex items-center justify-between">
          <div class="flex items-center gap-1.5">
            <Tag class="h-4 w-4 text-blue-600" />
            <h3 class="text-base font-semibold text-slate-900">管理全部自定义标签</h3>
          </div>
          <button type="button" class="text-slate-400 hover:text-slate-600" @click="tagManagerOpen = false">
            <X class="h-4 w-4" />
          </button>
        </div>

        <p class="mb-3 text-xs text-slate-500">
          重命名或删除标签会同步更新所有使用该标签的大章节和子章节。
        </p>

        <div v-if="allTagStats.length === 0" class="py-8 text-center text-xs text-slate-400">
          当前没有任何自定义标签。
        </div>

        <div v-else class="max-h-72 space-y-1.5 overflow-y-auto pr-0.5">
          <div
            v-for="item in allTagStats"
            :key="item.name"
            class="flex items-center justify-between gap-2 rounded-lg border border-slate-200 px-2.5 py-2"
          >
            <template v-if="renamingTag === item.name">
              <input
                v-model="renameTagDraft"
                type="text"
                autofocus
                class="min-w-0 flex-1 rounded border border-blue-400 px-2 py-1 text-xs focus:outline-none"
                @keydown.enter.prevent="confirmRenameTag"
                @keydown.esc.prevent="renamingTag = null"
              />
              <div class="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  class="rounded bg-blue-600 px-2 py-1 text-xs font-medium text-white hover:bg-blue-700"
                  @click="confirmRenameTag"
                >
                  保存
                </button>
                <button
                  type="button"
                  class="rounded border border-slate-200 px-2 py-1 text-xs text-slate-600 hover:bg-slate-50"
                  @click="renamingTag = null"
                >
                  取消
                </button>
              </div>
            </template>
            <template v-else>
              <div class="flex min-w-0 items-center gap-2">
                <span
                  class="truncate rounded px-2 py-0.5 text-xs font-medium ring-1"
                  :class="tagBadgeStyle(item.name, false)"
                >
                  {{ item.name }}
                </span>
                <span class="shrink-0 text-[11px] text-slate-400">{{ item.count }} 个章节</span>
              </div>
              <div class="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800"
                  title="重命名此标签"
                  @click="startRenameTag(item.name)"
                >
                  <Pencil class="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  class="rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                  title="从所有章节移除此标签"
                  @click="emit('delete-tag', item.name)"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                </button>
              </div>
            </template>
          </div>
        </div>

        <div class="mt-4 flex justify-end">
          <button
            type="button"
            class="rounded-md border border-slate-200 px-3.5 py-1.5 text-sm text-slate-600 hover:bg-slate-50"
            @click="tagManagerOpen = false"
          >
            关闭
          </button>
        </div>
      </div>
    </div>
  </aside>
</template>
