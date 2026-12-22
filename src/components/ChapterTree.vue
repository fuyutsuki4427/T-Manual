<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import {
  ChevronDown,
  ChevronRight,
  CornerDownRight,
  Eye,
  EyeOff,
  FolderKanban,
  FolderPlus,
  GitBranch,
  GripVertical,
  ListChecks,
  ListTree,
  Plus,
  Search,
  SlidersHorizontal,
  Tag,
  X,
} from 'lucide-vue-next';
import type {
  CreateNodeInput,
  LanguageDto,
  LayoutColumns,
  NodeKind,
  NodeSummary,
  PlatformDto,
  TreeNode,
  UpdateNodeInput,
} from '../types/api';
import { getPlatformTheme } from '../utils/platforms';
import { normalizeLayoutColumns } from '../utils/wordLayout';
import { normalizeTags, tagBadgeStyle } from '../utils/tags';
import TreeNodeItem from './TreeNodeItem.vue';
import ChapterNodeModal, { type ChapterNodeModalInitial } from './tree/ChapterNodeModal.vue';
import ChapterQuickTagModal from './tree/ChapterQuickTagModal.vue';
import GlobalTagManagerModal from './tree/GlobalTagManagerModal.vue';
import PlatformFolderCard from './tree/PlatformFolderCard.vue';

const props = defineProps<{
  nodes: NodeSummary[];
  platforms: PlatformDto[];
  activePlatformId: number | null;
  selectedNodeId: number | null;
  languages?: LanguageDto[];
  activeLang?: string;
}>();

const emit = defineEmits<{
  (e: 'select', id: number): void;
  (e: 'select-platform', platformId: number | null): void;
  (e: 'open-platform-manager', editPlatformId?: number | null): void;
  (e: 'create-node', input: CreateNodeInput): void;
  (e: 'update-node', input: UpdateNodeInput): void;
  (e: 'move-node', payload: { id: number; newParentId: number | null; newPlatformId?: number | null; newSortOrder: number }): void;
  (e: 'duplicate-node', id: number, includeChildren: boolean): void;
  (e: 'delete-node', id: number): void;
  (e: 'enqueue-nodes', nodeIds: number[]): void;
  (e: 'rename-tag', oldTag: string, newTag: string): void;
  (e: 'delete-tag', tag: string): void;
  (e: 'modal-open-change', open: boolean): void;
  (e: 'open-toc-import', platformId?: number | null): void;
}>();

const LONG_PRESS_MS = 250;
const MOVE_CANCEL_PX = 6;
const AUTO_EXPAND_MS = 550;
const SIDEBAR_TAG_PREFS_KEY = 't-manual:sidebar-tag-prefs:v1';
const COLLAPSED_PLATFORMS_KEY = 't-manual:collapsed-platforms:v1';

