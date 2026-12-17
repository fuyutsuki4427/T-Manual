<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import {
  AlertOctagon,
  AlertTriangle,
  BookOpen,
  Check,
  CheckCheck,
  CheckCircle2,
  ClipboardList,
  Columns2,
  Compass,
  ExternalLink,
  Eye,
  FileDown,
  GitBranch,
  History,
  Image as ImageIcon,
  Layers,
  ListPlus,
  Loader2,
  PackagePlus,
  Save,
  Search,
  SlidersHorizontal,
  Sparkles,
  StickyNote,
  Tag,
  Trash2,
  X,
} from 'lucide-vue-next';
import { api, formatError, preassemblyApi } from '../services/tauri';
import type {
  AssemblyChapterPreviewDto,
  AssemblyVariableUsageDto,
  DraftPreassemblyNoteInput,
  FragmentDetail,
  FragmentImageDto,
  LanguageDto,
  LayoutColumns,
  ManualAssemblyPreviewResult,
  NodeSummary,
  PresetDto,
  RenderPreviewResult,
  TreeNode,
  VariableDefDto,
} from '../types/api';
import { tagBadgeStyle } from '../utils/tags';
import {
  buildWordColumnsCss,
  formatWordPageLayoutSummary,
  normalizeLayoutColumns,
  sanitizeWordPageLayout,
  useWordPageLayout,
  validateWordPageLayout,
} from '../utils/wordLayout';
import AssemblyTreeBranch from './AssemblyTreeBranch.vue';
import FragmentImageGallery from './FragmentImageGallery.vue';
import WordPageLayoutCard from './WordPageLayoutCard.vue';
import PreassemblySenderPanel from './preassembly/PreassemblySenderPanel.vue';

const LAST_SELECTION_STORAGE_KEY = 't-manual:assembly-last-selection:v1';
const ASSEMBLY_LAYOUT_STORAGE_KEY = 't-manual:assembly-layout-widths:v1';

interface SavedAssemblySelection {
  checkedNodeIds: number[];
  multiSelectParentIds: number[];
  savedAt: string;
}

const props = defineProps<{
  nodes: NodeSummary[];
  variables: VariableDefDto[];
  presets: PresetDto[];
  activePresetId: number | null;
  overrides: Record<string, string>;
  languages?: LanguageDto[];
  activeLang?: string;
}>();

const emit = defineEmits<{
  (e: 'restore-draft-settings', presetId: number | null, overrides: Record<string, string>): void;
  (e: 'change-preset', presetId: number | null): void;
  (e: 'change-lang', lang: string): void;
  (e: 'open-preset-manager'): void;
  (e: 'update-override', variableId: number, value: string): void;
  (e: 'save-override-to-preset', variableId: number, value: string): void;
  (e: 'update-variable-description', payload: {
    variableId: number;
    description: string;
    done?: (ok: boolean) => void;
  }): void;
  (e: 'send-to-queue', nodeIds: number[]): void;
  (e: 'jump-to-editor', nodeId: number): void;
  (e: 'update-node-columns', payload: { nodeId: number; layoutColumns: LayoutColumns }): void;
  (e: 'notify', payload: { text: string; kind: 'success' | 'error' | 'info' }): void;
}>();

// ==================== Resizable 3-Column Layout ====================
const DEFAULT_LEFT = 336;
const DEFAULT_RIGHT = 336;
const MIN_LEFT = 250;
const MAX_LEFT = 540;
const MIN_RIGHT = 260;
const MAX_RIGHT = 520;
const MIN_CENTER = 360;
const SPLITTER_TOTAL = 12;

function clamp(val: number, min: number, max: number): number {
  return Math.min(Math.max(val, min), max);
}

function loadLayoutWidths(): { left: number; right: number } {
  try {
    const raw = window.localStorage.getItem(ASSEMBLY_LAYOUT_STORAGE_KEY);
    if (!raw) return { left: DEFAULT_LEFT, right: DEFAULT_RIGHT };
    const parsed = JSON.parse(raw) as { left?: unknown; right?: unknown };
    return {
      left:
        typeof parsed.left === 'number' && Number.isFinite(parsed.left)
          ? clamp(Math.round(parsed.left), MIN_LEFT, MAX_LEFT)
          : DEFAULT_LEFT,
      right:
        typeof parsed.right === 'number' && Number.isFinite(parsed.right)
          ? clamp(Math.round(parsed.right), MIN_RIGHT, MAX_RIGHT)
          : DEFAULT_RIGHT,
    };
  } catch {
    return { left: DEFAULT_LEFT, right: DEFAULT_RIGHT };
  }
}

function saveLayoutWidths(left: number, right: number) {
  try {
    window.localStorage.setItem(ASSEMBLY_LAYOUT_STORAGE_KEY, JSON.stringify({ left, right }));
  } catch {
    // Ignore storage errors
  }
}

const initLayout = loadLayoutWidths();
const containerRef = ref<HTMLElement | null>(null);
const containerWidth = ref(typeof window !== 'undefined' ? window.innerWidth : 1360);
const preferredLeft = ref(initLayout.left);
const preferredRight = ref(initLayout.right);
const resizingSide = ref<'left' | 'right' | null>(null);

const paneWidths = computed(() => {
  const total = containerWidth.value;
  let left = clamp(preferredLeft.value, MIN_LEFT, MAX_LEFT);
  let right = clamp(preferredRight.value, MIN_RIGHT, MAX_RIGHT);
  if (total <= 0) return { left, right };

  const maxSide = Math.max(0, total - MIN_CENTER - SPLITTER_TOTAL);
  if (left + right > maxSide) {
    const minBoth = MIN_LEFT + MIN_RIGHT;
    if (maxSide >= minBoth) {
      const excess = left + right - maxSide;
      const lSlack = Math.max(0, left - MIN_LEFT);
      const rSlack = Math.max(0, right - MIN_RIGHT);
      const slack = lSlack + rSlack;
      if (slack > 0) {
        left = Math.round(left - (excess * lSlack) / slack);
        right = Math.round(right - (excess * rSlack) / slack);
      }
      left = clamp(left, MIN_LEFT, MAX_LEFT);
      right = clamp(right, MIN_RIGHT, MAX_RIGHT);
      const rem = left + right - maxSide;
      if (rem > 0) {
        const trimR = Math.min(rem, right - MIN_RIGHT);
        right -= trimR;
        left -= Math.min(rem - trimR, left - MIN_LEFT);
      }
    } else {
      const ratio = left / Math.max(1, left + right);
      left = Math.max(200, Math.floor(maxSide * ratio));
      right = Math.max(210, maxSide - left);
    }
  }
  return { left, right };
});

let resizeStartX = 0;
let resizeStartWidth = 0;
let resizeOtherWidth = 0;
let resizeInitPrefLeft = DEFAULT_LEFT;
let resizeInitPrefRight = DEFAULT_RIGHT;
let resizeObserver: ResizeObserver | null = null;

function stopResize(persist: boolean) {
  if (resizingSide.value === null) return;
  resizingSide.value = null;
  document.body.classList.remove('select-none', 'cursor-col-resize');
  window.removeEventListener('pointermove', onResizeMove);
  window.removeEventListener('pointerup', onResizeUp);
  window.removeEventListener('pointercancel', onResizeUp);
  window.removeEventListener('keydown', onResizeKeyDown);
  if (persist) saveLayoutWidths(preferredLeft.value, preferredRight.value);
}

function onResizeMove(e: PointerEvent) {
  const side = resizingSide.value;
  if (!side) return;
  e.preventDefault();
  const total = containerRef.value?.clientWidth || containerWidth.value;
  const dx = e.clientX - resizeStartX;
  if (side === 'left') {
    const maxL = Math.max(MIN_LEFT, Math.min(MAX_LEFT, total - resizeOtherWidth - MIN_CENTER - SPLITTER_TOTAL));
    preferredLeft.value = Math.round(clamp(resizeStartWidth + dx, MIN_LEFT, maxL));
  } else {
    const maxR = Math.max(MIN_RIGHT, Math.min(MAX_RIGHT, total - resizeOtherWidth - MIN_CENTER - SPLITTER_TOTAL));
    preferredRight.value = Math.round(clamp(resizeStartWidth - dx, MIN_RIGHT, maxR));
  }
}

function onResizeUp() {
  stopResize(true);
}

function onResizeKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape' && resizingSide.value !== null) {
    e.preventDefault();
    preferredLeft.value = resizeInitPrefLeft;
    preferredRight.value = resizeInitPrefRight;
    stopResize(false);
  }
}

function startResize(side: 'left' | 'right', e: PointerEvent) {
  if (e.button !== 0) return;
  e.preventDefault();
  stopResize(false);
  const cur = paneWidths.value;
  resizeInitPrefLeft = preferredLeft.value;
  resizeInitPrefRight = preferredRight.value;
  preferredLeft.value = cur.left;
  preferredRight.value = cur.right;
  resizingSide.value = side;
  resizeStartX = e.clientX;
  resizeStartWidth = side === 'left' ? cur.left : cur.right;
  resizeOtherWidth = side === 'left' ? cur.right : cur.left;
  document.body.classList.add('select-none', 'cursor-col-resize');
  window.addEventListener('pointermove', onResizeMove, { passive: false });
  window.addEventListener('pointerup', onResizeUp);
  window.addEventListener('pointercancel', onResizeUp);
  window.addEventListener('keydown', onResizeKeyDown);
}

function resetPane(side: 'left' | 'right') {
  if (side === 'left') preferredLeft.value = DEFAULT_LEFT;
  else preferredRight.value = DEFAULT_RIGHT;
  saveLayoutWidths(preferredLeft.value, preferredRight.value);
}

// ==================== Selection & Saved Snapshot State ====================
// Default: nothing checked on open (user clicks "恢复上次勾选" when desired)
const checkedIds = reactive(new Set<number>());
const expandedIds = reactive(new Set<number>());
const multiSelectParents = reactive(new Set<number>());
const treeScrollRef = ref<HTMLElement | null>(null);

const searchQuery = ref('');
const treeFilter = ref<'all' | 'selected' | 'parallel'>('all');
const selectedFilterTag = ref<string | null>(null);
const highlightedVarId = ref<number | null>(null);

const savedSelection = ref<SavedAssemblySelection | null>(null);

