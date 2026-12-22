<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  ExternalLink,
  FileText,
  FolderPlus,
  GitBranch,
  Image as ImageIcon,
  IndentDecrease,
  IndentIncrease,
  Languages,
  Layers,
  Link2,
  ListOrdered,
  Loader2,
  Pause,
  Play,
  Sparkles,
  Table2,
  Tag,
  Trash2,
  Unlink2,
  Wand2,
  X,
} from 'lucide-vue-next';
import { continuousCaptureApi, formatError } from '../services/tauri';
import type {
  CaptureBindAssignmentInput,
  CaptureContentKind,
  CaptureDraftItemDto,
  CommitCaptureMode,
  CommitCaptureResult,
  ContinuousCaptureStateDto,
  LanguageDto,
  NodeSummary,
  PlatformDto,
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
  selectedNodeId?: number | null;
  languages?: LanguageDto[];
  activeLang?: string;
  platforms?: PlatformDto[];
  activePlatformId?: number | null;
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
const commitMode = ref<CommitCaptureMode>('create_children');
const targetPlatformId = ref<number | null>(null);
const targetParentId = ref<number | null>(null);
const targetNodeId = ref<number | null>(null);
const defaultPlatformId = computed(
  () => props.platforms?.find((p) => p.isDefault)?.id ?? props.platforms?.[0]?.id ?? null,
);
const commitLang = ref<string>(props.activeLang ?? 'zh');
const confirmClear = ref(false);
const modeAutoHint = ref<string | null>(null);

const defaultLangCode = computed(
  () => props.languages?.find((l) => l.isDefault)?.code ?? 'zh'
);
const commitLangObj = computed(
  () => props.languages?.find((l) => l.code === commitLang.value) ?? null
);
const commitLangName = computed(() => commitLangObj.value?.name ?? commitLang.value);
const commitLangShort = computed(
  () => commitLangObj.value?.shortLabel ?? commitLang.value.toUpperCase()
);

const existingNodeMap = computed(() => {
  const map = new Map<number, NodeSummary>();
  for (const n of props.existingNodes) map.set(n.id, n);
  return map;
});

const currentTargetKey = computed(() =>
  props.target.kind === 'master' ? 'master' : `preassembly:${props.target.id}`
);

function getScopedBindNodeId(item: CaptureDraftItemDto): number | null {
  if (item.bindToNodeId == null) return null;
  if (item.bindTargetKey && item.bindTargetKey !== currentTargetKey.value) {
    return null;
  }
  return item.bindToNodeId;
}

function isStaleRowBind(item: CaptureDraftItemDto): boolean {
  const id = getScopedBindNodeId(item);
  return id !== null && !existingNodeMap.value.has(id);
}

function pickDefaultTargetNodeId(lang: string): number | null {
  if (props.selectedNodeId != null && existingNodeMap.value.has(props.selectedNodeId)) {
    return props.selectedNodeId;
  }
  const missing = orderedNodes.value.find(
    (opt) => !(opt.node.availableLangs ?? []).includes(lang)
  );
  return missing?.node.id ?? orderedNodes.value[0]?.node.id ?? null;
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      modeAutoHint.value = null;
      const initialLang = props.activeLang ?? defaultLangCode.value;
      commitLang.value = initialLang;
      targetPlatformId.value =
        props.activePlatformId ??
        (props.selectedNodeId != null ? existingNodeMap.value.get(props.selectedNodeId)?.platformId : null) ??
        defaultPlatformId.value;
      if (props.existingNodes.length > 0) {
        if (targetNodeId.value === null || !existingNodeMap.value.has(targetNodeId.value)) {
          targetNodeId.value = pickDefaultTargetNodeId(initialLang);
        }
        const hasAnyBound = items.value.some((i) => getScopedBindNodeId(i) != null);
        if (initialLang !== defaultLangCode.value || hasAnyBound) {
          commitMode.value = 'bind_existing';
        } else {
          commitMode.value = 'create_children';
        }
      } else {
        commitMode.value = 'create_children';
        targetNodeId.value = null;
      }
    }
  }
);