function loadCollapsedPlatforms(): number[] {
  try {
    const raw = window.localStorage.getItem(COLLAPSED_PLATFORMS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((id): id is number => typeof id === 'number') : [];
  } catch {
    return [];
  }
}

const collapsedPlatformIds = reactive(new Set<number>(loadCollapsedPlatforms()));

function saveCollapsedPlatforms() {
  try {
    window.localStorage.setItem(COLLAPSED_PLATFORMS_KEY, JSON.stringify(Array.from(collapsedPlatformIds)));
  } catch {
    // Ignore storage errors
  }
}

function togglePlatformExpand(platformId: number) {
  if (collapsedPlatformIds.has(platformId)) collapsedPlatformIds.delete(platformId);
  else collapsedPlatformIds.add(platformId);
  saveCollapsedPlatforms();
}

function isPlatformExpanded(platformId: number): boolean {
  if (props.activePlatformId === platformId) return true;
  return !collapsedPlatformIds.has(platformId);
}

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
  | { type: 'node'; targetId: number; targetTitle: string; targetPlatformId: number; position: 'before' | 'inside' | 'after' }
  | { type: 'platform-inside'; platformId: number; platformName: string }
  | { type: 'platform-end'; platformId: number; platformName: string };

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
let autoExpandPlatformId: number | null = null;
let autoScrollRaf: number | null = null;
let blockedTargetIds = new Set<number>();
let suppressedClickUntil = 0;

// Node editor modal state
const modalOpen = ref(false);
const modalInitial = ref<ChapterNodeModalInitial | null>(null);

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

// Global custom tag manager modal state
const tagManagerOpen = ref(false);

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

const defaultPlatformId = computed(
  () => props.platforms.find((p) => p.isDefault)?.id ?? props.platforms[0]?.id ?? null,
);

const platformById = computed(() => {
  const map = new Map<number, PlatformDto>();
  for (const p of props.platforms) map.set(p.id, p);
  return map;
});

function countTreeNodes(list: TreeNode[]): number {
  let count = 0;
  for (const item of list) {
    count += 1 + countTreeNodes(item.children);
  }
  return count;
}

const totalNodeCountByPlatform = computed(() => {
  const counts = new Map<number, number>();
  const fallbackId = defaultPlatformId.value;
  for (const n of props.nodes) {
    const pid = platformById.value.has(n.platformId) ? n.platformId : (fallbackId ?? n.platformId);
    counts.set(pid, (counts.get(pid) ?? 0) + 1);
  }
  return counts;
});

const displayedPlatforms = computed<PlatformDto[]>(() => {
  if (props.activePlatformId !== null) {
    const match = props.platforms.find((p) => p.id === props.activePlatformId);
    if (match) return [match];
  }
  return props.platforms;
});

const platformGroups = computed(() => {
  const fallbackId = defaultPlatformId.value;
  const visibleByPlatform = new Map<number, TreeNode[]>();
  for (const root of visibleTree.value) {
    const pid = platformById.value.has(root.platformId) ? root.platformId : (fallbackId ?? root.platformId);
    const list = visibleByPlatform.get(pid) ?? [];
    list.push(root);
    visibleByPlatform.set(pid, list);
  }
  return displayedPlatforms.value.map((platform) => {
    const roots = visibleByPlatform.get(platform.id) ?? [];
    return {
      platform,
      roots,
      totalCount: totalNodeCountByPlatform.value.get(platform.id) ?? 0,
      visibleCount: countTreeNodes(roots),
    };
  });
});

const totalVisibleNodes = computed(() =>
  platformGroups.value.reduce((sum, g) => sum + g.visibleCount, 0),
);

const dropTargetNodeId = computed(() =>
  dropTarget.value?.type === 'node' ? dropTarget.value.targetId : null
);
const dropTargetPosition = computed(() =>
  dropTarget.value?.type === 'node' ? dropTarget.value.position : null
);

const dragHintText = computed(() => {
  if (!dropTarget.value) return '拖至任意平台文件夹或章节松手放置（Esc 取消）';
  const source = dragState.sourceId !== null ? nodeById.value.get(dragState.sourceId) : null;
  if (dropTarget.value.type === 'platform-inside' || dropTarget.value.type === 'platform-end') {
    const suffix = source?.kind === 'parallel' ? '（转为常规根章节）' : '';
    return `移入「${dropTarget.value.platformName}」根目录${suffix}`;
  }
  const name = dropTarget.value.targetTitle;
  const targetPlatform = platformById.value.get(dropTarget.value.targetPlatformId);
  const crossHint =
    source && targetPlatform && source.platformId !== targetPlatform.id
      ? `（跨平台至 ${targetPlatform.name}）`
      : '';
  if (dropTarget.value.position === 'before') return `插到「${name}」上方${crossHint}`;
  if (dropTarget.value.position === 'after') return `插到「${name}」下方${crossHint}`;
  return `放入「${name}」作为下一级章节${crossHint}`;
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
  autoExpandPlatformId = null;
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

function scheduleAutoExpandPlatform(platformId: number) {
  if (autoExpandPlatformId === platformId) return;
  clearAutoExpand();
  if (isPlatformExpanded(platformId)) return;
  autoExpandPlatformId = platformId;
  autoExpandTimer = setTimeout(() => {
    collapsedPlatformIds.delete(platformId);
    saveCollapsedPlatforms();
    autoExpandTimer = null;
    autoExpandPlatformId = null;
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

  // 1. Check platform folder headers (cross-platform drop into platform root)
  const platformHeaders = Array.from(container.querySelectorAll<HTMLElement>('[data-platform-drop-id]'));
  for (const header of platformHeaders) {
    const r = header.getBoundingClientRect();
    if (clientY >= r.top && clientY <= r.bottom) {
      const platformId = Number(header.dataset.platformDropId);
      const platform = platformById.value.get(platformId);
      if (platform) {
        scheduleAutoExpandPlatform(platformId);
        dropTarget.value = {
          type: 'platform-inside',
          platformId,
          platformName: platform.name,
        };
        return;
      }
    }
  }

  // 2. Check platform end / empty drop zones
  const platformEnds = Array.from(container.querySelectorAll<HTMLElement>('[data-platform-end-id]'));
  for (const zone of platformEnds) {
    const r = zone.getBoundingClientRect();
    if (clientY >= r.top && clientY <= r.bottom) {
      const platformId = Number(zone.dataset.platformEndId);
      const platform = platformById.value.get(platformId);
      if (platform) {
        clearAutoExpand();
        dropTarget.value = {
          type: 'platform-end',
          platformId,
          platformName: platform.name,
        };
        return;
      }
    }
  }

  // 3. Check individual chapter rows
  const rows = Array.from(container.querySelectorAll<HTMLElement>('[data-tree-row-id]'));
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
      targetPlatformId: targetNode.platformId,
      position,
    };
    return;
  }

  clearAutoExpand();
  const lastGroup = platformGroups.value[platformGroups.value.length - 1];
  if (lastGroup) {
    const cards = Array.from(container.querySelectorAll<HTMLElement>('[data-platform-card-id]'));
    const lastCard = cards[cards.length - 1];
    if (lastCard && clientY > lastCard.getBoundingClientRect().bottom) {
      dropTarget.value = {
        type: 'platform-end',
        platformId: lastGroup.platform.id,
        platformName: lastGroup.platform.name,
      };
      return;
    }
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

  if (target.type === 'platform-inside' || target.type === 'platform-end') {
    collapsedPlatformIds.delete(target.platformId);
    saveCollapsedPlatforms();
    const rootSiblings = props.nodes
      .filter((n) => n.parentId === null && n.platformId === target.platformId && n.id !== sourceId)
      .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
    emit('move-node', {
      id: sourceId,
      newParentId: null,
      newPlatformId: target.platformId,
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
      newPlatformId: targetNode.platformId,
      newSortOrder: childCount,
    });
  } else {
    const siblings = props.nodes
      .filter(
        (n) =>
          n.parentId === targetNode.parentId &&
          n.platformId === targetNode.platformId &&
          n.id !== sourceId
      )
      .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
    const idx = siblings.findIndex((n) => n.id === targetNode.id);
    const newOrder = target.position === 'before' ? Math.max(0, idx) : idx + 1;
    emit('move-node', {
      id: sourceId,
      newParentId: targetNode.parentId,
      newPlatformId: targetNode.platformId,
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

function openCreateModal(parentId: number | null, kind: NodeKind = 'normal', platformId?: number | null) {
  closeAddMenu();
  const parentNode = parentId !== null ? nodeById.value.get(parentId) : null;
  const resolvedPlatformId =
    parentNode?.platformId ??
    platformId ??
    props.activePlatformId ??
    defaultPlatformId.value;
  modalInitial.value = {
    mode: 'create',
    id: 0,
    parentId,
    platformId: resolvedPlatformId,
    kind: parentId === null ? 'normal' : kind,
    layoutColumns: 1,
    title: '',
    conditionNote: '',
    tags: [],
  };
  modalOpen.value = true;
}

function openEditModal(node: TreeNode) {
  closeAddMenu();
  modalInitial.value = {
    mode: 'edit',
    id: node.id,
    parentId: node.parentId,
    platformId: node.platformId,
    kind: node.parentId === null ? 'normal' : node.kind,
    layoutColumns: normalizeLayoutColumns(node.layoutColumns),
    title: node.title,
    conditionNote: node.conditionNote,
    tags: normalizeTags(node.tags),
  };
  modalOpen.value = true;
}

function handleNodeModalSubmit(payload: {
  mode: 'create' | 'edit';
  id: number;
  parentId: number | null;
  platformId: number | null;
  kind: NodeKind;
  layoutColumns: LayoutColumns;
  title: string;
  conditionNote: string;
  tags: string[];
}) {
  if (payload.mode === 'create') {
    if (payload.parentId !== null) expandedIds.add(payload.parentId);
    if (payload.platformId !== null) {
      collapsedPlatformIds.delete(payload.platformId);
      saveCollapsedPlatforms();
    }
    emit('create-node', {
      parentId: payload.parentId,
      platformId: payload.parentId === null ? payload.platformId : undefined,
      kind: payload.kind,
      layoutColumns: payload.layoutColumns,
      title: payload.title,
      conditionNote: payload.conditionNote,
      tags: payload.tags,
    });
  } else {
    emit('update-node', {
      id: payload.id,
      platformId: payload.parentId === null ? payload.platformId : undefined,
      kind: payload.kind,
      layoutColumns: payload.layoutColumns,
      title: payload.title,
      conditionNote: payload.conditionNote,
      tags: payload.tags,
    });
  }
  modalOpen.value = false;
}

function openTagEditor(target: TreeNode | number) {
  const id = typeof target === 'number' ? target : target.id;
  const node = nodeById.value.get(id);
  if (!node) return;
  tagEditorNodeId.value = node.id;
  tagEditorOpen.value = true;
}

function handleQuickTagSave(payload: { id: number; tags: string[] }) {
  emit('update-node', payload);
  tagEditorOpen.value = false;
}

function openTagManager() {
  tagManagerOpen.value = true;
}

function handleGlobalRenameTag(oldTag: string, newTag: string) {
  if (selectedTags.has(oldTag)) {
    selectedTags.delete(oldTag);
    selectedTags.add(newTag);
  }
  emit('rename-tag', oldTag, newTag);
}

function handleDuplicate(node: TreeNode) {
  const hasChildren = node.children.length > 0;
  emit('duplicate-node', node.id, hasChildren);
}

function handleDelete(node: TreeNode) {
  emit('delete-node', node.id);
}

function enqueueSelected() {
  // Collect checked IDs in platform -> tree traversal order!
  const ordered: number[] = [];
  function walk(list: TreeNode[]) {
    for (const n of list) {
      if (checkedIds.has(n.id) && n.hasFragment) ordered.push(n.id);
      walk(n.children);
    }
  }
  for (const group of platformGroups.value) {
    walk(group.roots);
  }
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
            @click="emit('open-toc-import', activePlatformId)"
          >
            <ListTree class="h-3.5 w-3.5 shrink-0" />
            导入目录
          </button>
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded bg-blue-600 px-2 py-1 text-xs font-medium text-white hover:bg-blue-700"
            @click="openCreateModal(null, 'normal', activePlatformId)"
          >
            <FolderPlus class="h-3.5 w-3.5 shrink-0" />
            新建章
          </button>
        </div>
      </div>

      <!-- Platform Switcher & Quick Management Strip -->
      <div class="rounded-xl border border-slate-200/85 bg-slate-50/80 p-2 space-y-1.5">
        <div class="flex items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-1.5 text-[11px] font-semibold text-slate-700">
            <FolderKanban class="h-3.5 w-3.5 shrink-0 text-blue-600" />
            <span class="truncate">平台文件夹</span>
            <span class="rounded-full bg-white px-1.5 py-0 text-[10px] font-bold text-slate-500 ring-1 ring-slate-200/80">
              {{ platforms.length }}
            </span>
          </div>
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-0.5 rounded-md border border-blue-200/90 bg-white px-1.5 py-0.5 text-[10.5px] font-semibold text-blue-700 shadow-2xs transition-colors hover:border-blue-300 hover:bg-blue-50"
            title="新建、排序或自定义平台文件夹"
            @click="emit('open-platform-manager', null)"
          >
            <Plus class="h-3 w-3" />
            管理平台
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-1">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[11px] font-semibold transition-all"
            :class="
              activePlatformId === null
                ? 'border-slate-800 bg-slate-800 text-white shadow-2xs'
                : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-100/70'
            "
            title="并行展开全部平台文件夹"
            @click="emit('select-platform', null)"
          >
            全部
            <span
              class="rounded px-1 text-[9.5px] font-bold tabular-nums"
              :class="activePlatformId === null ? 'bg-white/20 text-white' : 'bg-slate-100 text-slate-500'"
            >
              {{ nodes.length }}
            </span>
          </button>

          <button
            v-for="platform in platforms"
            :key="platform.id"
            type="button"
            class="inline-flex max-w-[140px] items-center gap-1 rounded-lg border px-2 py-0.5 text-[11px] font-medium transition-all"
            :class="
              activePlatformId === platform.id
                ? getPlatformTheme(platform.color).pillActive
                : getPlatformTheme(platform.color).pillIdle
            "
            :title="`${platform.name}${platform.description ? ' · ' + platform.description : ''}（点击聚焦，再次点击显示全部）`"
            @click="emit('select-platform', activePlatformId === platform.id ? null : platform.id)"
          >
            <span
              class="h-1.5 w-1.5 shrink-0 rounded-full"
              :class="activePlatformId === platform.id ? 'bg-white' : getPlatformTheme(platform.color).dot"
            />
            <span class="truncate">{{ platform.code || platform.name }}</span>
            <span
              class="shrink-0 text-[9.5px] font-semibold tabular-nums"
              :class="activePlatformId === platform.id ? 'opacity-90' : 'text-slate-400'"
            >
              {{ totalNodeCountByPlatform.get(platform.id) ?? 0 }}
            </span>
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

    <!-- Platform Mega-Folder Tree List -->
    <div ref="treeScrollRef" class="flex-1 overflow-x-hidden overflow-y-auto bg-slate-50/45 p-2 space-y-2.5" @scroll="closeAddMenu">
      <div
        v-if="hasActiveFilters && totalVisibleNodes === 0"
        class="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-200 bg-white py-10 text-center text-xs text-slate-400"
      >
        <p class="mb-2">暂无匹配的章节模板</p>
        <button
          type="button"
          class="rounded-md border border-slate-200 bg-white px-3 py-1.5 text-slate-600 hover:bg-slate-50"
          @click="resetAllFilters"
        >
          清除搜索与筛选条件
        </button>
      </div>

      <PlatformFolderCard
        v-for="group in platformGroups"
        :key="group.platform.id"
        :platform="group.platform"
        :expanded="
          hasActiveFilters && group.visibleCount > 0
            ? true
            : isPlatformExpanded(group.platform.id)
        "
        :total-count="group.totalCount"
        :visible-count="group.visibleCount"
        :has-active-filters="hasActiveFilters"
        :show-count-ratio="hasActiveFilters"
        :is-focused="activePlatformId === group.platform.id"
        :is-drag-active="dragState.active"
        :is-drop-inside="
          dropTarget?.type === 'platform-inside' && dropTarget.platformId === group.platform.id
        "
        :is-drop-end="
          dropTarget?.type === 'platform-end' && dropTarget.platformId === group.platform.id
        "
        @toggle-expand="togglePlatformExpand"
        @create-chapter="openCreateModal(null, 'normal', $event)"
        @import-toc="emit('open-toc-import', $event)"
        @edit-platform="emit('open-platform-manager', $event)"
      >
        <TreeNodeItem
          v-for="root in group.roots"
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
      </PlatformFolderCard>
    </div>

    <!-- Footer Hint -->
    <div class="border-t border-slate-100 bg-white px-3 py-2 text-[11px] text-slate-400">
      长按章节可拖拽排序、嵌套，或跨平台拖入其他平台文件夹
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
    <ChapterNodeModal
      :open="modalOpen"
      :initial="modalInitial"
      :all-tag-stats="allTagStats"
      :platforms="platforms"
      @close="modalOpen = false"
      @submit="handleNodeModalSubmit"
    />

    <!-- Quick Chapter Tag Editor Modal -->
    <ChapterQuickTagModal
      :open="tagEditorOpen"
      :node="tagEditorNode"
      :all-tag-stats="allTagStats"
      @close="tagEditorOpen = false"
      @save="handleQuickTagSave"
    />

    <!-- Global Custom Tag Manager Modal -->
    <GlobalTagManagerModal
      :open="tagManagerOpen"
      :all-tag-stats="allTagStats"
      @close="tagManagerOpen = false"
      @rename-tag="handleGlobalRenameTag"
      @delete-tag="emit('delete-tag', $event)"
    />
  </aside>
</template>