function loadSavedSelectionFromStorage(): SavedAssemblySelection | null {
  try {
    const raw = window.localStorage.getItem(LAST_SELECTION_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<SavedAssemblySelection>;
    if (!Array.isArray(parsed.checkedNodeIds)) return null;
    const checkedNodeIds = parsed.checkedNodeIds.filter((id): id is number => typeof id === 'number');
    const multiSelectParentIds = Array.isArray(parsed.multiSelectParentIds)
      ? parsed.multiSelectParentIds.filter((id): id is number => typeof id === 'number')
      : [];
    if (checkedNodeIds.length === 0) return null;
    return {
      checkedNodeIds,
      multiSelectParentIds,
      savedAt: typeof parsed.savedAt === 'string' ? parsed.savedAt : '',
    };
  } catch {
    return null;
  }
}

function persistSelectionSnapshot() {
  if (isPreassemblyMode.value) return;
  if (checkedIds.size === 0) return;
  const snapshot: SavedAssemblySelection = {
    checkedNodeIds: Array.from(checkedIds),
    multiSelectParentIds: Array.from(multiSelectParents),
    savedAt: new Date().toISOString(),
  };
  try {
    window.localStorage.setItem(LAST_SELECTION_STORAGE_KEY, JSON.stringify(snapshot));
    savedSelection.value = snapshot;
  } catch {
    // Ignore storage errors
  }
}

const validSavedCount = computed(() => {
  if (!savedSelection.value) return 0;
  const validFragmentIds = new Set(props.nodes.filter((n) => nodeHasEffectiveFragment(n)).map((n) => n.id));
  return savedSelection.value.checkedNodeIds.filter((id) => validFragmentIds.has(id)).length;
});

function restoreLastSelection() {
  const snap = savedSelection.value;
  if (!snap) return;
  const validFragmentIds = new Set(props.nodes.filter((n) => nodeHasEffectiveFragment(n)).map((n) => n.id));
  const validParentIds = new Set(props.nodes.map((n) => n.id));

  checkedIds.clear();
  for (const id of snap.checkedNodeIds) {
    if (validFragmentIds.has(id)) checkedIds.add(id);
  }
  multiSelectParents.clear();
  for (const pid of snap.multiSelectParentIds) {
    if (validParentIds.has(pid)) multiSelectParents.add(pid);
  }
  if (checkedIds.size > 0) {
    const firstId = orderedCheckedNodeIds.value[0];
    if (firstId !== undefined) previewNodeId.value = firstId;
    emit('notify', { text: `已恢复上次勾选的 ${checkedIds.size} 个章节`, kind: 'success' });
  } else {
    emit('notify', { text: '上次保存的章节已不存在或暂无片段', kind: 'info' });
  }
}

// ==================== Tree Construction & Parallel Group Tracking ====================
const nodeById = computed(() => {
  const map = new Map<number, NodeSummary>();
  for (const n of props.nodes) map.set(n.id, n);
  return map;
});

const treeRoots = computed<TreeNode[]>(() => {
  const map = new Map<number, TreeNode>();
  const sorted = [...props.nodes].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  for (const n of sorted) map.set(n.id, { ...n, hasFragment: nodeHasEffectiveFragment(n), children: [] });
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

const treeNodeById = computed(() => {
  const map = new Map<number, TreeNode>();
  function walk(list: TreeNode[]) {
    for (const n of list) {
      map.set(n.id, n);
      walk(n.children);
    }
  }
  walk(treeRoots.value);
  return map;
});

// Ordered list of all checked fragment IDs following exact document pre-order traversal
const orderedCheckedNodeIds = computed<number[]>(() => {
  const out: number[] = [];
  function walk(list: TreeNode[]) {
    for (const n of list) {
      if (n.hasFragment && checkedIds.has(n.id)) {
        out.push(n.id);
      }
      walk(n.children);
    }
  }
  walk(treeRoots.value);
  return out;
});

// ==================== PM Pre-Assembly Sender Mode ====================
const workMode = ref<'assembly' | 'preassembly'>('assembly');
const isPreassemblyMode = computed(() => workMode.value === 'preassembly');
const preassemblyTitle = ref('');
const preassemblyGlobalNote = ref('');
const preassemblyChapterNotes = reactive<Record<number, string>>({});
const preassemblyGapNotes = ref<DraftPreassemblyNoteInput[]>([]);
const preassemblyDraftSavedAt = ref<string | null>(null);
const preassemblyDraftLoaded = ref(false);
const readingDraft = ref(false);
let normalSelection: number[] = [];
let draftWrite = Promise.resolve(true);
const exportingPreassembly = ref(false);
let draftSaveTimer: ReturnType<typeof setTimeout> | null = null;
let gapNoteSeq = 1;

const orderedPreassemblySelectedNodes = computed<NodeSummary[]>(() => {
  const out: NodeSummary[] = [];
  function walk(list: TreeNode[]) {
    for (const n of list) {
      if (checkedIds.has(n.id)) {
        const summary = nodeById.value.get(n.id);
        if (summary) out.push(summary);
      }
      walk(n.children);
    }
  }
  walk(treeRoots.value);
  return out;
});

const preassemblySelectedParallelCount = computed(
  () => orderedPreassemblySelectedNodes.value.filter((n) => n.kind === 'parallel').length
);

const preassemblyChapterNoteCounts = computed<Record<number, number>>(() => {
  const map: Record<number, number> = {};
  for (const [key, body] of Object.entries(preassemblyChapterNotes)) {
    if (body.trim()) map[Number(key)] = 1;
  }
  return map;
});

function buildPreassemblyDraftNotes(): DraftPreassemblyNoteInput[] {
  const notes: DraftPreassemblyNoteInput[] = [];
  if (preassemblyGlobalNote.value.trim()) {
    notes.push({
      id: 'global-note',
      kind: 'global',
      body: preassemblyGlobalNote.value.trim(),
    });
  }
  for (const [key, body] of Object.entries(preassemblyChapterNotes)) {
    const trimmed = body.trim();
    if (!trimmed) continue;
    const nodeId = Number(key);
    if (!nodeById.value.has(nodeId)) continue;
    notes.push({
      id: `chapter-${nodeId}`,
      kind: 'chapter',
      nodeId,
      body: trimmed,
    });
  }
  preassemblyGapNotes.value.forEach((gn, index) => {
    const trimmed = gn.body.trim();
    if (!trimmed) return;
    notes.push({
      id: gn.id ?? `gap-${index + 1}`,
      kind: 'gap',
      parentId: gn.parentId ?? null,
      afterNodeId: gn.afterNodeId ?? null,
      beforeNodeId: gn.beforeNodeId ?? null,
      anchorPreference: gn.anchorPreference ?? 'before',
      sortOrder: index,
      body: trimmed,
    });
  });
  return notes;
}

function scheduleSavePmDraft() {
  if (!isPreassemblyMode.value || !preassemblyDraftLoaded.value) return;
  if (draftSaveTimer) clearTimeout(draftSaveTimer);
  draftSaveTimer = setTimeout(() => {
    void savePmDraftNow();
  }, 400);
}

function savePmDraftNow() {
  if (draftSaveTimer) clearTimeout(draftSaveTimer);
  draftSaveTimer = null;
  if (!isPreassemblyMode.value || !preassemblyDraftLoaded.value) return draftWrite;
  const nowIso = new Date().toISOString();
  const draft = {
    title: preassemblyTitle.value,
    selectedNodeIds: orderedPreassemblySelectedNodes.value.map(n => n.id),
    activePresetId: props.activePresetId,
    overrides: { ...props.overrides },
    notes: buildPreassemblyDraftNotes(),
    updatedAt: nowIso,
  };
  draftWrite = draftWrite.then(async () => {
    try {
      await preassemblyApi.savePmDraft(draft);
      preassemblyDraftSavedAt.value = nowIso;
      return true;
    } catch (err) {
      emit('notify', { text: `预组草稿保存失败：${formatError(err)}`, kind: 'error' });
      return false;
    }
  });
  return draftWrite;
}

async function flushDraft() {
  if (draftSaveTimer || !(await draftWrite)) return savePmDraftNow();
  return true;
}

async function leavePreassemblyMode() {
  if (!isPreassemblyMode.value || !(await flushDraft())) return;
  workMode.value = 'assembly';
  checkedIds.clear();
  for (const id of normalSelection) checkedIds.add(id);
  preassemblyDraftLoaded.value = false;
}

function resetDefaultPreassemblySelection() {
  checkedIds.clear();
  function walk(list: TreeNode[]) {
    for (const n of list) {
      if (n.kind === 'parallel') continue;
      checkedIds.add(n.id);
      walk(n.children);
    }
  }
  walk(treeRoots.value);
  const first = orderedPreassemblySelectedNodes.value[0];
  if (first) previewNodeId.value = first.id;
  scheduleSavePmDraft();
}

async function enterPreassemblyMode() {
  if (readingDraft.value || isPreassemblyMode.value) return;
  readingDraft.value = true;
  try {
    const draft = await preassemblyApi.loadPmDraft();
    normalSelection = [...checkedIds];
    workMode.value = 'preassembly';
    preassemblyDraftLoaded.value = true;
    if (draft) {
      emit('restore-draft-settings', draft.activePresetId, draft.overrides);
      preassemblyTitle.value = draft.title;
      preassemblyGlobalNote.value = '';
      for (const k of Object.keys(preassemblyChapterNotes)) delete preassemblyChapterNotes[Number(k)];
      const gaps: DraftPreassemblyNoteInput[] = [];
      for (const n of draft.notes) {
        if (n.kind === 'global') {
          preassemblyGlobalNote.value = n.body;
        } else if (n.kind === 'chapter' && n.nodeId != null) {
          preassemblyChapterNotes[n.nodeId] = n.body;
        } else if (n.kind === 'gap') {
          gaps.push({
            ...n,
            id: n.id ?? `gap-draft-${gapNoteSeq++}`,
          });
        }
      }
      preassemblyGapNotes.value = gaps;
      preassemblyDraftSavedAt.value = draft.updatedAt || null;

      const validIds = draft.selectedNodeIds.filter((id) => nodeById.value.has(id));
      if (validIds.length > 0 || draft.selectedNodeIds.length === 0) {
        checkedIds.clear();
        for (const id of validIds) checkedIds.add(id);
        previewNodeId.value = validIds[0] ?? null;
        emit('notify', { text: `已恢复预组草稿（${validIds.length} 章）`, kind: 'info' });
        return;
      }
    }
    resetDefaultPreassemblySelection();
  } catch (err) {
    emit('notify', { text: `读取预组草稿失败：${formatError(err)}`, kind: 'error' });
  } finally {
    readingDraft.value = false;
  }
}

watch([orderedPreassemblySelectedNodes, () => props.activePresetId, () => props.overrides],
  scheduleSavePmDraft, { deep: true });

function handleUpdateChapterNote(payload: { nodeId: number; body: string }) {
  if (payload.body.trim()) {
    preassemblyChapterNotes[payload.nodeId] = payload.body;
  } else {
    delete preassemblyChapterNotes[payload.nodeId];
  }
  scheduleSavePmDraft();
}

function handleAddGapNote(payload: {
  parentId: number | null;
  afterNodeId: number | null;
  beforeNodeId: number | null;
  anchorPreference: 'before' | 'after';
  body: string;
}) {
  preassemblyGapNotes.value.push({
    id: `gap-${Date.now()}-${gapNoteSeq++}`,
    kind: 'gap',
    parentId: payload.parentId,
    afterNodeId: payload.afterNodeId,
    beforeNodeId: payload.beforeNodeId,
    anchorPreference: payload.anchorPreference,
    sortOrder: preassemblyGapNotes.value.length,
    body: payload.body,
  });
  scheduleSavePmDraft();
}

function handleUpdateGapNote(payload: { id: string; body: string }) {
  const item = preassemblyGapNotes.value.find((g) => g.id === payload.id);
  if (item) {
    item.body = payload.body;
    scheduleSavePmDraft();
  }
}

function handleDeleteGapNote(id: string) {
  preassemblyGapNotes.value = preassemblyGapNotes.value.filter((g) => g.id !== id);
  scheduleSavePmDraft();
}

async function handleClearPmDraft() {
  preassemblyTitle.value = '';
  preassemblyGlobalNote.value = '';
  for (const k of Object.keys(preassemblyChapterNotes)) delete preassemblyChapterNotes[Number(k)];
  preassemblyGapNotes.value = [];
  preassemblyDraftSavedAt.value = null;
  resetDefaultPreassemblySelection();
  if (!(await savePmDraftNow())) return;
  emit('notify', { text: '已重置预组草稿与默认选章（全选普通章、不选并行章）', kind: 'info' });
}

async function handleExportPreassemblyPackage() {
  const selectedIds = orderedPreassemblySelectedNodes.value.map((n) => n.id);
  if (selectedIds.length === 0) {
    emit('notify', { text: '请先勾选至少一个章节后再生成预组文件', kind: 'error' });
    return;
  }
  const titleText = preassemblyTitle.value.trim() || `${activePreset.value?.name ?? ''}说明书预组`;
  exportingPreassembly.value = true;
  try {
    const targetPath = await preassemblyApi.pickPreassemblySavePath(titleText);
    if (!targetPath) return;
    const res = await preassemblyApi.exportFromMaster({
      title: titleText,
      selectedNodeIds: selectedIds,
      activePresetId: props.activePresetId,
      overrides: { ...props.overrides },
      notes: buildPreassemblyDraftNotes(),
      targetPath,
    });
    await savePmDraftNow();
    emit('notify', {
      text: `已生成预组文件（${res.nodeCount} 章，${res.noteCount} 条备注，${(res.bytesLen / 1024).toFixed(1)} KB）：${res.path}`,
      kind: 'success',
    });
  } catch (err) {
    emit('notify', {
      text: `生成预组文件失败：${formatError(err)}`,
      kind: 'error',
    });
  } finally {
    exportingPreassembly.value = false;
  }
}

defineExpose({
  enterPreassemblyMode,
  exportingPreassembly,
  flushDraft,
});

interface ParallelGroupInfo {
  parentId: number;
  parentTitle: string;
  options: TreeNode[];
  selectedCount: number;
}

function collectSubtreeFragmentIds(node: TreeNode, includeParallel = false, out: number[] = []): number[] {
  if (isPreassemblyMode.value || node.hasFragment) out.push(node.id);
  for (const c of node.children) {
    if (includeParallel || c.kind !== 'parallel') {
      collectSubtreeFragmentIds(c, includeParallel, out);
    }
  }
  return out;
}

const parallelGroups = computed<ParallelGroupInfo[]>(() => {
  const groups: ParallelGroupInfo[] = [];
  function walk(list: TreeNode[]) {
    for (const n of list) {
      const pChildren = n.children.filter((c) => c.kind === 'parallel');
      if (pChildren.length > 0) {
        let selectedCount = 0;
        for (const opt of pChildren) {
          const ids = collectSubtreeFragmentIds(opt, true);
          if (ids.some((id) => checkedIds.has(id))) selectedCount++;
        }
        groups.push({
          parentId: n.id,
          parentTitle: n.title,
          options: pChildren,
          selectedCount,
        });
      }
      walk(n.children);
    }
  }
  walk(treeRoots.value);
  return groups;
});

const unselectedParallelGroups = computed(() =>
  parallelGroups.value.filter((g) => g.selectedCount === 0)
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

function matchesTreeFilter(node: TreeNode, q: string, effectiveTags: ReadonlySet<string>): boolean {
  if (treeFilter.value === 'selected' && !checkedIds.has(node.id)) return false;
  if (treeFilter.value === 'parallel' && node.kind !== 'parallel') return false;
  if (selectedFilterTag.value && !effectiveTags.has(selectedFilterTag.value)) return false;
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
    const eff = new Set(ancestorTags);
    for (const t of item.tags) eff.add(t);
    const children = filterTree(item.children, q, eff);
    if (matchesTreeFilter(item, q, eff) || children.length > 0) {
      out.push({ ...item, children });
    }
  }
  return out;
}

const visibleTree = computed(() => filterTree(treeRoots.value, searchQuery.value.trim().toLowerCase()));

// ==================== Selection Actions ====================
function toggleNormalNode(node: TreeNode) {
  const ids = collectSubtreeFragmentIds(node, false);
  if (ids.length === 0) return;
  const allChecked = ids.every((id) => checkedIds.has(id));
  if (allChecked) {
    for (const id of ids) checkedIds.delete(id);
  } else {
    for (const id of ids) checkedIds.add(id);
  }
  previewNodeId.value = node.id;
  scheduleSavePmDraft();
}

function toggleParallelOption(payload: { node: TreeNode; parentId: number }) {
  const { node, parentId } = payload;
  const parent = treeNodeById.value.get(parentId);
  const targetIds = collectSubtreeFragmentIds(node, false);
  if (targetIds.length === 0) return;

  const isCurrentlySelected = targetIds.some((id) => checkedIds.has(id));
  const isMulti = multiSelectParents.has(parentId);

  if (isCurrentlySelected) {
    // Deselect this option and its subtree
    const allSubIds = collectSubtreeFragmentIds(node, true);
    for (const id of allSubIds) checkedIds.delete(id);
  } else {
    if (!isMulti && parent) {
      // Single-select mode: deselect sibling parallel branches cleanly
      for (const sib of parent.children) {
        if (sib.kind === 'parallel' && sib.id !== node.id) {
          const sibIds = collectSubtreeFragmentIds(sib, true);
          for (const id of sibIds) checkedIds.delete(id);
        }
      }
    }
    for (const id of targetIds) checkedIds.add(id);
  }
  previewNodeId.value = node.id;
  scheduleSavePmDraft();
}

function toggleParallelMulti(parentId: number) {
  if (multiSelectParents.has(parentId)) {
    multiSelectParents.delete(parentId);
    // When switching back to single-select, keep only the first selected parallel sibling if >1 were checked
    const parent = treeNodeById.value.get(parentId);
    if (parent) {
      let keptFirst = false;
      for (const sib of parent.children) {
        if (sib.kind !== 'parallel') continue;
        const sibIds = collectSubtreeFragmentIds(sib, true);
        const hasChecked = sibIds.some((id) => checkedIds.has(id));
        if (hasChecked) {
          if (!keptFirst) {
            keptFirst = true;
          } else {
            for (const id of sibIds) checkedIds.delete(id);
          }
        }
      }
    }
  } else {
    multiSelectParents.add(parentId);
  }
}

function selectAllNormalChapters() {
  function walk(list: TreeNode[]) {
    for (const n of list) {
      if (n.kind === 'parallel') continue;
      if (isPreassemblyMode.value || n.hasFragment) checkedIds.add(n.id);
      walk(n.children);
    }
  }
  walk(treeRoots.value);
  if (orderedCheckedNodeIds.value.length > 0 && previewNodeId.value === null) {
    previewNodeId.value = orderedCheckedNodeIds.value[0];
  }
  scheduleSavePmDraft();
}

function clearAllSelections() {
  checkedIds.clear();
}

function selectChaptersByTag(tag: string) {
  let added = 0;
  function walk(list: TreeNode[], ancestorHasTag: boolean) {
    for (const n of list) {
      const hasTag = ancestorHasTag || n.tags.includes(tag);
      if (hasTag && (isPreassemblyMode.value || n.hasFragment)) {
        if (n.kind === 'parallel' && n.parentId !== null && !multiSelectParents.has(n.parentId)) {
          // Respect single-select: clear sibling parallels first
          const parent = treeNodeById.value.get(n.parentId);
          if (parent) {
            for (const sib of parent.children) {
              if (sib.kind === 'parallel' && sib.id !== n.id) {
                for (const id of collectSubtreeFragmentIds(sib, true)) checkedIds.delete(id);
              }
            }
          }
        }
        if (!checkedIds.has(n.id)) added++;
        checkedIds.add(n.id);
      }
      walk(n.children, hasTag);
    }
  }
  walk(treeRoots.value, false);
  emit('notify', {
    text: added > 0 ? `已按标签「${tag}」新增勾选 ${added} 个章节` : `标签「${tag}」匹配的章节已在勾选列表中`,
    kind: 'info',
  });
}

function jumpToNextUnselectedParallelGroup() {
  const target = unselectedParallelGroups.value[0];
  if (!target) return;
  // Expand ancestors up to parentId
  let cur: number | null = target.parentId;
  while (cur !== null) {
    expandedIds.add(cur);
    cur = nodeById.value.get(cur)?.parentId ?? null;
  }
  // Reset conflicting filters so the group is visible
  treeFilter.value = 'all';
  searchQuery.value = '';
  selectedFilterTag.value = null;
  if (target.options[0]) {
    previewNodeId.value = target.options[0].id;
    previewMode.value = 'single';
  }
  requestAnimationFrame(() => {
    const el = treeScrollRef.value?.querySelector<HTMLElement>(
      `[data-parallel-group-id="${target.parentId}"]`
    );
    el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  });
}

function toggleExpand(id: number) {
  if (expandedIds.has(id)) expandedIds.delete(id);
  else expandedIds.add(id);
}

// ==================== Preview Engine (Single Chapter & Full Flow) ====================
const previewMode = ref<'single' | 'flow'>('single');
const singleSubView = ref<'html' | 'text' | 'images'>('html');
const flowSubView = ref<'html' | 'text'>('html');
const previewNodeId = ref<number | null>(null);

const fallbackToDefaultLang = ref(false);
const effectiveAssemblyLang = computed(() => props.activeLang ?? 'zh');
const activeLangName = computed(
  () => props.languages?.find((l) => l.code === effectiveAssemblyLang.value)?.name ?? effectiveAssemblyLang.value,
);
const isNonDefaultLang = computed(() => effectiveAssemblyLang.value !== 'zh');

function nodeHasEffectiveFragment(node: Pick<NodeSummary, 'hasFragment' | 'availableLangs'> | undefined): boolean {
  if (!node) return false;
  if (node.hasFragment) return true;
  return fallbackToDefaultLang.value && isNonDefaultLang.value && (node.availableLangs?.includes('zh') ?? false);
}

function effectiveLangForNode(nodeId: number): string {
  const summary = nodeById.value.get(nodeId);
  if (summary && !summary.hasFragment && fallbackToDefaultLang.value && isNonDefaultLang.value) {
    return 'zh';
  }
  return effectiveAssemblyLang.value;
}

const missingTargetLangNodes = computed(() =>
  props.nodes.filter((n) => (n.availableLangs?.length ?? 0) > 0 && !n.hasFragment),
);

function clearLanguageCaches() {
  for (const key of Object.keys(fragmentCache)) delete fragmentCache[Number(key)];
  for (const key of Object.keys(imageCache)) delete imageCache[Number(key)];
  for (const key of Object.keys(imageErrorMap)) delete imageErrorMap[Number(key)];
  loadingFragments.clear();
  loadingImages.clear();
}

watch([effectiveAssemblyLang, fallbackToDefaultLang], () => {
  if (!isNonDefaultLang.value && fallbackToDefaultLang.value) {
    fallbackToDefaultLang.value = false;
    return;
  }
  clearLanguageCaches();
  scheduleRefreshPreviews();
});

// Fragment HTML/detail & images cache (avoids re-fetching on every variable keystroke)
const fragmentCache = reactive<Record<number, FragmentDetail | null>>({});
const loadingFragments = reactive(new Set<number>());
const imageCache = reactive<Record<number, FragmentImageDto[]>>({});
const loadingImages = reactive(new Set<number>());
const imageErrorMap = reactive<Record<number, string | null>>({});

const focusedImages = computed<FragmentImageDto[]>(() =>
  previewNodeId.value !== null ? (imageCache[previewNodeId.value] ?? []) : []
);

async function ensureFocusedImagesLoaded(nodeId: number) {
  if (nodeId in imageCache || loadingImages.has(nodeId)) return;
  if (!nodeHasEffectiveFragment(nodeById.value.get(nodeId))) {
    imageCache[nodeId] = [];
    return;
  }
  loadingImages.add(nodeId);
  imageErrorMap[nodeId] = null;
  try {
    imageCache[nodeId] = await api.listFragmentImages(nodeId, effectiveLangForNode(nodeId));
  } catch (err) {
    imageErrorMap[nodeId] = formatError(err);
  } finally {
    loadingImages.delete(nodeId);
  }
}

// Single-chapter live render preview (works even when the focused chapter is NOT yet checked!)
const focusedRenderPreview = ref<RenderPreviewResult | null>(null);
const loadingFocusedPreview = ref(false);

// Whole-assembly backend preview result
const assemblyPreview = ref<ManualAssemblyPreviewResult | null>(null);
const loadingAssemblyPreview = ref(false);
const allowUnresolvedExport = ref(false);
const exportingManual = ref(false);

const focusedNode = computed(() =>
  previewNodeId.value !== null ? (treeNodeById.value.get(previewNodeId.value) ?? null) : null
);

const focusedFragment = computed(() =>
  previewNodeId.value !== null ? (fragmentCache[previewNodeId.value] ?? null) : null
);

// Quick sibling switcher when previewing a parallel option OR a parent with parallel children
const focusedParallelSiblings = computed<{ parentId: number; options: TreeNode[] } | null>(() => {
  const node = focusedNode.value;
  if (!node) return null;
  if (node.kind === 'parallel' && node.parentId !== null) {
    const parent = treeNodeById.value.get(node.parentId);
    if (!parent) return null;
    const options = parent.children.filter((c) => c.kind === 'parallel');
    return options.length > 0 ? { parentId: parent.id, options } : null;
  }
  const ownParallels = node.children.filter((c) => c.kind === 'parallel');
  if (ownParallels.length > 0) {
    return { parentId: node.id, options: ownParallels };
  }
  return null;
});

const isFocusedChecked = computed(() => {
  const node = focusedNode.value;
  if (!node) return false;
  if (node.hasFragment) return checkedIds.has(node.id);
  const subIds = collectSubtreeFragmentIds(node, false);
  return subIds.length > 0 && subIds.every((id) => checkedIds.has(id));
});

function toggleFocusedSelection() {
  const node = focusedNode.value;
  if (!node) return;
  if (node.kind === 'parallel' && node.parentId !== null) {
    toggleParallelOption({ node, parentId: node.parentId });
  } else {
    toggleNormalNode(node);
  }
}

async function ensureFragmentCached(nodeId: number) {
  if (nodeId in fragmentCache || loadingFragments.has(nodeId)) return;
  const summary = nodeById.value.get(nodeId);
  if (!nodeHasEffectiveFragment(summary)) {
    fragmentCache[nodeId] = null;
    return;
  }
  loadingFragments.add(nodeId);
  try {
    fragmentCache[nodeId] = await api.getFragment(nodeId, effectiveLangForNode(nodeId));
  } catch {
    fragmentCache[nodeId] = null;
  } finally {
    loadingFragments.delete(nodeId);
  }
}

async function ensureFragmentsBatch(nodeIds: number[]) {
  const missing = nodeIds.filter(
    (id) => !(id in fragmentCache) && !loadingFragments.has(id) && nodeHasEffectiveFragment(nodeById.value.get(id))
  );
  if (missing.length === 0) return;
  const concurrency = 4;
  let cursor = 0;
  async function worker() {
    while (cursor < missing.length) {
      const id = missing[cursor++];
      await ensureFragmentCached(id);
    }
  }
  await Promise.all(Array.from({ length: Math.min(concurrency, missing.length) }, () => worker()));
}

function getOverridesPayload(): Record<string, string> | null {
  const keys = Object.keys(props.overrides);
  return keys.length > 0 ? { ...props.overrides } : null;
}

let focusedPreviewSeq = 0;
async function refreshFocusedPreview() {
  const nodeId = previewNodeId.value;
  const seq = ++focusedPreviewSeq;
  if (nodeId === null || !nodeHasEffectiveFragment(nodeById.value.get(nodeId))) {
    focusedRenderPreview.value = null;
    return;
  }
  loadingFocusedPreview.value = true;
  try {
    const [, preview] = await Promise.all([
      ensureFragmentCached(nodeId),
      api.previewRenderedFragment(
        nodeId,
        props.activePresetId,
        getOverridesPayload(),
        effectiveLangForNode(nodeId)
      ),
    ]);
    if (seq !== focusedPreviewSeq) return;
    focusedRenderPreview.value = preview;
    // If HTML preview is missing for this chapter, automatically show text preview so it's never blank
    const frag = fragmentCache[nodeId];
    if (frag && !frag.previewHtml && singleSubView.value === 'html') {
      singleSubView.value = 'text';
    }
  } catch {
    if (seq === focusedPreviewSeq) focusedRenderPreview.value = null;
  } finally {
    if (seq === focusedPreviewSeq) loadingFocusedPreview.value = false;
  }
}

let assemblyPreviewSeq = 0;
async function refreshAssemblyPreview() {
  const ids = orderedCheckedNodeIds.value;
  const seq = ++assemblyPreviewSeq;
  if (ids.length === 0 || (isPreassemblyMode.value && previewMode.value !== 'flow')) {
    loadingAssemblyPreview.value = false;
    assemblyPreview.value = null;
    return;
  }
  loadingAssemblyPreview.value = true;
  try {
    const res = await api.previewManualAssembly(
      ids,
      props.activePresetId,
      getOverridesPayload(),
      effectiveAssemblyLang.value,
      fallbackToDefaultLang.value
    );
    if (seq !== assemblyPreviewSeq) return;
    assemblyPreview.value = res;
    if (previewMode.value === 'flow' && flowSubView.value === 'html') {
      void ensureFragmentsBatch(ids);
    }
  } catch (err) {
    if (seq === assemblyPreviewSeq) {
      emit('notify', { text: `组装预览计算失败：${formatError(err)}`, kind: 'error' });
    }
  } finally {
    if (seq === assemblyPreviewSeq) loadingAssemblyPreview.value = false;
  }
}

let refreshTimer: ReturnType<typeof setTimeout> | null = null;
function scheduleRefreshPreviews() {
  if (refreshTimer) clearTimeout(refreshTimer);
  refreshTimer = setTimeout(() => {
    void refreshAssemblyPreview();
    void refreshFocusedPreview();
  }, 150);
}

watch(previewNodeId, (id) => {
  void refreshFocusedPreview();
  if (id !== null && previewMode.value === 'single' && singleSubView.value === 'images') {
    void ensureFocusedImagesLoaded(id);
  }
});

watch([previewMode, singleSubView], ([mode, sub]) => {
  if (mode === 'single' && sub === 'images' && previewNodeId.value !== null) {
    void ensureFocusedImagesLoaded(previewNodeId.value);
  }
});

watch([orderedCheckedNodeIds, () => !isPreassemblyMode.value || previewMode.value === 'flow'], ([ids]) => {
  void refreshAssemblyPreview();
  if (previewMode.value === 'flow' && flowSubView.value === 'html' && ids.length > 0) {
    void ensureFragmentsBatch(ids);
  }
});

watch([previewMode, flowSubView], ([mode, sub]) => {
  if (mode === 'flow' && sub === 'html' && orderedCheckedNodeIds.value.length > 0) {
    void ensureFragmentsBatch(orderedCheckedNodeIds.value);
  }
});

watch(
  () => props.activePresetId,
  () => {
    scheduleRefreshPreviews();
  }
);

watch(
  () => props.presets,
  () => {
    scheduleRefreshPreviews();
  }
);

watch(
  () => ({ ...props.overrides }),
  () => {
    scheduleRefreshPreviews();
  },
  { deep: true }
);

// ==================== Sandboxed HTML Preview Documents ====================
function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

const { wordPageLayout } = useWordPageLayout();
const wordPageLayoutError = computed(() => validateWordPageLayout(wordPageLayout.value));
const wordPageLayoutSummary = computed(() => formatWordPageLayoutSummary(wordPageLayout.value));

const focusedLayoutColumns = computed<LayoutColumns>(() =>
  normalizeLayoutColumns(focusedNode.value?.layoutColumns)
);

const checkedTwoColumnCount = computed(() =>
  orderedCheckedNodeIds.value.filter(
    (id) => normalizeLayoutColumns(nodeById.value.get(id)?.layoutColumns) === 2
  ).length
);

function setFocusedLayoutColumns(cols: LayoutColumns) {
  if (!focusedNode.value || focusedLayoutColumns.value === cols) return;
  emit('update-node-columns', { nodeId: focusedNode.value.id, layoutColumns: cols });
}

const singleHtmlSrcDoc = computed(() => {
  const html = focusedFragment.value?.previewHtml;
  if (!html) return '';
  const colClass = focusedLayoutColumns.value === 2 ? 'tm-columns-2' : 'tm-columns-1';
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
    <div class="${colClass}">${html}</div>
  </div>
</body>
</html>`;
});

const flowHtmlLoadingCount = computed(() =>
  orderedCheckedNodeIds.value.filter((id) => loadingFragments.has(id)).length
);

const combinedFlowHtmlDoc = computed(() => {
  const chapters = assemblyPreview.value?.chapters ?? [];
  if (chapters.length === 0) return '';
  const layout = wordPageLayout.value;
  const layoutCss = buildWordColumnsCss(layout);
  const breakLabel = layout.sectionBreakMode === 'next_page' ? '下一页分节符' : '连续分节符';

  const tocLinks = chapters
    .map((ch, idx) => {
      const cols = normalizeLayoutColumns(nodeById.value.get(ch.nodeId)?.layoutColumns ?? ch.layoutColumns);
      const colBadge = cols === 2 ? '<span class="toc-col">2栏</span>' : '';
      return `<a class="toc-chip" href="#asm-ch-${ch.nodeId}"><span class="toc-num">${idx + 1}</span>${escapeHtml(ch.title)}${colBadge}</a>`;
    })
    .join('');

  let prevCols: LayoutColumns | null = null;
  const sections = chapters
    .map((ch, idx) => {
      const frag = fragmentCache[ch.nodeId];
      const cols = normalizeLayoutColumns(nodeById.value.get(ch.nodeId)?.layoutColumns ?? ch.layoutColumns);
      const sectionBreakBanner =
        prevCols !== null && prevCols !== cols
          ? `<div class="section-break-bar"><span>${breakLabel} · 切换为${cols === 2 ? '两栏' : '单栏'}</span></div>`
          : '';
      prevCols = cols;

      const badges: string[] = [];
      if (cols === 2) {
        badges.push(`<span class="badge badge-indigo">两栏</span>`);
      }
      if (ch.kind === 'parallel') {
        badges.push(`<span class="badge badge-violet">并行子章节</span>`);
      }
      if (ch.replacedCount > 0) {
        badges.push(`<span class="badge badge-emerald">预计替换 ${ch.replacedCount} 处</span>`);
      }
      if (ch.conflicts.length > 0) {
        badges.push(`<span class="badge badge-rose">冲突 ${ch.conflicts.length}</span>`);
      } else if (ch.unresolvedBindings.length > 0) {
        badges.push(`<span class="badge badge-amber">失效 ${ch.unresolvedBindings.length}</span>`);
      }

      const colClass = cols === 2 ? 'tm-columns-2' : 'tm-columns-1';
      let bodyHtml = '';
      if (frag?.previewHtml) {
        bodyHtml = `<div class="chapter-html ${colClass}">${frag.previewHtml}</div>`;
      } else if (loadingFragments.has(ch.nodeId)) {
        bodyHtml = `<div class="chapter-fallback">正在加载图文预览缓存...</div>`;
      } else {
        const lines = ch.segmentPreviews
          .map((sp) => `<p class="${sp.changedCount > 0 ? 'seg-changed' : ''}">${escapeHtml(sp.renderedText)}</p>`)
          .join('');
        bodyHtml = `<div class="chapter-text-fallback ${colClass}">${lines || '<p class="muted">（无文本段落）</p>'}</div>`;
      }

      return `${sectionBreakBanner}<section id="asm-ch-${ch.nodeId}" class="chapter-section">
        <div class="chapter-bar">
          <div class="chapter-title"><span class="chapter-idx">#${idx + 1}</span>${escapeHtml(ch.title)}</div>
          <div class="chapter-badges">${badges.join('')}</div>
        </div>
        ${bodyHtml}
      </section>`;
    })
    .join('');

  return `<!doctype html>
<html>
<head>
<meta charset="utf-8" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline';" />
<style>
  html { scroll-behavior: smooth; }
  body { font-family: "Microsoft YaHei", SimSun, sans-serif; font-size: 13px; line-height: 1.55; color: #1e293b; margin: 0; padding: 16px 14px 40px; background: #edf2f7; }
  .toc { max-width: 860px; margin: 0 auto 14px; display: flex; flex-wrap: wrap; gap: 6px; padding: 10px 12px; background: #fff; border: 1px solid #e2e8f0; border-radius: 10px; }
  .toc-chip { display: inline-flex; align-items: center; gap: 5px; padding: 3px 8px; border-radius: 6px; background: #f1f5f9; color: #334155; text-decoration: none; font-size: 11px; }
  .toc-chip:hover { background: #dbeafe; color: #1d4ed8; }
  .toc-num { font-family: Consolas, monospace; font-weight: 700; color: #64748b; }
  .toc-col { background: #e0e7ff; color: #4338ca; padding: 0 4px; border-radius: 4px; font-size: 9px; font-weight: 600; }
  .chapter-section { padding: 14px 0 18px; border-bottom: 1px dashed #cbd5e1; }
  .chapter-section:first-child { padding-top: 0; }
  .chapter-section:last-child { border-bottom: none; padding-bottom: 0; }
  .section-break-bar { display: flex; align-items: center; gap: 8px; margin: 14px 0 6px; color: #4338ca; font-size: 10px; font-weight: 600; }
  .section-break-bar::before, .section-break-bar::after { content: ""; flex: 1; border-top: 1px dashed #818cf8; }
  .chapter-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 10px; margin-bottom: 12px; background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 8px; font-size: 11px; }
  .chapter-title { font-weight: 600; color: #0f172a; display: flex; align-items: center; gap: 6px; }
  .chapter-idx { font-family: Consolas, monospace; color: #2563eb; background: #eff6ff; padding: 1px 6px; border-radius: 4px; }
  .chapter-badges { display: flex; flex-wrap: wrap; gap: 4px; }
  .badge { padding: 1px 6px; border-radius: 999px; font-size: 10px; font-weight: 600; }
  .badge-indigo { background: #e0e7ff; color: #3730a3; }
  .badge-violet { background: #ede9fe; color: #6d28d9; }
  .badge-emerald { background: #d1fae5; color: #047857; }
  .badge-rose { background: #ffe4e6; color: #be123c; }
  .badge-amber { background: #fef3c7; color: #b45309; }
  .chapter-html table { border-collapse: collapse; max-width: 100%; }
  .chapter-html td, .chapter-html th { border: 1px solid #cbd5e1; padding: 4px 8px; }
  .chapter-html img { max-width: 100%; height: auto; }
  .chapter-fallback { padding: 16px; text-align: center; color: #94a3b8; font-size: 12px; }
  .chapter-text-fallback p { margin: 4px 0; white-space: pre-wrap; }
  .seg-changed { background: #ecfdf5; color: #065f46; padding: 2px 6px; border-radius: 4px; }
  .muted { color: #94a3b8; }
  ${layoutCss}
</style>
</head>
<body>
  <nav class="toc">${tocLinks}</nav>
  <article class="tm-word-paper">${sections}</article>
</body>
</html>`;
});

// ==================== Variables Panel Helpers ====================
const activePreset = computed(
  () => props.presets.find((p) => p.id === props.activePresetId) ?? null
);

const groupedAssemblyVariables = computed(() => {
  const list = assemblyPreview.value?.variables ?? [];
  const map = new Map<string, AssemblyVariableUsageDto[]>();
  for (const v of list) {
    const cat = v.category || '通用';
    if (!map.has(cat)) map.set(cat, []);
    map.get(cat)!.push(v);
  }
  return Array.from(map.entries()).map(([category, items]) => ({ category, items }));
});

const highlightedNodeIdSet = computed<Set<number> | null>(() => {
  if (highlightedVarId.value === null || !assemblyPreview.value) return null;
  const found = assemblyPreview.value.variables.find((v) => v.variableId === highlightedVarId.value);
  return found ? new Set(found.nodeIds) : null;
});

const varDescById = computed(() => {
  const map = new Map<number, string>();
  for (const v of props.variables) map.set(v.id, v.description);
  return map;
});

const noteDrafts = reactive<Record<number, string>>({});
const dirtyNoteVarIds = reactive(new Set<number>());
const inFlightNoteVarIds = reactive(new Set<number>());

watch(
  [() => props.variables, () => assemblyPreview.value?.variables],
  () => {
    const items = assemblyPreview.value?.variables ?? [];
    for (const item of items) {
      if (!dirtyNoteVarIds.has(item.variableId) && !inFlightNoteVarIds.has(item.variableId)) {
        noteDrafts[item.variableId] = varDescById.value.get(item.variableId) ?? item.description ?? '';
      }
    }
  },
  { immediate: true }
);

function onAssemblyVarNoteInput(variableId: number) {
  dirtyNoteVarIds.add(variableId);
}

function resetAssemblyVarNote(v: AssemblyVariableUsageDto) {
  dirtyNoteVarIds.delete(v.variableId);
  noteDrafts[v.variableId] = varDescById.value.get(v.variableId) ?? v.description ?? '';
}

function commitAssemblyVarNote(v: AssemblyVariableUsageDto) {
  const next = (noteDrafts[v.variableId] ?? '').trim();
  const prev = (varDescById.value.get(v.variableId) ?? v.description ?? '').trim();
  if (next === prev && !inFlightNoteVarIds.has(v.variableId)) {
    dirtyNoteVarIds.delete(v.variableId);
    noteDrafts[v.variableId] = prev;
    return;
  }
  const variableId = v.variableId;
  inFlightNoteVarIds.add(variableId);
  emit('update-variable-description', {
    variableId,
    description: next,
    done: (ok) => {
      inFlightNoteVarIds.delete(variableId);
      if (ok && (noteDrafts[variableId] ?? '').trim() === next) {
        dirtyNoteVarIds.delete(variableId);
        noteDrafts[variableId] = next;
      }
    },
  });
}

function getEffectiveValue(v: AssemblyVariableUsageDto): string {
  const key = String(v.variableId);
  if (key in props.overrides) return props.overrides[key];
  if (activePreset.value && key in activePreset.value.values) {
    return activePreset.value.values[key];
  }
  return v.defaultValue;
}

function isOverridden(variableId: number): boolean {
  return String(variableId) in props.overrides;
}

const conflictChapters = computed<AssemblyChapterPreviewDto[]>(() =>
  (assemblyPreview.value?.chapters ?? []).filter((c) => c.conflicts.length > 0)
);

const unresolvedChapters = computed<AssemblyChapterPreviewDto[]>(() =>
  (assemblyPreview.value?.chapters ?? []).filter((c) => c.unresolvedBindings.length > 0)
);

const focusedChangedSegments = computed(() =>
  (focusedRenderPreview.value?.segmentPreviews ?? []).filter((s) => s.changedCount > 0)
);

// ==================== Export & Queue Actions ====================
async function handleExportAssembledWord() {
  const ids = orderedCheckedNodeIds.value;
  if (ids.length === 0) {
    emit('notify', { text: '请先在左侧勾选至少一个章节再导出', kind: 'info' });
    return;
  }
  if (conflictChapters.value.length > 0) {
    emit('notify', {
      text: `有 ${conflictChapters.value.length} 个章节存在变量重叠冲突，请先修复冲突后再导出`,
      kind: 'error',
    });
    return;
  }
  if (unresolvedChapters.value.length > 0 && !allowUnresolvedExport.value) {
    emit('notify', {
      text: `有 ${unresolvedChapters.value.length} 个章节存在失效/未匹配锚点，请先修复或勾选「忽略失效项继续组装导出」`,
      kind: 'info',
    });
    return;
  }

  if (wordPageLayoutError.value) {
    emit('notify', { text: `页面格式设置无效：${wordPageLayoutError.value}`, kind: 'error' });
    return;
  }

  const presetLabel = activePreset.value?.name?.trim();
  const langSuffix = isNonDefaultLang.value ? `-${effectiveAssemblyLang.value.toUpperCase()}` : '';
  const defaultName = presetLabel ? `说明书组装-${presetLabel}${langSuffix}` : `说明书组装成品${langSuffix}`;

  try {
    const targetPath = await api.pickAssemblyWordSavePath(defaultName);
    if (!targetPath) return;

    persistSelectionSnapshot();
    exportingManual.value = true;
    const res = await api.exportAssembledManualToWord(
      ids,
      props.activePresetId,
      getOverridesPayload(),
      targetPath,
      allowUnresolvedExport.value,
      effectiveAssemblyLang.value,
      fallbackToDefaultLang.value,
      sanitizeWordPageLayout(wordPageLayout.value)
    );
    const fileName = res.path.split(/[\\/]/).pop() || res.path;
    const shapeInfo =
      res.totalShapeReplacedCount > 0 ? `，含 ${res.totalShapeReplacedCount} 处组合图标注` : '';
    const sizeText =
      res.bytesLen >= 1024 * 1024
        ? `${(res.bytesLen / (1024 * 1024)).toFixed(2)} MB`
        : `${(res.bytesLen / 1024).toFixed(1)} KB`;
    emit('notify', {
      text: `整份说明书已导出「${fileName}」（共 ${res.chapterCount} 章，${sizeText}，替换 ${res.totalReplacedCount} 处${shapeInfo}）`,
      kind: 'success',
    });
  } catch (err) {
    emit('notify', { text: `组装导出失败：${formatError(err)}`, kind: 'error' });
  } finally {
    exportingManual.value = false;
  }
}

function handleSendToCopyQueue() {
  const ids = orderedCheckedNodeIds.value;
  if (ids.length === 0) return;
  persistSelectionSnapshot();
  emit('send-to-queue', ids);
}

function scrollFlowTextToChapter(nodeId: number) {
  const el = document.getElementById(`asm-flow-text-${nodeId}`);
  el?.scrollIntoView({ behavior: 'smooth', block: 'start' });
}

function removeChapterFromSelection(nodeId: number) {
  checkedIds.delete(nodeId);
}

// ==================== Lifecycle ====================
function syncContainerWidth() {
  containerWidth.value = containerRef.value?.clientWidth || window.innerWidth;
}

function onBeforeWindowUnload() {
  persistSelectionSnapshot();
}

onMounted(() => {
  savedSelection.value = loadSavedSelectionFromStorage();
  for (const n of props.nodes) expandedIds.add(n.id);
  // Pre-focus the first chapter with a fragment for immediate preview (without checking it!)
  const firstFragNode = props.nodes.find((n) => n.hasFragment) ?? props.nodes[0] ?? null;
  if (firstFragNode) {
    previewNodeId.value = firstFragNode.id;
  }

  syncContainerWidth();
  if (typeof ResizeObserver !== 'undefined' && containerRef.value) {
    resizeObserver = new ResizeObserver(() => syncContainerWidth());
    resizeObserver.observe(containerRef.value);
  }
  window.addEventListener('resize', syncContainerWidth);
  window.addEventListener('beforeunload', onBeforeWindowUnload);
});

onBeforeUnmount(() => {
  persistSelectionSnapshot();
  if (draftSaveTimer) void savePmDraftNow();
  if (refreshTimer) clearTimeout(refreshTimer);
  stopResize(false);
  resizeObserver?.disconnect();
  resizeObserver = null;
  window.removeEventListener('resize', syncContainerWidth);
  window.removeEventListener('beforeunload', onBeforeWindowUnload);
});
</script>

<template>
  <div ref="containerRef" class="flex min-h-0 flex-1 overflow-hidden bg-slate-50">
    <!-- ==================== LEFT COLUMN: Chapter & Parallel Branch Selector ==================== -->
    <aside
      :style="{ width: `${paneWidths.left}px` }"
      class="flex h-full min-w-0 shrink-0 flex-col bg-white"
    >
      <!-- Top Controls -->
      <div class="border-b border-slate-200 p-3 space-y-2.5">
        <!-- Mode Switcher: Regular Assembly vs PM Pre-Assembly -->
        <div class="grid grid-cols-2 gap-1 rounded-lg bg-slate-100 p-1 text-xs font-semibold">
          <button
            type="button"
            class="inline-flex items-center justify-center gap-1 rounded-md py-1.5 transition-colors"
            :class="
              !isPreassemblyMode
                ? 'bg-white text-blue-700 shadow-2xs'
                : 'text-slate-600 hover:text-slate-900'
            "
            @click="leavePreassemblyMode"
          >
            <Layers class="h-3.5 w-3.5 shrink-0" />
            常规组装
          </button>
          <button
            type="button"
            class="inline-flex items-center justify-center gap-1 rounded-md py-1.5 transition-colors"
            :class="
              isPreassemblyMode
                ? 'bg-indigo-600 text-white shadow-2xs'
                : 'text-slate-600 hover:text-indigo-700'
            "
            @click="enterPreassemblyMode()"
          >
            <PackagePlus class="h-3.5 w-3.5 shrink-0" />
            发起预组
          </button>
        </div>

        <!-- Target Language Selector -->
        <div
          v-if="(languages?.length ?? 0) > 0"
          class="space-y-1.5 rounded-lg border border-slate-200 bg-slate-50/70 p-2 text-xs"
        >
          <div class="flex items-center justify-between gap-2">
            <span class="shrink-0 font-medium text-slate-600">组装语种：</span>
            <select
              :value="effectiveAssemblyLang"
              class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-1 text-xs font-medium text-slate-800 focus:border-blue-500 focus:outline-none"
              @change="emit('change-lang', ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="l in languages" :key="l.code" :value="l.code">
                {{ l.name }} ({{ l.code }}) · {{ l.fragmentCount }} 章
              </option>
            </select>
          </div>
          <label
            v-if="isNonDefaultLang"
            class="flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600 select-none"
          >
            <input
              v-model="fallbackToDefaultLang"
              type="checkbox"
              class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
            />
            <span>缺「{{ activeLangName }}」时自动回退使用中文原稿</span>
          </label>
          <div
            v-if="isNonDefaultLang && missingTargetLangNodes.length > 0"
            class="text-[11px] text-amber-700"
          >
            有 {{ missingTargetLangNodes.length }} 章暂缺「{{ activeLangName }}」
            <template v-if="fallbackToDefaultLang && (assemblyPreview?.fallbackNodeIds?.length ?? 0) > 0">
              （已选章节中 {{ assemblyPreview!.fallbackNodeIds.length }} 章将回退中文）
            </template>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-1.5">
            <Layers class="h-4 w-4 shrink-0" :class="isPreassemblyMode ? 'text-indigo-600' : 'text-blue-600'" />
            <h2 class="truncate text-xs font-semibold uppercase tracking-wider text-slate-700">
              {{ isPreassemblyMode ? '预组章节选择' : '组装章节选择' }}
            </h2>
            <span
              class="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-semibold"
              :class="isPreassemblyMode ? 'bg-indigo-100 text-indigo-700' : 'bg-blue-100 text-blue-700'"
            >
              已选 {{ isPreassemblyMode ? orderedPreassemblySelectedNodes.length : orderedCheckedNodeIds.length }}
            </span>
          </div>
        </div>

        <!-- Primary Quick Actions (Restore Last / Select All Normal / Clear) -->
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            v-if="!isPreassemblyMode"
            type="button"
            class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-2 py-1 text-[11px] font-medium transition-colors"
            :class="
              validSavedCount > 0
                ? 'border-blue-300 bg-blue-50 text-blue-700 hover:bg-blue-100'
                : 'cursor-not-allowed border-slate-200 bg-slate-50 text-slate-400'
            "
            :disabled="validSavedCount === 0"
            :title="
              validSavedCount > 0
                ? `恢复上一次组装勾选的 ${validSavedCount} 个章节及并行多选设置`
                : '暂无可恢复的上次勾选记录'
            "
            @click="restoreLastSelection"
          >
            <History class="h-3 w-3 shrink-0" />
            恢复上次勾选
            <span v-if="validSavedCount > 0" class="rounded bg-blue-600 px-1 py-0.1 text-[10px] text-white">
              {{ validSavedCount }}
            </span>
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-50"
            title="一键勾选全部常规章节（并行备选组保留由你手动选择）"
            @click="selectAllNormalChapters"
          >
            <CheckCheck class="h-3 w-3 shrink-0 text-emerald-600" />
            全选常规章
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2 py-1 text-[11px] text-slate-500 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600 disabled:opacity-40"
            :disabled="checkedIds.size === 0"
            @click="clearAllSelections"
          >
            <Trash2 class="h-3 w-3 shrink-0" />
            清空
          </button>
        </div>

        <!-- Search -->
        <div class="relative">
          <Search class="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
          <input
            v-model="searchQuery"
            type="text"
            placeholder="搜索章节标题、标签、正文..."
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

        <!-- Filter Pills -->
        <div class="flex flex-wrap items-center gap-1 text-[11px]">
          <button
            type="button"
            class="rounded px-2 py-0.5 transition-colors"
            :class="treeFilter === 'all' ? 'bg-slate-800 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
            @click="treeFilter = 'all'"
          >
            全部
          </button>
          <button
            type="button"
            class="rounded px-2 py-0.5 transition-colors"
            :class="treeFilter === 'selected' ? 'bg-blue-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
            @click="treeFilter = 'selected'"
          >
            已选 ({{ isPreassemblyMode ? orderedPreassemblySelectedNodes.length : orderedCheckedNodeIds.length }})
          </button>
          <button
            type="button"
            class="rounded px-2 py-0.5 transition-colors"
            :class="treeFilter === 'parallel' ? 'bg-violet-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
            @click="treeFilter = 'parallel'"
          >
            并行组 ({{ parallelGroups.length }})
          </button>
        </div>

        <!-- Tag Quick-Filter & Quick-Check -->
        <div v-if="allTagStats.length > 0" class="border-t border-slate-100 pt-2 space-y-1.5">
          <div class="flex flex-wrap items-center justify-between gap-1 text-[11px]">
            <span class="inline-flex items-center gap-1 text-slate-500">
              <Tag class="h-3 w-3 text-slate-400" />
              按标签筛选 / 快选
            </span>
            <div class="flex items-center gap-2">
              <button
                v-if="selectedFilterTag"
                type="button"
                class="font-medium text-blue-600 hover:text-blue-800"
                @click="selectChaptersByTag(selectedFilterTag)"
              >
                + 勾选匹配章
              </button>
              <button
                v-if="selectedFilterTag"
                type="button"
                class="text-slate-400 hover:text-slate-700"
                @click="selectedFilterTag = null"
              >
                清除
              </button>
            </div>
          </div>
          <div class="flex max-h-16 flex-wrap gap-1 overflow-y-auto pr-0.5">
            <button
              v-for="item in allTagStats"
              :key="item.name"
              type="button"
              class="inline-flex max-w-full items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium ring-1 transition-colors"
              :class="tagBadgeStyle(item.name, selectedFilterTag === item.name)"
              @click="selectedFilterTag = selectedFilterTag === item.name ? null : item.name"
            >
              <span class="truncate">{{ item.name }}</span>
              <span class="opacity-75">{{ item.count }}</span>
            </button>
          </div>
        </div>

        <!-- Parallel Group Progress Banner -->
        <div
          v-if="parallelGroups.length > 0"
          class="flex flex-wrap items-center justify-between gap-1.5 rounded-lg border px-2.5 py-1.5 text-[11px]"
          :class="
            unselectedParallelGroups.length > 0
              ? 'border-violet-200 bg-violet-50/80 text-violet-900'
              : 'border-emerald-200 bg-emerald-50/70 text-emerald-800'
          "
        >
          <span class="inline-flex items-center gap-1 font-medium">
            <GitBranch class="h-3.5 w-3.5 shrink-0" />
            <template v-if="unselectedParallelGroups.length > 0">
              还有 {{ unselectedParallelGroups.length }} / {{ parallelGroups.length }} 组并行章未选
            </template>
            <template v-else>
              全部 {{ parallelGroups.length }} 组并行备选已完成选择
            </template>
          </span>
          <button
            v-if="unselectedParallelGroups.length > 0"
            type="button"
            class="inline-flex shrink-0 items-center gap-0.5 rounded bg-violet-600 px-2 py-0.5 text-[10px] font-medium text-white hover:bg-violet-700"
            @click="jumpToNextUnselectedParallelGroup"
          >
            <Compass class="h-3 w-3" />
            定位未选组
          </button>
        </div>
      </div>

      <!-- Tree Selector Body -->
      <div ref="treeScrollRef" class="flex-1 overflow-x-hidden overflow-y-auto p-2">
        <div v-if="visibleTree.length === 0" class="py-14 text-center text-xs text-slate-400">
          暂无匹配的章节
        </div>
        <AssemblyTreeBranch
          v-else
          :items="visibleTree"
          :parent-id="null"
          :depth="0"
          :checked-ids="checkedIds"
          :expanded-ids="expandedIds"
          :multi-select-parents="multiSelectParents"
          :preview-node-id="previewNodeId"
          :highlighted-node-ids="highlightedNodeIdSet"
          :allow-empty-selection="isPreassemblyMode"
          :chapter-note-counts="isPreassemblyMode ? preassemblyChapterNoteCounts : undefined"
          @toggle-normal="toggleNormalNode"
          @toggle-parallel="toggleParallelOption"
          @toggle-parallel-multi="toggleParallelMulti"
          @toggle-expand="toggleExpand"
          @focus-preview="previewNodeId = $event.id; previewMode = 'single'"
        />
      </div>

      <!-- Footer Hint -->
      <div class="border-t border-slate-100 px-3 py-2 text-[11px] text-slate-400">
        点击任意章节可在中间实时预览；勾选左侧圆圈/方框纳入组装
      </div>
    </aside>

    <!-- Left Splitter -->
    <div
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label="调整组装目录宽度"
      title="左右拖拽调整宽度，双击恢复默认"
      class="group relative z-20 flex w-1.5 shrink-0 cursor-col-resize items-center justify-center bg-slate-100/70 transition-colors hover:bg-blue-50"
      :class="resizingSide === 'left' ? 'bg-blue-100/90' : ''"
      @pointerdown="startResize('left', $event)"
      @dblclick="resetPane('left')"
    >
      <span
        class="pointer-events-none h-full w-px transition-colors"
        :class="resizingSide === 'left' ? 'w-[2px] bg-blue-500' : 'bg-slate-200 group-hover:w-[2px] group-hover:bg-blue-400'"
      />
      <span
        class="pointer-events-none absolute top-1/2 h-9 w-1 -translate-y-1/2 rounded-full transition-all"
        :class="
          resizingSide === 'left'
            ? 'scale-y-110 bg-blue-600 opacity-100'
            : 'bg-slate-400/75 opacity-45 group-hover:bg-blue-500 group-hover:opacity-100'
        "
      />
    </div>

    <!-- ==================== CENTER COLUMN: Live Side-by-Side & Full Flow Preview ==================== -->
    <main class="flex h-full min-w-0 flex-1 flex-col overflow-hidden bg-slate-50/80">
      <!-- Top Preview Mode Bar -->
      <div class="border-b border-slate-200 bg-white px-4 py-2.5 space-y-2.5">
        <!-- Target Language Selector -->
        <div
          v-if="(languages?.length ?? 0) > 0"
          class="space-y-1.5 rounded-lg border border-slate-200 bg-slate-50/70 p-2 text-xs"
        >
          <div class="flex items-center justify-between gap-2">
            <span class="shrink-0 font-medium text-slate-600">组装语种：</span>
            <select
              :value="effectiveAssemblyLang"
              class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-1 text-xs font-medium text-slate-800 focus:border-blue-500 focus:outline-none"
              @change="emit('change-lang', ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="l in languages" :key="l.code" :value="l.code">
                {{ l.name }} ({{ l.code }}) · {{ l.fragmentCount }} 章
              </option>
            </select>
          </div>
          <label
            v-if="isNonDefaultLang"
            class="flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600 select-none"
          >
            <input
              v-model="fallbackToDefaultLang"
              type="checkbox"
              class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
            />
            <span>缺「{{ activeLangName }}」时自动回退使用中文原稿</span>
          </label>
          <div
            v-if="isNonDefaultLang && missingTargetLangNodes.length > 0"
            class="text-[11px] text-amber-700"
          >
            有 {{ missingTargetLangNodes.length }} 章暂缺「{{ activeLangName }}」
            <template v-if="fallbackToDefaultLang && (assemblyPreview?.fallbackNodeIds?.length ?? 0) > 0">
              （已选章节中 {{ assemblyPreview!.fallbackNodeIds.length }} 章将回退中文）
            </template>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2">
          <!-- Primary Mode Tabs: Single Chapter Compare vs Full Assembled Flow -->
          <div class="flex max-w-full flex-wrap items-center gap-1 rounded-lg bg-slate-100 p-0.5 text-xs">
            <button
              type="button"
              class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
              :class="previewMode === 'single' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
              @click="previewMode = 'single'"
            >
              <Eye class="h-3.5 w-3.5 shrink-0" />
              单章边看边选
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
              :class="previewMode === 'flow' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
              @click="previewMode = 'flow'"
            >
              <BookOpen class="h-3.5 w-3.5 shrink-0" />
              整份组装流预览
              <span
                class="rounded-full px-1.5 py-0.1 text-[10px] font-semibold"
                :class="
                  orderedCheckedNodeIds.length > 0
                    ? 'bg-blue-100 text-blue-700'
                    : 'bg-slate-200 text-slate-500'
                "
              >
                {{ orderedCheckedNodeIds.length }}
              </span>
            </button>
          </div>

          <!-- Sub-View Switcher (Visual HTML vs Replaced Text vs Chapter Images) -->
          <div class="flex flex-wrap items-center gap-1 rounded-lg border border-slate-200 bg-slate-50 p-0.5 text-[11px]">
            <button
              type="button"
              class="inline-flex items-center gap-1 whitespace-nowrap rounded px-2.5 py-1 font-medium transition-colors"
              :class="
                (previewMode === 'single' ? singleSubView : flowSubView) === 'html'
                  ? 'bg-white text-slate-900 shadow-2xs'
                  : 'text-slate-500 hover:text-slate-800'
              "
              @click="previewMode === 'single' ? (singleSubView = 'html') : (flowSubView = 'html')"
            >
              <Eye class="h-3 w-3 shrink-0" />
              图文视觉
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 whitespace-nowrap rounded px-2.5 py-1 font-medium transition-colors"
              :class="
                (previewMode === 'single' ? singleSubView : flowSubView) === 'text'
                  ? 'bg-white text-slate-900 shadow-2xs'
                  : 'text-slate-500 hover:text-slate-800'
              "
              @click="previewMode === 'single' ? (singleSubView = 'text') : (flowSubView = 'text')"
            >
              <Sparkles class="h-3 w-3 shrink-0 text-emerald-600" />
              变量替换对照
            </button>
            <button
              v-if="previewMode === 'single'"
              type="button"
              class="inline-flex items-center gap-1 whitespace-nowrap rounded px-2.5 py-1 font-medium transition-colors"
              :class="
                singleSubView === 'images'
                  ? 'bg-white text-slate-900 shadow-2xs'
                  : 'text-slate-500 hover:text-slate-800'
              "
              @click="singleSubView = 'images'"
            >
              <ImageIcon class="h-3 w-3 shrink-0 text-blue-600" />
              本章图片
              <span
                v-if="previewNodeId !== null && previewNodeId in imageCache"
                class="rounded-full bg-blue-100 px-1.5 py-0.1 text-[10px] font-semibold text-blue-700"
              >
                {{ focusedImages.length }}
              </span>
            </button>
          </div>
        </div>

        <!-- Single-Chapter Header Context + Parallel Quick-Compare Switcher -->
        <div
          v-if="previewMode === 'single' && focusedNode"
          class="space-y-2 border-t border-slate-100 pt-2"
        >
          <!-- Target Language Selector -->
        <div
          v-if="(languages?.length ?? 0) > 0"
          class="space-y-1.5 rounded-lg border border-slate-200 bg-slate-50/70 p-2 text-xs"
        >
          <div class="flex items-center justify-between gap-2">
            <span class="shrink-0 font-medium text-slate-600">组装语种：</span>
            <select
              :value="effectiveAssemblyLang"
              class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-1 text-xs font-medium text-slate-800 focus:border-blue-500 focus:outline-none"
              @change="emit('change-lang', ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="l in languages" :key="l.code" :value="l.code">
                {{ l.name }} ({{ l.code }}) · {{ l.fragmentCount }} 章
              </option>
            </select>
          </div>
          <label
            v-if="isNonDefaultLang"
            class="flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600 select-none"
          >
            <input
              v-model="fallbackToDefaultLang"
              type="checkbox"
              class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
            />
            <span>缺「{{ activeLangName }}」时自动回退使用中文原稿</span>
          </label>
          <div
            v-if="isNonDefaultLang && missingTargetLangNodes.length > 0"
            class="text-[11px] text-amber-700"
          >
            有 {{ missingTargetLangNodes.length }} 章暂缺「{{ activeLangName }}」
            <template v-if="fallbackToDefaultLang && (assemblyPreview?.fallbackNodeIds?.length ?? 0) > 0">
              （已选章节中 {{ assemblyPreview!.fallbackNodeIds.length }} 章将回退中文）
            </template>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
              <span
                v-if="focusedNode.kind === 'parallel'"
                class="inline-flex shrink-0 items-center gap-1 rounded-full bg-violet-100 px-2 py-0.5 text-[11px] font-medium text-violet-700"
              >
                <GitBranch class="h-3 w-3" />
                并行备选
              </span>
              <h3 class="truncate text-sm font-semibold text-slate-900">{{ focusedNode.title }}</h3>
              <span
                v-if="focusedNode.conditionNote"
                class="rounded-full bg-indigo-50 px-2 py-0.5 text-[11px] text-indigo-700"
              >
                {{ focusedNode.conditionNote }}
              </span>
              <span
                v-for="tag in focusedNode.tags"
                :key="tag"
                class="rounded px-1.5 py-0.5 text-[10px] font-medium ring-1"
                :class="tagBadgeStyle(tag, false)"
              >
                {{ tag }}
              </span>
            </div>

            <div class="flex shrink-0 flex-wrap items-center gap-1.5">
              <button
                v-if="focusedNode.hasFragment"
                type="button"
                class="inline-flex items-center gap-1 whitespace-nowrap rounded-md px-2.5 py-1 text-xs font-medium transition-colors"
                :class="
                  isFocusedChecked
                    ? 'bg-emerald-600 text-white hover:bg-emerald-700'
                    : 'bg-blue-600 text-white hover:bg-blue-700'
                "
                @click="toggleFocusedSelection"
              >
                <CheckCircle2 v-if="isFocusedChecked" class="h-3.5 w-3.5 shrink-0" />
                <Check v-else class="h-3.5 w-3.5 shrink-0" />
                {{ isFocusedChecked ? '已纳入组装' : '勾选纳入组装' }}
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-600 hover:bg-slate-50"
                title="返回模板编辑器查看或修改此章节的变量绑定"
                @click="emit('jump-to-editor', focusedNode.id)"
              >
                <ExternalLink class="h-3 w-3 shrink-0" />
                去编辑
              </button>
            </div>
          </div>

          <!-- Parallel Siblings Quick Switch Bar (compare parallel options in 1 click right inside preview!) -->
          <div
            v-if="focusedParallelSiblings"
            class="flex flex-wrap items-center gap-1.5 rounded-lg border border-violet-200/80 bg-violet-50/60 px-2.5 py-1.5 text-[11px]"
          >
            <span class="inline-flex shrink-0 items-center gap-1 font-medium text-violet-800">
              <GitBranch class="h-3 w-3" />
              同组并行快速切换对比：
            </span>
            <button
              v-for="opt in focusedParallelSiblings.options"
              :key="opt.id"
              type="button"
              class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors"
              :class="
                previewNodeId === opt.id
                  ? 'border-violet-600 bg-violet-600 text-white shadow-2xs'
                  : checkedIds.has(opt.id)
                    ? 'border-violet-300 bg-violet-100 text-violet-900 hover:bg-violet-200/70'
                    : 'border-violet-200 bg-white text-slate-700 hover:border-violet-400'
              "
              @click="previewNodeId = opt.id"
            >
              <CheckCircle2 v-if="checkedIds.has(opt.id)" class="h-3 w-3 shrink-0" />
              <span class="max-w-[160px] truncate">{{ opt.title }}</span>
            </button>
          </div>
        </div>
      </div>

      <!-- ==================== PREVIEW BODY: SINGLE CHAPTER ==================== -->
      <div v-if="previewMode === 'single'" class="flex min-h-0 flex-1 flex-col overflow-hidden p-4">
        <div
          v-if="!focusedNode"
          class="flex flex-1 flex-col items-center justify-center text-center text-xs text-slate-400"
        >
          <Eye class="mb-2 h-10 w-10 text-slate-300" />
          点击左侧任意章节或并行备选项，在这里实时预览图文和变量替换效果
        </div>

        <div
          v-else-if="!focusedNode.hasFragment"
          class="mx-auto my-auto max-w-md rounded-xl border border-dashed border-slate-300 bg-white p-8 text-center"
        >
          <Layers class="mx-auto mb-2.5 h-9 w-9 text-slate-300" />
          <p class="text-sm font-medium text-slate-700">「{{ focusedNode.title }}」是分组容器节点</p>
          <p class="mt-1 text-xs text-slate-400">
            此节点本身未录入正文片段，可点击其下方的子章节或上方并行快速切换栏预览具体内容。
          </p>
        </div>

        <!-- Single: Visual HTML Sub-view -->
        <div v-else-if="singleSubView === 'html'" class="flex min-h-0 flex-1 flex-col gap-2.5">
          <!-- Page Layout & Per-Chapter Column Bar -->
          <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-[11px] text-slate-600">
            <span class="truncate" :title="wordPageLayoutSummary">
              版面预览：<strong>{{ wordPageLayoutSummary }}</strong>
              <span v-if="focusedLayoutColumns === 2" class="ml-1 text-indigo-700">（两栏流式近似预览）</span>
            </span>
            <div class="inline-flex shrink-0 items-center gap-1 rounded-md bg-slate-100 p-0.5">
              <span class="px-1.5 text-[10px] font-medium text-slate-500">本章分栏</span>
              <button
                type="button"
                class="rounded px-2 py-0.5 text-[11px] font-medium transition-colors"
                :class="
                  focusedLayoutColumns === 1
                    ? 'bg-white text-blue-700 shadow-2xs'
                    : 'text-slate-600 hover:text-slate-900'
                "
                @click="setFocusedLayoutColumns(1)"
              >
                单栏
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium transition-colors"
                :class="
                  focusedLayoutColumns === 2
                    ? 'bg-indigo-600 text-white shadow-2xs'
                    : 'text-slate-600 hover:text-slate-900'
                "
                @click="setFocusedLayoutColumns(2)"
              >
                <Columns2 class="h-3 w-3" />
                两栏
              </button>
            </div>
          </div>

          <!-- Live Variable Replacement Banner above HTML preview -->
          <div
            v-if="focusedRenderPreview && focusedRenderPreview.replacedCount > 0"
            class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-emerald-200 bg-emerald-50/70 px-3 py-1.5 text-[11px] text-emerald-900"
          >
            <span class="inline-flex items-center gap-1.5 font-medium">
              <Sparkles class="h-3.5 w-3.5 shrink-0 text-emerald-600" />
              当前机型下本章将自动替换 <strong>{{ focusedRenderPreview.replacedCount }}</strong> 处变量
              <template v-if="focusedRenderPreview.shapeReplacedCount > 0">
                （含 {{ focusedRenderPreview.shapeReplacedCount }} 处组合图标注）
              </template>
            </span>
            <button
              type="button"
              class="shrink-0 font-medium text-emerald-700 underline hover:text-emerald-900"
              @click="singleSubView = 'text'"
            >
              查看逐段替换明细 →
            </button>
          </div>

          <div
            v-if="loadingFragments.has(focusedNode.id)"
            class="flex flex-1 items-center justify-center rounded-xl border border-slate-200 bg-white text-xs text-slate-400"
          >
            <Loader2 class="mr-2 h-4 w-4 animate-spin text-blue-500" />
            正在加载图文视觉预览...
          </div>

          <div
            v-else-if="!focusedFragment?.previewHtml"
            class="flex flex-1 flex-col items-center justify-center rounded-xl border border-slate-200 bg-white p-8 text-center text-xs text-slate-400"
          >
            <p>该章节入库时未携带 HTML 图文预览缓存，请切换到「变量替换对照」查看完整文本内容。</p>
            <button
              type="button"
              class="mt-3 rounded-md bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
              @click="singleSubView = 'text'"
            >
              切换至变量替换对照
            </button>
          </div>

          <iframe
            v-else
            sandbox=""
            :srcdoc="singleHtmlSrcDoc"
            class="min-h-0 w-full flex-1 rounded-xl border border-slate-200 bg-white shadow-xs"
            title="单章图文视觉预览"
          />
        </div>

        <!-- Single: Chapter Images Gallery Sub-view -->
        <div v-else-if="singleSubView === 'images'" class="flex-1 overflow-y-auto pr-0.5">
          <FragmentImageGallery
            :images="focusedImages"
            :loading="previewNodeId !== null && loadingImages.has(previewNodeId)"
            :error="previewNodeId !== null ? imageErrorMap[previewNodeId] : null"
            :chapter-title="focusedNode.title"
          />
        </div>

        <!-- Single: Replaced Text Sub-view -->
        <div v-else class="flex-1 overflow-y-auto space-y-3 pr-0.5">
          <div
            v-if="loadingFocusedPreview && !focusedRenderPreview"
            class="flex items-center justify-center py-16 text-xs text-slate-400"
          >
            <Loader2 class="mr-2 h-4 w-4 animate-spin text-blue-500" />
            正在计算变量替换预览...
          </div>

          <template v-else-if="focusedRenderPreview">
            <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs text-slate-600">
              <span>
                共 <strong>{{ focusedRenderPreview.segmentPreviews.length }}</strong> 段 ·
                预计替换 <strong class="text-emerald-700">{{ focusedRenderPreview.replacedCount }}</strong> 处
                <template v-if="focusedChangedSegments.length > 0">
                  （{{ focusedChangedSegments.length }} 段有变化，已用绿色高亮）
                </template>
              </span>
              <span
                v-if="focusedRenderPreview.conflicts.length > 0"
                class="rounded bg-rose-100 px-2 py-0.5 font-medium text-rose-700"
              >
                存在 {{ focusedRenderPreview.conflicts.length }} 处重叠冲突
              </span>
              <span
                v-else-if="focusedRenderPreview.unresolvedBindings.length > 0"
                class="rounded bg-amber-100 px-2 py-0.5 font-medium text-amber-800"
              >
                存在 {{ focusedRenderPreview.unresolvedBindings.length }} 处失效/未匹配绑定
              </span>
            </div>

            <div class="rounded-xl border border-slate-200 bg-white divide-y divide-slate-100 shadow-xs">
              <div
                v-for="seg in focusedRenderPreview.segmentPreviews"
                :key="seg.segmentId"
                class="flex items-start gap-3 px-4 py-2.5"
                :class="seg.changedCount > 0 ? 'bg-emerald-50/45' : ''"
              >
                <span
                  class="mt-0.5 min-w-[5.25rem] shrink-0 whitespace-nowrap rounded px-1.5 py-0.5 text-center text-[10px] font-medium"
                  :class="
                    seg.kind === 'shape_text'
                      ? 'bg-indigo-50 text-indigo-700 ring-1 ring-indigo-200/70'
                      : seg.kind === 'table_cell'
                        ? 'bg-teal-50 text-teal-700 ring-1 ring-teal-200/60'
                        : 'bg-slate-100 text-slate-500'
                  "
                >
                  {{ seg.label }}
                </span>
                <div class="min-w-0 flex-1 space-y-1">
                  <div
                    class="whitespace-pre-wrap break-words text-sm leading-relaxed"
                    :class="seg.changedCount > 0 ? 'font-medium text-emerald-900' : 'text-slate-800'"
                  >
                    {{ seg.renderedText }}
                  </div>
                  <div
                    v-if="seg.changedCount > 0"
                    class="whitespace-pre-wrap break-words text-[11px] text-slate-400 line-through"
                  >
                    原文：{{ seg.originalText }}
                  </div>
                </div>
              </div>
            </div>
          </template>
        </div>
      </div>

      <!-- ==================== PREVIEW BODY: FULL ASSEMBLED MANUAL FLOW ==================== -->
      <div v-else class="flex min-h-0 flex-1 flex-col overflow-hidden p-4">
        <div
          v-if="orderedCheckedNodeIds.length === 0"
          class="mx-auto my-auto max-w-md rounded-2xl border-2 border-dashed border-slate-300 bg-white p-10 text-center"
        >
          <BookOpen class="mx-auto mb-3 h-10 w-10 text-slate-300" />
          <p class="text-sm font-semibold text-slate-700">尚未勾选要组装的章节</p>
          <p class="mt-1.5 text-xs leading-relaxed text-slate-400">
            在左侧勾选常规章节与并行备选分支，或点击「恢复上次勾选」/「全选常规章」，这里就会实时连贯预览整份说明书。
          </p>
        </div>

        <div
          v-else-if="loadingAssemblyPreview && !assemblyPreview"
          class="flex flex-1 items-center justify-center text-xs text-slate-400"
        >
          <Loader2 class="mr-2 h-4 w-4 animate-spin text-blue-500" />
          正在生成整份说明书组装预览...
        </div>

        <!-- Full Flow: Combined Single Sandboxed Visual Document -->
        <div v-else-if="flowSubView === 'html'" class="flex min-h-0 flex-1 flex-col gap-2">
          <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-blue-100 bg-blue-50/70 px-3 py-1.5 text-[11px] text-blue-800">
            <span>
              已按 <strong>{{ wordPageLayoutSummary }}</strong> 拼合 <strong>{{ orderedCheckedNodeIds.length }}</strong> 章
              <template v-if="checkedTwoColumnCount > 0">
                （含 <strong class="text-indigo-700">{{ checkedTwoColumnCount }}</strong> 章两栏近似预览，精确分页以 WPS/Word 导出为准）
              </template>
              <template v-else>（点上方目录标签可快速跳转）</template>
            </span>
            <span v-if="flowHtmlLoadingCount > 0" class="inline-flex shrink-0 items-center gap-1 text-blue-600">
              <Loader2 class="h-3 w-3 animate-spin" />
              正在加载 {{ flowHtmlLoadingCount }} 章图文...
            </span>
          </div>

          <iframe
            sandbox=""
            :srcdoc="combinedFlowHtmlDoc"
            class="min-h-0 w-full flex-1 rounded-xl border border-slate-200 bg-white shadow-xs"
            title="整份组装说明书图文视觉流预览"
          />
        </div>

        <!-- Full Flow: Continuous Replaced Text Stream -->
        <div v-else-if="assemblyPreview" class="flex min-h-0 flex-1 flex-col gap-2.5 overflow-hidden">
          <!-- Outline Quick Jump Strip -->
          <div class="flex max-h-20 flex-wrap gap-1.5 overflow-y-auto rounded-lg border border-slate-200 bg-white p-2">
            <button
              v-for="(ch, idx) in assemblyPreview.chapters"
              :key="ch.nodeId"
              type="button"
              class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] transition-colors"
              :class="
                ch.conflicts.length > 0
                  ? 'bg-rose-100 text-rose-800 hover:bg-rose-200'
                  : ch.unresolvedBindings.length > 0
                    ? 'bg-amber-100 text-amber-800 hover:bg-amber-200'
                    : ch.kind === 'parallel'
                      ? 'bg-violet-100 text-violet-800 hover:bg-violet-200'
                      : 'bg-slate-100 text-slate-700 hover:bg-blue-100 hover:text-blue-800'
              "
              @click="scrollFlowTextToChapter(ch.nodeId)"
            >
              <span class="font-mono text-[10px] opacity-70">{{ idx + 1 }}</span>
              <span class="max-w-[140px] truncate">{{ ch.title }}</span>
            </button>
          </div>

          <!-- Continuous Chapters Stack -->
          <div class="flex-1 overflow-y-auto space-y-3 pr-0.5">
            <section
              v-for="(ch, idx) in assemblyPreview.chapters"
              :id="`asm-flow-text-${ch.nodeId}`"
              :key="ch.nodeId"
              class="rounded-xl border bg-white shadow-xs overflow-hidden"
              :class="
                ch.conflicts.length > 0
                  ? 'border-rose-300'
                  : ch.unresolvedBindings.length > 0
                    ? 'border-amber-300'
                    : ch.kind === 'parallel'
                      ? 'border-violet-200'
                      : 'border-slate-200'
              "
            >
              <div class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-100 bg-slate-50/90 px-4 py-2">
                <div class="flex min-w-0 items-center gap-2">
                  <span class="rounded bg-blue-100 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-blue-700">
                    #{{ idx + 1 }}
                  </span>
                  <span
                    v-if="ch.kind === 'parallel'"
                    class="rounded bg-violet-100 px-1.5 py-0.5 text-[10px] font-medium text-violet-700"
                  >
                    并行
                  </span>
                  <span class="truncate text-xs font-semibold text-slate-900">{{ ch.title }}</span>
                  <span
                    v-if="ch.replacedCount > 0"
                    class="rounded bg-emerald-100 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700"
                  >
                    替换 {{ ch.replacedCount }} 处
                  </span>
                </div>

                <div class="flex shrink-0 items-center gap-1.5 text-[11px]">
                  <button
                    type="button"
                    class="rounded border border-slate-200 bg-white px-2 py-0.5 text-slate-600 hover:bg-slate-100"
                    @click="previewNodeId = ch.nodeId; previewMode = 'single'"
                  >
                    单章视图
                  </button>
                  <button
                    type="button"
                    class="rounded border border-slate-200 bg-white px-2 py-0.5 text-slate-500 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
                    @click="removeChapterFromSelection(ch.nodeId)"
                  >
                    移出
                  </button>
                </div>
              </div>

              <div class="divide-y divide-slate-100">
                <div
                  v-for="seg in ch.segmentPreviews"
                  :key="seg.segmentId"
                  class="flex items-start gap-3 px-4 py-2 text-sm"
                  :class="seg.changedCount > 0 ? 'bg-emerald-50/45' : ''"
                >
                  <span
                    class="mt-0.5 min-w-[5.25rem] shrink-0 whitespace-nowrap rounded px-1.5 py-0.5 text-center text-[10px] font-medium"
                    :class="
                      seg.kind === 'shape_text'
                        ? 'bg-indigo-50 text-indigo-700'
                        : seg.kind === 'table_cell'
                          ? 'bg-teal-50 text-teal-700'
                          : 'bg-slate-100 text-slate-500'
                    "
                  >
                    {{ seg.label }}
                  </span>
                  <div class="min-w-0 flex-1 whitespace-pre-wrap break-words leading-relaxed">
                    <span :class="seg.changedCount > 0 ? 'font-medium text-emerald-900' : 'text-slate-800'">
                      {{ seg.renderedText }}
                    </span>
                    <div v-if="seg.changedCount > 0" class="text-[11px] text-slate-400 line-through">
                      原文：{{ seg.originalText }}
                    </div>
                  </div>
                </div>
              </div>
            </section>
          </div>
        </div>
      </div>
    </main>

    <!-- Right Splitter -->
    <div
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label="调整变量汇总面板宽度"
      title="左右拖拽调整宽度，双击恢复默认"
      class="group relative z-20 flex w-1.5 shrink-0 cursor-col-resize items-center justify-center bg-slate-100/70 transition-colors hover:bg-blue-50"
      :class="resizingSide === 'right' ? 'bg-blue-100/90' : ''"
      @pointerdown="startResize('right', $event)"
      @dblclick="resetPane('right')"
    >
      <span
        class="pointer-events-none h-full w-px transition-colors"
        :class="resizingSide === 'right' ? 'w-[2px] bg-blue-500' : 'bg-slate-200 group-hover:w-[2px] group-hover:bg-blue-400'"
      />
      <span
        class="pointer-events-none absolute top-1/2 h-9 w-1 -translate-y-1/2 rounded-full transition-all"
        :class="
          resizingSide === 'right'
            ? 'scale-y-110 bg-blue-600 opacity-100'
            : 'bg-slate-400/75 opacity-45 group-hover:bg-blue-500 group-hover:opacity-100'
        "
      />
    </div>

    <!-- ==================== RIGHT COLUMN: Unified Variables & Export OR PM Pre-Assembly Panel ==================== -->
    <aside
      :style="{ width: `${paneWidths.right}px` }"
      class="flex h-full min-w-0 shrink-0 flex-col bg-white"
    >
      <PreassemblySenderPanel
        v-if="isPreassemblyMode"
        :title="preassemblyTitle"
        :global-note="preassemblyGlobalNote"
        :chapter-notes="preassemblyChapterNotes"
        :gap-notes="preassemblyGapNotes"
        :ordered-selected-nodes="orderedPreassemblySelectedNodes"
        :focused-node="focusedNode"
        :unselected-parallel-group-count="unselectedParallelGroups.length"
        :selected-parallel-count="preassemblySelectedParallelCount"
        :presets="presets"
        :active-preset-id="activePresetId"
        :variables="variables"
        :overrides="overrides"
        :draft-saved-at="preassemblyDraftSavedAt"
        :exporting="exportingPreassembly"
        @update:title="preassemblyTitle = $event; scheduleSavePmDraft()"
        @update:global-note="preassemblyGlobalNote = $event; scheduleSavePmDraft()"
        @update-chapter-note="handleUpdateChapterNote"
        @add-gap-note="handleAddGapNote"
        @update-gap-note="handleUpdateGapNote"
        @delete-gap-note="handleDeleteGapNote"
        @focus-node="previewNodeId = $event; previewMode = 'single'"
        @change-preset="emit('change-preset', $event); scheduleSavePmDraft()"
        @update-override="(id, val) => { emit('update-override', id, val); scheduleSavePmDraft(); }"
        @open-preset-manager="emit('open-preset-manager')"
        @reset-default-selection="resetDefaultPreassemblySelection"
        @clear-draft="handleClearPmDraft"
        @export-package="handleExportPreassemblyPackage"
      />
      <template v-else>
      <!-- Preset Header -->
      <div class="border-b border-slate-200 p-3.5 space-y-2">
        <div class="flex items-center justify-between gap-2">
          <span class="min-w-0 truncate text-xs font-semibold uppercase tracking-wider text-slate-600">
            全书机型与变量汇总
          </span>
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded px-2 py-0.5 text-xs font-medium text-blue-600 hover:bg-blue-50"
            @click="emit('open-preset-manager')"
          >
            <SlidersHorizontal class="h-3.5 w-3.5 shrink-0" />
            管理机型
          </button>
        </div>

        <select
          :value="activePresetId ?? ''"
          class="w-full min-w-0 truncate rounded-md border border-slate-300 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-800 focus:border-blue-500 focus:bg-white focus:outline-none"
          @change="
            emit(
              'change-preset',
              ($event.target as HTMLSelectElement).value === ''
                ? null
                : Number(($event.target as HTMLSelectElement).value)
            )
          "
        >
          <option value="">默认基础值（未选机型方案）</option>
          <option v-for="p in presets" :key="p.id" :value="p.id">
            机型方案：{{ p.name }}{{ p.description ? ` (${p.description})` : '' }}
          </option>
        </select>
      </div>

      <!-- Variables & Health Check Body -->
      <div class="flex-1 overflow-x-hidden overflow-y-auto p-3.5 space-y-3">
        <!-- Word Page Setup Preset Card -->
        <WordPageLayoutCard
          :two-column-chapter-count="checkedTwoColumnCount"
          :total-chapter-count="orderedCheckedNodeIds.length"
        />

        <!-- Empty State -->
        <div
          v-if="orderedCheckedNodeIds.length === 0"
          class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-5 text-center text-xs text-slate-400"
        >
          <ClipboardList class="mx-auto mb-2 h-8 w-8 text-slate-300" />
          <p class="font-medium text-slate-600">暂未选择组装章节</p>
          <p class="mt-1 leading-relaxed text-[11px]">
            勾选章节后，这里会自动汇总整份说明书涉及的全部变量，支持一次核对、批量修改并实时联动预览。
          </p>
        </div>

        <template v-else>
          <!-- Pre-flight Summary Card -->
          <div class="grid grid-cols-3 gap-1.5 rounded-lg border border-slate-200 bg-slate-50 p-2 text-center">
            <div class="rounded bg-white px-1.5 py-1.5 shadow-2xs">
              <div class="text-sm font-bold text-slate-900">{{ assemblyPreview?.totalChapters ?? orderedCheckedNodeIds.length }}</div>
              <div class="text-[10px] text-slate-400">已选章节</div>
            </div>
            <div class="rounded bg-white px-1.5 py-1.5 shadow-2xs">
              <div class="text-sm font-bold text-blue-700">{{ assemblyPreview?.variables.length ?? 0 }}</div>
              <div class="text-[10px] text-slate-400">涉及变量</div>
            </div>
            <div class="rounded bg-white px-1.5 py-1.5 shadow-2xs">
              <div class="text-sm font-bold text-emerald-700">{{ assemblyPreview?.totalReplacedCount ?? 0 }}</div>
              <div class="text-[10px] text-slate-400">预计替换</div>
            </div>
          </div>

          <!-- Conflict Alert -->
          <div
            v-if="conflictChapters.length > 0"
            class="rounded-lg border border-rose-200 bg-rose-50 p-2.5 text-xs text-rose-800 space-y-1.5"
          >
            <div class="flex items-center gap-1.5 font-semibold">
              <AlertOctagon class="h-4 w-4 shrink-0 text-rose-600" />
              {{ conflictChapters.length }} 个章节存在重叠冲突（已阻止导出）
            </div>
            <div
              v-for="ch in conflictChapters"
              :key="ch.nodeId"
              class="flex items-center justify-between gap-2 text-[11px]"
            >
              <span class="truncate">• {{ ch.title }}（{{ ch.conflicts.length }}处）</span>
              <button
                type="button"
                class="shrink-0 whitespace-nowrap rounded bg-white px-1.5 py-0.5 text-[10px] font-medium text-rose-700 ring-1 ring-rose-200 hover:bg-rose-100"
                @click="emit('jump-to-editor', ch.nodeId)"
              >
                去修复
              </button>
            </div>
          </div>

          <!-- Unresolved / Stale Alert -->
          <div
            v-if="unresolvedChapters.length > 0"
            class="rounded-lg border border-amber-200 bg-amber-50 p-2.5 text-xs text-amber-900 space-y-1.5"
          >
            <div class="flex items-center gap-1.5 font-semibold">
              <AlertTriangle class="h-4 w-4 shrink-0 text-amber-600" />
              {{ unresolvedChapters.length }} 个章节存在失效/未匹配绑定
            </div>
            <div
              v-for="ch in unresolvedChapters"
              :key="ch.nodeId"
              class="flex items-center justify-between gap-2 text-[11px]"
            >
              <span class="truncate">• {{ ch.title }}（{{ ch.unresolvedBindings.length }}处）</span>
              <button
                type="button"
                class="shrink-0 whitespace-nowrap rounded bg-white px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200 hover:bg-amber-100"
                @click="emit('jump-to-editor', ch.nodeId)"
              >
                去修复
              </button>
            </div>
            <label class="mt-1 flex cursor-pointer items-center gap-1.5 border-t border-amber-200/70 pt-1.5 text-[11px] font-medium text-amber-950">
              <input v-model="allowUnresolvedExport" type="checkbox" class="rounded border-amber-400 text-amber-600" />
              忽略上述失效项，继续组装导出
            </label>
          </div>

          <!-- Aggregated Variables List -->
          <div
            v-if="assemblyPreview && assemblyPreview.variables.length === 0"
            class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-4 text-center text-xs text-slate-500"
          >
            所选章节暂未绑定变量，导出时将按原文高保真无缝合并。
          </div>

          <div v-else-if="groupedAssemblyVariables.length > 0" class="space-y-3">
            <div class="flex items-center justify-between text-[11px] text-slate-400">
              <span>点击变量卡片统计标签可在左侧高亮关联章节</span>
              <button
                v-if="highlightedVarId !== null"
                type="button"
                class="shrink-0 text-blue-600 hover:underline"
                @click="highlightedVarId = null"
              >
                取消高亮
              </button>
            </div>

            <div v-for="group in groupedAssemblyVariables" :key="group.category" class="space-y-2">
              <div class="text-[11px] font-semibold text-slate-500">
                {{ group.category }}（{{ group.items.length }}）
              </div>
              <div
                v-for="v in group.items"
                :key="v.variableId"
                class="rounded-lg border p-2.5 transition-all"
                :class="
                  highlightedVarId === v.variableId
                    ? 'border-amber-400 bg-amber-50/40 ring-1 ring-amber-200'
                    : v.unresolvedCount > 0
                      ? 'border-amber-200 bg-amber-50/20'
                      : 'border-slate-200 bg-white'
                "
              >
                <div class="flex items-start justify-between gap-2">
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-xs font-semibold text-slate-900">{{ v.label }}</div>
                    <div class="truncate font-mono text-[10px] text-slate-400">{{ v.key }}</div>
                  </div>
                  <button
                    type="button"
                    class="shrink-0 whitespace-nowrap rounded-full px-1.5 py-0.5 text-[10px] font-medium transition-colors"
                    :class="
                      highlightedVarId === v.variableId
                        ? 'bg-amber-500 text-white'
                        : 'bg-blue-50 text-blue-700 hover:bg-blue-100'
                    "
                    title="点击在左侧目录高亮使用此变量的章节"
                    @click="highlightedVarId = highlightedVarId === v.variableId ? null : v.variableId"
                  >
                    {{ v.chapterCount }}章 · {{ v.occurrenceCount }}处
                  </button>
                </div>

                <div class="mt-1.5 flex items-center gap-1.5 rounded-md border border-slate-200/90 bg-slate-50/70 px-2 py-1 focus-within:border-blue-400 focus-within:bg-white">
                  <StickyNote class="h-3 w-3 shrink-0 text-slate-400" />
                  <input
                    v-model="noteDrafts[v.variableId]"
                    type="text"
                    placeholder="添加变量备注说明..."
                    class="min-w-0 flex-1 bg-transparent text-[11px] text-slate-700 placeholder-slate-400 focus:outline-none"
                    @input="onAssemblyVarNoteInput(v.variableId)"
                    @blur="commitAssemblyVarNote(v)"
                    @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
                    @keydown.esc.prevent="resetAssemblyVarNote(v); ($event.target as HTMLInputElement).blur()"
                  />
                </div>

                <div class="mt-2 flex items-center gap-1.5">
                  <input
                    type="text"
                    :value="getEffectiveValue(v)"
                    placeholder="输入整份说明书统一替换值..."
                    class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs text-slate-900 focus:border-blue-500 focus:outline-none"
                    @input="emit('update-override', v.variableId, ($event.target as HTMLInputElement).value)"
                  />
                  <button
                    v-if="isOverridden(v.variableId) && activePresetId !== null"
                    type="button"
                    class="shrink-0 rounded-md border border-blue-200 bg-blue-50 p-1.5 text-blue-700 hover:bg-blue-100"
                    title="将此修改保存到当前机型方案"
                    @click="emit('save-override-to-preset', v.variableId, getEffectiveValue(v))"
                  >
                    <Save class="h-3.5 w-3.5" />
                  </button>
                </div>

                <div v-if="v.unresolvedCount > 0" class="mt-1 text-[10px] text-amber-700">
                  含 {{ v.unresolvedCount }} 处未匹配/失效绑定
                </div>
              </div>
            </div>
          </div>
        </template>
      </div>

      <!-- Sticky Export Footer -->
      <div class="border-t border-slate-200 bg-slate-50 p-3.5 space-y-2">
        <div class="flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 text-[11px] text-slate-500">
          <span class="truncate" :title="wordPageLayoutSummary">
            {{ wordPageLayoutSummary }}
            <template v-if="checkedTwoColumnCount > 0">
              · <strong class="text-indigo-700">{{ checkedTwoColumnCount }}章两栏</strong>
            </template>
          </span>
          <span class="shrink-0 whitespace-nowrap font-mono text-emerald-700">WPS/Word 融合</span>
        </div>

        <button
          type="button"
          class="inline-flex w-full items-center justify-center gap-2 whitespace-nowrap rounded-lg bg-emerald-600 px-3 py-2.5 text-[13px] font-medium text-white shadow-sm hover:bg-emerald-700 disabled:opacity-40"
          :disabled="
            orderedCheckedNodeIds.length === 0 ||
            conflictChapters.length > 0 ||
            (unresolvedChapters.length > 0 && !allowUnresolvedExport) ||
            Boolean(wordPageLayoutError) ||
            exportingManual
          "
          @click="handleExportAssembledWord"
        >
          <Loader2 v-if="exportingManual" class="h-4 w-4 shrink-0 animate-spin" />
          <FileDown v-else class="h-4 w-4 shrink-0" />
          <span class="truncate">
            {{
              exportingManual
                ? `正在合并导出 ${orderedCheckedNodeIds.length} 章...`
                : `一键组装导出 Word (${orderedCheckedNodeIds.length}章)`
            }}
          </span>
        </button>

        <button
          type="button"
          class="inline-flex w-full items-center justify-center gap-1.5 whitespace-nowrap rounded-md border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 disabled:opacity-40"
          :disabled="orderedCheckedNodeIds.length === 0"
          @click="handleSendToCopyQueue"
        >
          <ListPlus class="h-3.5 w-3.5 shrink-0" />
          导入到按序复制队列
        </button>
      </div>
      </template>
    </aside>

    <!-- Resize guard overlay (prevents sandboxed preview iframe from swallowing mousemove) -->
    <div v-if="resizingSide !== null" class="fixed inset-0 z-50 cursor-col-resize select-none" />
  </div>
</template>