watch(commitLang, (nextLang, prevLang) => {
  if (!props.open || nextLang === prevLang) return;
  if (props.existingNodes.length === 0) return;
  if (nextLang !== defaultLangCode.value && commitMode.value !== 'bind_existing') {
    if (targetParentId.value !== null && existingNodeMap.value.has(targetParentId.value)) {
      targetNodeId.value = targetParentId.value;
    } else if (targetNodeId.value === null || !existingNodeMap.value.has(targetNodeId.value)) {
      targetNodeId.value = pickDefaultTargetNodeId(nextLang);
    }
    commitMode.value = 'bind_existing';
    const nextName = props.languages?.find((l) => l.code === nextLang)?.name ?? nextLang;
    modeAutoHint.value = `已自动切为「写入已有章节」，将写入目标章节的${nextName}版本（如需新建章节可手动切回）`;
  }
});

function setCommitMode(mode: CommitCaptureMode) {
  if (mode === 'bind_existing' && props.existingNodes.length === 0) return;
  modeAutoHint.value = null;
  if (mode === 'bind_existing' && commitMode.value !== 'bind_existing') {
    if (targetParentId.value !== null && existingNodeMap.value.has(targetParentId.value)) {
      targetNodeId.value = targetParentId.value;
    } else if (targetNodeId.value === null || !existingNodeMap.value.has(targetNodeId.value)) {
      targetNodeId.value = pickDefaultTargetNodeId(commitLang.value);
    }
  } else if (mode === 'create_children' && commitMode.value !== 'create_children') {
    if (targetNodeId.value !== null && existingNodeMap.value.has(targetNodeId.value)) {
      targetParentId.value = targetNodeId.value;
    }
  }
  commitMode.value = mode;
}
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

interface OrderedNodeOption {
  id: number;
  node: NodeSummary;
  label: string;
  compactLabel: string;
  hasCommitLang: boolean;
}

const orderedNodes = computed<OrderedNodeOption[]>(() => {
  const byParent = new Map<number | null, NodeSummary[]>();
  for (const n of props.existingNodes) {
    const arr = byParent.get(n.parentId) ?? [];
    arr.push(n);
    byParent.set(n.parentId, arr);
  }
  for (const arr of byParent.values()) {
    arr.sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  }
  const out: OrderedNodeOption[] = [];
  const lang = commitLang.value;
  const short = commitLangShort.value;
  const walk = (pid: number | null, depth: number) => {
    const children = byParent.get(pid) ?? [];
    for (const c of children) {
      const prefix = depth > 0 ? `${'　'.repeat(depth)}└ ` : '';
      const hasCommitLang = (c.availableLangs ?? []).includes(lang);
      const statusSuffix = hasCommitLang ? `（已有${short}·覆盖）` : `（缺${short}）`;
      out.push({
        id: c.id,
        node: c,
        label: `${prefix}${c.title}`,
        compactLabel: `${prefix}${c.title} ${statusSuffix}`,
        hasCommitLang,
      });
      walk(c.id, depth + 1);
    }
  };
  walk(null, 0);
  return out;
});

const parentNodeOptions = computed(() => orderedNodes.value);

const effectiveChapterItems = computed(() =>
  effectiveCommitItems.value.filter((i) => i.targetMode === 'chapter')
);

const isSingleChapterCommit = computed(() => effectiveChapterItems.value.length === 1);

function isItemInCommitScope(item: CaptureDraftItemDto): boolean {
  return selectedIds.value.size === 0 || selectedIds.value.has(item.id);
}

function resolveEffectiveBindNodeId(item: CaptureDraftItemDto): number | null {
  const scoped = getScopedBindNodeId(item);
  if (scoped !== null) {
    return existingNodeMap.value.has(scoped) ? scoped : null;
  }
  if (
    isSingleChapterCommit.value &&
    isItemInCommitScope(item) &&
    targetNodeId.value != null &&
    existingNodeMap.value.has(targetNodeId.value)
  ) {
    return targetNodeId.value;
  }
  return null;
}

