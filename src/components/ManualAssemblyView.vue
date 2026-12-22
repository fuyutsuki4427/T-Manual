<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import { api, formatError, preassemblyApi } from '../services/tauri';
import type {
  AssemblyChapterPreviewDto,
  DraftPreassemblyNoteInput,
  FragmentDetail,
  FragmentImageDto,
  LanguageDto,
  LayoutColumns,
  ManualAssemblyPreviewResult,
  NodeSummary,
  PlatformDto,
  PresetDto,
  RenderPreviewResult,
  TreeNode,
  VariableDefDto,
} from '../types/api';
import {
  formatWordPageLayoutSummary,
  normalizeLayoutColumns,
  sanitizeWordPageLayout,
  useWordPageLayout,
  validateWordPageLayout,
} from '../utils/wordLayout';
import {
  buildCombinedFlowHtmlDoc,
  buildSingleChapterPreviewDoc,
} from '../utils/assemblyPreviewHtml';
import { useThreeColumnLayout } from '../composables/useThreeColumnLayout';
import PaneSplitter from './PaneSplitter.vue';
import AssemblyChapterSelector from './assembly/AssemblyChapterSelector.vue';
import AssemblyPreviewHeader from './assembly/AssemblyPreviewHeader.vue';
import AssemblySinglePreview from './assembly/AssemblySinglePreview.vue';
import AssemblyFlowPreview from './assembly/AssemblyFlowPreview.vue';
import AssemblyExportSidebar from './assembly/AssemblyExportSidebar.vue';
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
  platforms?: PlatformDto[];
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
const containerRef = ref<HTMLElement | null>(null);
const { paneWidths, resizingSide, startResize, resetPane, onSplitterKeyDown } = useThreeColumnLayout(
  containerRef,
  {
    storageKey: ASSEMBLY_LAYOUT_STORAGE_KEY,
    defaultLeft: 336,
    defaultRight: 336,
    minLeft: 250,
    maxLeft: 540,
    minRight: 260,
    maxRight: 520,
    minCenter: 360,
    narrowMinLeft: 200,
    narrowMinRight: 210,
  }
);

// ==================== Language & Fallback State ====================
// Declared before tree/selection computeds and watchers so setup-time watch evaluation never hits TDZ.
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

// ==================== Selection & Saved Snapshot State ====================
// Default: nothing checked on open (user clicks "恢复上次勾选" when desired)
const checkedIds = reactive(new Set<number>());
const expandedIds = reactive(new Set<number>());
const multiSelectParents = reactive(new Set<number>());
const selectorRef = ref<InstanceType<typeof AssemblyChapterSelector> | null>(null);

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

const selectedPlatformId = ref<number | null>(null);