const bindValidation = computed(() => {
  const missingIds = new Set<string>();
  const staleIds = new Set<string>();
  const conflictIds = new Set<string>();
  const seenRtfByNode = new Map<number, string[]>();
  let boundChapters = 0;
  let overwriteCount = 0;
  let newLangCount = 0;

  for (const item of effectiveChapterItems.value) {
    if (isStaleRowBind(item)) {
      staleIds.add(item.id);
      continue;
    }
    const nodeId = resolveEffectiveBindNodeId(item);
    if (nodeId === null) {
      missingIds.add(item.id);
      continue;
    }
    boundChapters++;
    const node = existingNodeMap.value.get(nodeId);
    if (item.contentKind !== 'pure_image') {
      const list = seenRtfByNode.get(nodeId) ?? [];
      list.push(item.id);
      seenRtfByNode.set(nodeId, list);
      if ((node?.availableLangs ?? []).includes(commitLang.value)) {
        overwriteCount++;
      } else {
        newLangCount++;
      }
    }
  }

  for (const ids of seenRtfByNode.values()) {
    if (ids.length > 1) {
      for (const id of ids) conflictIds.add(id);
    }
  }

  let blockingReason: string | null = null;
  if (staleIds.size > 0) {
    blockingReason = `有 ${staleIds.size} 条绑定的原章节已被删除，请重新选择或点「清除绑定」`;
  } else if (conflictIds.size > 0) {
    blockingReason = '存在多条采集项指向同一目标章节，请调整后再入库';
  } else if (missingIds.size > 0) {
    blockingReason = isSingleChapterCommit.value
      ? '请先选择要写入的目标章节'
      : `还有 ${missingIds.size} 条未指定目标章节，请逐行选择或点「顺位绑定」`;
  }

  return {
    boundChapters,
    overwriteCount,
    newLangCount,
    missingIds,
    staleIds,
    conflictIds,
    canCommit:
      effectiveCommitItems.value.length > 0 &&
      staleIds.size === 0 &&
      missingIds.size === 0 &&
      conflictIds.size === 0,
    blockingReason,
  };
});

const hasAnyBoundInScope = computed(() => {
  const pool =
    selectedIds.value.size > 0
      ? items.value.filter((i) => selectedIds.value.has(i.id))
      : items.value;
  return pool.some((i) => getScopedBindNodeId(i) != null);
});

function extractLeadingSectionKey(title: string): string | null {
  const trimmed = title.trim();
  if (!trimmed) return null;
  // Multi-level numeric: 1.2.3, 8.1, 12.4.1
  const dotted = trimmed.match(/^(\d+(?:\.\d+)+)(?=[\s、.)）\-—]|$)/);
  if (dotted) return dotted[1];
  // Appendix numeric: A.1, 附录A, Appendix A
  const appendix = trimmed.match(/^(?:附录|appendix)\s*([a-z](?:\.\d+)*)/i);
  if (appendix) return `app:${appendix[1].toLowerCase()}`;
  const alphaDotted = trimmed.match(/^([a-z]\.\d+(?:\.\d+)*)(?=[\s、.)）\-—]|$)/i);
  if (alphaDotted) return `app:${alphaDotted[1].toLowerCase()}`;
  // Chapter / Section Arabic: 第1章, Chapter 1, Section 2, 1. / 1、
  const chapterNum = trimmed.match(/^(?:第\s*(\d+)\s*[章节篇部分]|(?:chapter|section|part)\s*(\d+)|(\d+)[.、)）])(?=\s|$|\D)/i);
  if (chapterNum) {
    const num = chapterNum[1] ?? chapterNum[2] ?? chapterNum[3];
    if (num) return num;
  }
  // Chinese numeral headings: 一、 / 二、 / 第十一章
  const cnMatch = trimmed.match(/^(?:第\s*)?([一二三四五六七八九十百]+)(?:[、.．]|[章节篇部分])/);
  if (cnMatch) {
    const val = parseSimpleChineseNumeral(cnMatch[1]);
    if (val !== null) return String(val);
  }
  return null;
}

function parseSimpleChineseNumeral(text: string): number | null {
  const digits: Record<string, number> = {
    一: 1, 二: 2, 三: 3, 四: 4, 五: 5, 六: 6, 七: 7, 八: 8, 九: 9,
  };
  if (text === '十') return 10;
  if (text.length === 1 && digits[text]) return digits[text];
  if (text.startsWith('十') && text.length === 2 && digits[text[1]]) {
    return 10 + digits[text[1]];
  }
  const tenIdx = text.indexOf('十');
  if (tenIdx === 1 && digits[text[0]]) {
    const tens = digits[text[0]] * 10;
    if (text.length === 2) return tens;
    if (text.length === 3 && digits[text[2]]) return tens + digits[text[2]];
  }
  return null;
}

function targetChapterBatchItems(): CaptureDraftItemDto[] {
  const pool =
    selectedIds.value.size > 0
      ? items.value.filter((i) => selectedIds.value.has(i.id))
      : items.value;
  return pool.filter((i) => i.targetMode === 'chapter');
}

async function handleSmartMatchByNumbering() {
  const chapterItems = targetChapterBatchItems();
  if (chapterItems.length === 0 || orderedNodes.value.length === 0) return;

  const byKey = new Map<string, NodeSummary[]>();
  const byTitle = new Map<string, NodeSummary[]>();
  for (const opt of orderedNodes.value) {
    const key = extractLeadingSectionKey(opt.node.title);
    if (key) {
      const list = byKey.get(key) ?? [];
      list.push(opt.node);
      byKey.set(key, list);
    }
    const normTitle = opt.node.title.trim().toLowerCase();
    if (normTitle) {
      const list = byTitle.get(normTitle) ?? [];
      list.push(opt.node);
      byTitle.set(normTitle, list);
    }
  }

  const usedNodes = new Set<number>();
  const assignments: CaptureBindAssignmentInput[] = [];
  let matched = 0;

  for (const item of chapterItems) {
    let candidate: NodeSummary | undefined;
    const key = extractLeadingSectionKey(item.title);
    if (key) {
      candidate = (byKey.get(key) ?? []).find((n) => !usedNodes.has(n.id));
    }
    if (!candidate) {
      const normTitle = item.title.trim().toLowerCase();
      candidate = (byTitle.get(normTitle) ?? []).find((n) => !usedNodes.has(n.id));
    }
    if (candidate) {
      usedNodes.add(candidate.id);
      assignments.push({ itemId: item.id, nodeId: candidate.id });
      matched++;
    }
  }

  if (matched === 0) {
    emit('notify', {
      text: '未检测到可按编号或同名自动匹配的章节，可直接点击「顺位绑定」或逐行选择目标章节',
      kind: 'info',
    });
    return;
  }

  await runMutation(
    () =>
      continuousCaptureApi.batchUpdateItems({
        ids: [],
        bindTargetKey: currentTargetKey.value,
        bindAssignments: assignments,
      }),
    `已按编号/标题自动匹配 ${matched} / ${chapterItems.length} 个已有章节`
  );
}

async function handleSequentialBind() {
  const chapterItems = targetChapterBatchItems();
  if (chapterItems.length === 0 || orderedNodes.value.length === 0) return;

  let candidates: OrderedNodeOption[];
  if (targetNodeId.value !== null) {
    const startIdx = orderedNodes.value.findIndex((o) => o.id === targetNodeId.value);
    candidates = startIdx >= 0 ? orderedNodes.value.slice(startIdx) : orderedNodes.value;
  } else {
    const missingLangNodes = orderedNodes.value.filter((o) => !o.hasCommitLang);
    candidates = missingLangNodes.length >= chapterItems.length ? missingLangNodes : orderedNodes.value;
  }

  const assignments: CaptureBindAssignmentInput[] = [];
  let bound = 0;
  for (let idx = 0; idx < chapterItems.length; idx++) {
    const target = candidates[idx];
    if (!target) break;
    assignments.push({ itemId: chapterItems[idx].id, nodeId: target.id });
    bound++;
  }

  if (bound === 0) return;
  await runMutation(
    () =>
      continuousCaptureApi.batchUpdateItems({
        ids: [],
        bindTargetKey: currentTargetKey.value,
        bindAssignments: assignments,
      }),
    bound < chapterItems.length
      ? `已顺位绑定前 ${bound} 条（剩余 ${chapterItems.length - bound} 条超出后续章节数，请手动指定）`
      : `已按目录顺序为 ${bound} 条采集项绑定目标章节`
  );
}

async function handleClearBindings() {
  const pool =
    selectedIds.value.size > 0
      ? items.value.filter((i) => selectedIds.value.has(i.id))
      : items.value;
  const ids = pool.filter((i) => getScopedBindNodeId(i) != null).map((i) => i.id);
  if (ids.length === 0) return;
  await runMutation(
    () =>
      continuousCaptureApi.batchUpdateItems({
        ids,
        updateBindTarget: true,
        bindToNodeId: null,
        bindTargetKey: null,
      }),
    `已清除 ${ids.length} 条目标章节绑定`
  );
}