const platformOrderMap = computed(() => {
  const map = new Map<number, number>();
  (props.platforms ?? []).forEach((p, idx) => map.set(p.id, idx));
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
  roots.sort((a, b) => {
    const pa = platformOrderMap.value.get(a.platformId) ?? 9999;
    const pb = platformOrderMap.value.get(b.platformId) ?? 9999;
    return pa - pb || a.sortOrder - b.sortOrder || a.id - b.id;
  });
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

const scopedTreeRoots = computed(() =>
  selectedPlatformId.value === null
    ? treeRoots.value
    : treeRoots.value.filter((root) => root.platformId === selectedPlatformId.value),
);

const visibleTree = computed(() =>
  filterTree(scopedTreeRoots.value, searchQuery.value.trim().toLowerCase()),
);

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
  walk(scopedTreeRoots.value);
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
    const el = selectorRef.value?.getTreeScrollElement()?.querySelector<HTMLElement>(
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

const singleHtmlSrcDoc = computed(() =>
  buildSingleChapterPreviewDoc(
    focusedFragment.value?.previewHtml,
    focusedLayoutColumns.value,
    wordPageLayout.value
  )
);

const flowHtmlLoadingCount = computed(() =>
  orderedCheckedNodeIds.value.filter((id) => loadingFragments.has(id)).length
);

const combinedFlowHtmlDoc = computed(() =>
  buildCombinedFlowHtmlDoc({
    chapters: assemblyPreview.value?.chapters ?? [],
    layout: wordPageLayout.value,
    nodeById: nodeById.value,
    fragmentCache,
    loadingFragments,
  })
);

// ==================== Variables Panel Helpers ====================
const activePreset = computed(
  () => props.presets.find((p) => p.id === props.activePresetId) ?? null
);

const highlightedNodeIdSet = computed<Set<number> | null>(() => {
  if (highlightedVarId.value === null || !assemblyPreview.value) return null;
  const found = assemblyPreview.value.variables.find((v) => v.variableId === highlightedVarId.value);
  return found ? new Set(found.nodeIds) : null;
});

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
  window.addEventListener('beforeunload', onBeforeWindowUnload);
});

onBeforeUnmount(() => {
  persistSelectionSnapshot();
  if (draftSaveTimer) void savePmDraftNow();
  if (refreshTimer) clearTimeout(refreshTimer);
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
      <AssemblyChapterSelector
        ref="selectorRef"
        :is-preassembly-mode="isPreassemblyMode"
        :languages="languages"
        :platforms="platforms"
        :selected-platform-id="selectedPlatformId"
        :effective-lang="effectiveAssemblyLang"
        :is-non-default-lang="isNonDefaultLang"
        :active-lang-name="activeLangName"
        :fallback-to-default-lang="fallbackToDefaultLang"
        :missing-target-lang-count="missingTargetLangNodes.length"
        :fallback-node-count="assemblyPreview?.fallbackNodeIds?.length ?? 0"
        :selected-count="isPreassemblyMode ? orderedPreassemblySelectedNodes.length : orderedCheckedNodeIds.length"
        :checked-size="checkedIds.size"
        :valid-saved-count="validSavedCount"
        :search-query="searchQuery"
        :tree-filter="treeFilter"
        :parallel-group-count="parallelGroups.length"
        :unselected-parallel-group-count="unselectedParallelGroups.length"
        :all-tag-stats="allTagStats"
        :selected-filter-tag="selectedFilterTag"
        :visible-tree="visibleTree"
        :checked-ids="checkedIds"
        :expanded-ids="expandedIds"
        :multi-select-parents="multiSelectParents"
        :preview-node-id="previewNodeId"
        :highlighted-node-ids="highlightedNodeIdSet"
        :chapter-note-counts="isPreassemblyMode ? preassemblyChapterNoteCounts : undefined"
        @leave-preassembly="leavePreassemblyMode"
        @enter-preassembly="enterPreassemblyMode()"
        @change-lang="emit('change-lang', $event)"
        @update:selected-platform-id="selectedPlatformId = $event"
        @update:fallback-to-default-lang="fallbackToDefaultLang = $event"
        @restore-last-selection="restoreLastSelection"
        @select-all-normal="selectAllNormalChapters"
        @clear-all="clearAllSelections"
        @update:search-query="searchQuery = $event"
        @update:tree-filter="treeFilter = $event"
        @update:selected-filter-tag="selectedFilterTag = $event"
        @select-by-tag="selectChaptersByTag"
        @jump-unselected-parallel="jumpToNextUnselectedParallelGroup"
        @toggle-normal="toggleNormalNode"
        @toggle-parallel="toggleParallelOption"
        @toggle-parallel-multi="toggleParallelMulti"
        @toggle-expand="toggleExpand"
        @focus-preview="previewNodeId = $event.id; previewMode = 'single'"
      />
    </aside>

    <!-- Left Splitter -->
    <PaneSplitter
      side="left"
      :resizing-side="resizingSide"
      label="调整组装目录宽度"
      @pointerdown="startResize('left', $event)"
      @reset="resetPane('left')"
      @keydown="onSplitterKeyDown('left', $event)"
    />

    <!-- ==================== CENTER COLUMN: Live Side-by-Side & Full Flow Preview ==================== -->
    <main class="flex h-full min-w-0 flex-1 flex-col overflow-hidden bg-slate-50/80">
      <AssemblyPreviewHeader
        :languages="languages"
        :effective-lang="effectiveAssemblyLang"
        :is-non-default-lang="isNonDefaultLang"
        :active-lang-name="activeLangName"
        :fallback-to-default-lang="fallbackToDefaultLang"
        :missing-target-lang-count="missingTargetLangNodes.length"
        :fallback-node-count="assemblyPreview?.fallbackNodeIds?.length ?? 0"
        :preview-mode="previewMode"
        :single-sub-view="singleSubView"
        :flow-sub-view="flowSubView"
        :ordered-checked-count="orderedCheckedNodeIds.length"
        :has-image-cache="previewNodeId !== null && previewNodeId in imageCache"
        :focused-image-count="focusedImages.length"
        :focused-node="focusedNode"
        :is-focused-checked="isFocusedChecked"
        :focused-parallel-siblings="focusedParallelSiblings"
        :preview-node-id="previewNodeId"
        :checked-ids="checkedIds"
        @change-lang="emit('change-lang', $event)"
        @update:selected-platform-id="selectedPlatformId = $event"
        @update:fallback-to-default-lang="fallbackToDefaultLang = $event"
        @update:preview-mode="previewMode = $event"
        @update:single-sub-view="singleSubView = $event"
        @update:flow-sub-view="flowSubView = $event"
        @toggle-focused-selection="toggleFocusedSelection"
        @jump-to-editor="emit('jump-to-editor', $event)"
        @select-preview-node="previewNodeId = $event"
      />

      <AssemblySinglePreview
        v-if="previewMode === 'single'"
        :focused-node="focusedNode"
        :focused-fragment="focusedFragment"
        :focused-render-preview="focusedRenderPreview"
        :focused-changed-segments="focusedChangedSegments"
        :focused-images="focusedImages"
        :focused-layout-columns="focusedLayoutColumns"
        :single-sub-view="singleSubView"
        :single-html-src-doc="singleHtmlSrcDoc"
        :word-page-layout-summary="wordPageLayoutSummary"
        :loading-fragment="focusedNode !== null && loadingFragments.has(focusedNode.id)"
        :loading-images="previewNodeId !== null && loadingImages.has(previewNodeId)"
        :image-error="previewNodeId !== null ? imageErrorMap[previewNodeId] : null"
        :loading-focused-preview="loadingFocusedPreview"
        @update:single-sub-view="singleSubView = $event"
        @update-columns="setFocusedLayoutColumns"
      />

      <AssemblyFlowPreview
        v-else
        :ordered-checked-count="orderedCheckedNodeIds.length"
        :checked-two-column-count="checkedTwoColumnCount"
        :loading-assembly-preview="loadingAssemblyPreview"
        :assembly-preview="assemblyPreview"
        :flow-sub-view="flowSubView"
        :word-page-layout-summary="wordPageLayoutSummary"
        :flow-html-loading-count="flowHtmlLoadingCount"
        :combined-flow-html-doc="combinedFlowHtmlDoc"
        @scroll-to-chapter="scrollFlowTextToChapter"
        @focus-single="previewNodeId = $event; previewMode = 'single'"
        @remove-chapter="removeChapterFromSelection"
      />
    </main>

    <!-- Right Splitter -->
    <PaneSplitter
      side="right"
      :resizing-side="resizingSide"
      label="调整变量汇总面板宽度"
      @pointerdown="startResize('right', $event)"
      @reset="resetPane('right')"
      @keydown="onSplitterKeyDown('right', $event)"
    />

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
      <div v-show="!isPreassemblyMode" class="flex min-h-0 flex-1 flex-col">
        <AssemblyExportSidebar
          :presets="presets"
          :active-preset-id="activePresetId"
          :variables="variables"
          :overrides="overrides"
          :ordered-checked-count="orderedCheckedNodeIds.length"
          :checked-two-column-count="checkedTwoColumnCount"
          :assembly-preview="assemblyPreview"
          :conflict-chapters="conflictChapters"
          :unresolved-chapters="unresolvedChapters"
          :highlighted-var-id="highlightedVarId"
          :allow-unresolved-export="allowUnresolvedExport"
          :word-page-layout-summary="wordPageLayoutSummary"
          :word-page-layout-error="wordPageLayoutError"
          :exporting-manual="exportingManual"
          @change-preset="emit('change-preset', $event)"
          @open-preset-manager="emit('open-preset-manager')"
          @update-override="(id, val) => emit('update-override', id, val)"
          @save-override-to-preset="(id, val) => emit('save-override-to-preset', id, val)"
          @update-variable-description="emit('update-variable-description', $event)"
          @update:highlighted-var-id="highlightedVarId = $event"
          @update:allow-unresolved-export="allowUnresolvedExport = $event"
          @jump-to-editor="emit('jump-to-editor', $event)"
          @export-word="handleExportAssembledWord"
          @send-to-queue="handleSendToCopyQueue"
        />
      </div>
    </aside>

    <!-- Resize guard overlay (prevents sandboxed preview iframe from swallowing mousemove) -->
    <div v-if="resizingSide !== null" class="fixed inset-0 z-50 cursor-col-resize select-none" />
  </div>
</template>