async function handleRowBindChange(item: CaptureDraftItemDto, ev: Event) {
  const raw = (ev.target as HTMLSelectElement).value;
  const nextNodeId = raw ? Number(raw) : null;
  const valid = nextNodeId !== null && Number.isFinite(nextNodeId);
  await handleUpdateItem({
    id: item.id,
    updateBindTarget: true,
    bindToNodeId: valid ? nextNodeId : null,
    bindTargetKey: valid ? currentTargetKey.value : null,
  });
}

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
  if (commitMode.value === 'bind_existing' && !bindValidation.value.canCommit) {
    if (bindValidation.value.blockingReason) {
      emit('notify', { text: bindValidation.value.blockingReason, kind: 'error' });
    }
    return;
  }
  committing.value = true;
  try {
    const itemIds =
      selectedIds.value.size > 0
        ? items.value.filter((i) => selectedIds.value.has(i.id)).map((i) => i.id)
        : null;
    const result = await continuousCaptureApi.commitSession({
      target: props.target,
      mode: commitMode.value,
      targetParentId: commitMode.value === 'create_children' ? targetParentId.value : null,
      targetPlatformId:
        commitMode.value === 'create_children' && targetParentId.value === null
          ? targetPlatformId.value
          : null,
      targetNodeId: commitMode.value === 'bind_existing' ? targetNodeId.value : null,
      itemIds,
      clearCommitted: true,
      lang: commitLang.value,
    });
    selectedIds.value = new Set();
    modeAutoHint.value = null;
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

      <!-- Smart mode switch hint -->
      <div
        v-if="modeAutoHint"
        class="flex shrink-0 items-center justify-between gap-2 border-b border-emerald-200 bg-emerald-50 px-5 py-1.5 text-xs text-emerald-800"
      >
        <div class="flex items-center gap-2">
          <Languages class="h-3.5 w-3.5 shrink-0 text-emerald-600" />
          <span>{{ modeAutoHint }}</span>
        </div>
        <button
          type="button"
          class="rounded p-0.5 text-emerald-600 hover:bg-emerald-100"
          @click="modeAutoHint = null"
        >
          <X class="h-3.5 w-3.5" />
        </button>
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

              <template v-if="commitMode === 'bind_existing'">
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded border border-emerald-200 bg-emerald-50 px-2 py-1 text-[11px] font-medium text-emerald-700 hover:bg-emerald-100 disabled:opacity-40"
                  :disabled="busy || items.length === 0 || existingNodes.length === 0"
                  title="根据标题开头的章节编号（如 8.1、11.1.2、第3章）或同名标题自动匹配已有章节"
                  @click="handleSmartMatchByNumbering"
                >
                  <Wand2 class="h-3 w-3" />
                  编号智能匹配
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded border border-indigo-200 bg-indigo-50 px-2 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100 disabled:opacity-40"
                  :disabled="busy || items.length === 0 || existingNodes.length === 0"
                  title="从底部所选「目标章节 / 顺位起点」开始，按目录顺序依次绑定各条采集项"
                  @click="handleSequentialBind"
                >
                  <ListOrdered class="h-3 w-3" />
                  顺位绑定
                </button>
                <button
                  v-if="hasAnyBoundInScope"
                  type="button"
                  class="inline-flex items-center gap-1 rounded border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-40"
                  :disabled="busy"
                  title="清除所选或全部采集项的目标章节绑定"
                  @click="handleClearBindings"
                >
                  <Unlink2 class="h-3 w-3" />
                  清除绑定
                </button>
              </template>

              <template v-else>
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
              </template>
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
              :style="{
                marginLeft: `${commitMode === 'create_children' && item.targetMode === 'chapter' ? item.depth * 22 : commitMode === 'create_children' ? 12 : 0}px`,
              }"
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

              <!-- Inline Target Node Picker in Bind-Existing Mode -->
              <template v-if="commitMode === 'bind_existing' && item.targetMode === 'chapter'">
                <div class="flex shrink-0 items-center gap-1" @click.stop>
                  <Link2
                    class="h-3 w-3 shrink-0"
                    :class="
                      bindValidation.staleIds.has(item.id) || bindValidation.conflictIds.has(item.id)
                        ? 'text-rose-500'
                        : resolveEffectiveBindNodeId(item) !== null
                          ? 'text-emerald-600'
                          : 'text-slate-400'
                    "
                  />
                  <select
                    :value="isStaleRowBind(item) ? '' : (getScopedBindNodeId(item) ?? '')"
                    class="w-[175px] rounded border px-1.5 py-0.5 text-[11px] focus:outline-none"
                    :class="
                      bindValidation.staleIds.has(item.id) || bindValidation.conflictIds.has(item.id)
                        ? 'border-rose-300 bg-rose-50 text-rose-800 focus:border-rose-500'
                        : resolveEffectiveBindNodeId(item) !== null
                          ? 'border-emerald-300 bg-emerald-50/50 text-slate-800 focus:border-emerald-500'
                          : 'border-slate-300 bg-white text-slate-500 focus:border-blue-500'
                    "
                    :disabled="busy || committing"
                    title="选择要写入多语种内容的已有章节"
                    @change="handleRowBindChange(item, $event)"
                  >
                    <option value="">
                      {{
                        isStaleRowBind(item)
                          ? '— 原章节已删，请重选 —'
                          : isSingleChapterCommit &&
                              isItemInCommitScope(item) &&
                              targetNodeId !== null &&
                              existingNodeMap.has(targetNodeId)
                            ? `跟随底部：${existingNodeMap.get(targetNodeId)?.title}`
                            : '— 选择目标章节 —'
                      }}
                    </option>
                    <option v-for="opt in orderedNodes" :key="opt.id" :value="opt.id">
                      {{ opt.compactLabel }}
                    </option>
                  </select>
                  <span
                    v-if="bindValidation.staleIds.has(item.id)"
                    class="shrink-0 rounded bg-rose-100 px-1.5 py-0.5 text-[10px] font-semibold text-rose-700"
                    title="该条原绑定的章节已被删除，请重新选择或清除绑定"
                  >
                    原章节已删
                  </span>
                  <span
                    v-else-if="bindValidation.conflictIds.has(item.id)"
                    class="shrink-0 rounded bg-rose-100 px-1.5 py-0.5 text-[10px] font-semibold text-rose-700"
                    title="本次入库中存在多条采集项指向同一个目标章节"
                  >
                    目标冲突
                  </span>
                  <span
                    v-else-if="resolveEffectiveBindNodeId(item) !== null"
                    class="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium"
                    :class="
                      (existingNodeMap.get(resolveEffectiveBindNodeId(item)!)?.availableLangs ?? []).includes(commitLang)
                        ? 'bg-amber-50 text-amber-700 ring-1 ring-amber-200'
                        : 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200'
                    "
                  >
                    {{
                      (existingNodeMap.get(resolveEffectiveBindNodeId(item)!)?.availableLangs ?? []).includes(commitLang)
                        ? `覆盖${commitLangShort}`
                        : `新增${commitLangShort}`
                    }}
                  </span>
                  <span
                    v-else-if="bindValidation.missingIds.has(item.id)"
                    class="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-500"
                  >
                    待指定
                  </span>
                </div>
              </template>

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
                v-else-if="commitMode === 'create_children' && item.nodeKind === 'parallel'"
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
            :commit-mode="commitMode"
            :commit-lang="commitLang"
            :commit-lang-name="commitLangName"
            :commit-lang-short="commitLangShort"
            :current-target-key="currentTargetKey"
            :fallback-target-node-id="targetNodeId"
            :is-single-chapter-commit="isSingleChapterCommit"
            @update-item="handleUpdateItem"
          />
        </div>
      </div>

      <!-- Bottom Commit Footer -->
      <div class="flex shrink-0 flex-wrap items-center justify-between gap-3 border-t border-slate-200 bg-slate-50 px-5 py-3">
        <div class="flex flex-wrap items-center gap-3">
          <!-- Commit Mode Segmented Switch -->
          <div class="inline-flex items-center rounded-md border border-slate-300 bg-white p-0.5 text-xs shadow-2xs">
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded px-2.5 py-1 text-xs font-medium transition-colors"
              :class="
                commitMode === 'create_children'
                  ? 'bg-blue-600 text-white shadow-2xs'
                  : 'text-slate-600 hover:bg-slate-100'
              "
              :disabled="committing"
              @click="setCommitMode('create_children')"
            >
              <FolderPlus class="h-3.5 w-3.5" />
              新建章节
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded px-2.5 py-1 text-xs font-medium transition-colors disabled:opacity-40"
              :class="
                commitMode === 'bind_existing'
                  ? 'bg-emerald-600 text-white shadow-2xs'
                  : 'text-slate-600 hover:bg-slate-100'
              "
              :disabled="committing || existingNodes.length === 0"
              title="将采集内容直接写入已有章节的指定语种，不会新建子章节"
              @click="setCommitMode('bind_existing')"
            >
              <Languages class="h-3.5 w-3.5" />
              写入已有章节（多语种）
            </button>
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

          <div
            v-if="commitMode === 'create_children' && targetParentId === null && (platforms?.length ?? 0) > 0"
            class="flex items-center gap-1.5 text-xs"
          >
            <label class="font-medium text-slate-700">目标平台：</label>
            <select
              v-model="targetPlatformId"
              class="max-w-[160px] rounded-md border border-slate-300 bg-white px-2 py-1.5 text-xs font-medium text-slate-800 focus:border-blue-500 focus:outline-none"
              :disabled="committing"
            >
              <option v-for="p in platforms" :key="p.id" :value="p.id">
                {{ p.name }}{{ p.code ? ` (${p.code})` : '' }}
              </option>
            </select>
          </div>

          <div v-if="commitMode === 'create_children'" class="flex items-center gap-1.5 text-xs">
            <label class="font-medium text-slate-700">父章节位置：</label>
            <select
              v-model="targetParentId"
              class="max-w-[230px] rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              :disabled="committing"
            >
              <option :value="null">根目录（作为顶级章节）</option>
              <option v-for="opt in parentNodeOptions" :key="opt.id" :value="opt.id">
                {{ opt.label }}
              </option>
            </select>
          </div>

          <div v-else class="flex items-center gap-1.5 text-xs">
            <label class="font-medium text-emerald-800">
              {{ isSingleChapterCommit ? '目标章节：' : '顺位起点：' }}
            </label>
            <select
              v-model="targetNodeId"
              class="max-w-[260px] rounded-md border border-emerald-300 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none"
              :disabled="committing || orderedNodes.length === 0"
            >
              <option :value="null">请选择已有章节…</option>
              <option v-for="opt in orderedNodes" :key="opt.id" :value="opt.id">
                {{ opt.compactLabel }}
              </option>
            </select>
          </div>

          <div class="flex items-center gap-2 text-xs text-slate-500">
            <template v-if="commitMode === 'bind_existing'">
              <span
                v-if="bindValidation.blockingReason"
                class="inline-flex items-center gap-1 font-medium text-amber-700"
              >
                <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
                {{ bindValidation.blockingReason }}
              </span>
              <span v-else>
                将写入 <strong class="text-emerald-700">{{ bindValidation.boundChapters }}</strong> 个已有章节（{{ commitLangName }}）
                <template v-if="bindValidation.overwriteCount > 0">
                  · 覆盖 <strong class="text-amber-700">{{ bindValidation.overwriteCount }}</strong> 章
                </template>
              </span>
            </template>
            <template v-else>
              <span>将新建 <strong class="text-slate-800">{{ commitSummary.chapters }}</strong> 章（{{ commitLangName }}）</span>
            </template>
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
            :disabled="
              committing ||
              commitSummary.total === 0 ||
              (commitMode === 'bind_existing' && !bindValidation.canCommit)
            "
            @click="handleCommit"
          >
            <Loader2 v-if="committing" class="h-3.5 w-3.5 animate-spin" />
            <CheckCircle2 v-else class="h-3.5 w-3.5" />
            {{
              committing
                ? '正在写入模板库…'
                : commitMode === 'bind_existing'
                  ? selectedIds.size > 0
                    ? `写入所选至已有章节 (${commitSummary.total} 项)`
                    : `写入已有章节 (${commitSummary.total} 项)`
                  : selectedIds.size > 0
                    ? `新建入库所选 (${commitSummary.total} 项)`
                    : `全部新建入库 (${commitSummary.total} 项)`
            }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
