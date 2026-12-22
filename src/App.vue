<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import type { UnlistenFn } from '@tauri-apps/api/event';
import {
  api as masterApi,
  continuousCaptureApi,
  createWorkspaceApi,
  formatError,
} from './services/tauri';
import { provideWorkspaceApi } from './composables/useWorkspaceApi';
import { usePreassemblyEditor } from './composables/usePreassemblyEditor';
import { useThreeColumnLayout } from './composables/useThreeColumnLayout';
import PreassemblyLibrary from './components/preassembly/PreassemblyLibrary.vue';
import PreassemblyTaskTree from './components/preassembly/PreassemblyTaskTree.vue';
import PreassemblyNoteCards from './components/preassembly/PreassemblyNoteCards.vue';
import AppHeaderBar from './components/AppHeaderBar.vue';
import PaneSplitter from './components/PaneSplitter.vue';
import ToastStack, { type ToastItem } from './components/ToastStack.vue';
import type {
  AppInfo,
  BatchCreateNodesResult,
  BindingMode,
  BindingScope,
  CommitCaptureResult,
  ContinuousCaptureStateDto,
  CopyQueueItem,
  CreateNodeInput,
  CreatePlatformInput,
  DeletePlatformInput,
  FragmentDetail,
  LanguageDto,
  MatchHighlightDto,
  NodeSummary,
  PlatformDto,
  PresetDto,
  RenderPreviewResult,
  UpdateBindingInput,
  UpdateNodeInput,
  UpdatePlatformInput,
  UpsertLanguageInput,
  LayoutColumns,
  UpsertVariableInput,
  VariableBindingDto,
  VariableDefDto,
} from './types/api';
import {
  sanitizeWordPageLayout,
  useWordPageLayout,
  validateWordPageLayout,
} from './utils/wordLayout';
import ChapterTree from './components/ChapterTree.vue';
import FragmentWorkspace from './components/FragmentWorkspace.vue';
import VariablePanel from './components/VariablePanel.vue';
import ManualAssemblyView from './components/ManualAssemblyView.vue';
import CopyQueueDrawer from './components/CopyQueueDrawer.vue';
import PresetManagerModal from './components/PresetManagerModal.vue';
import BackupModal from './components/BackupModal.vue';
import ConfirmModal from './components/ConfirmModal.vue';
import ContinuousCaptureWorkbench from './components/ContinuousCaptureWorkbench.vue';
import TocImportModal from './components/TocImportModal.vue';
import LanguageManagerModal from './components/LanguageManagerModal.vue';
import PlatformManagerModal from './components/PlatformManagerModal.vue';

const props = defineProps<{ workspaceId?: string; suspended?: boolean }>();
const emit = defineEmits<{ 'open-workspace': [id: string]; 'close-workspace': [] }>();
// WorkspaceHost keys each editor by ID so late responses stay with the original database.
const workspaceId = props.workspaceId;
const api = workspaceId
  ? { ...masterApi, ...createWorkspaceApi({ kind: 'preassembly', id: workspaceId }) }
  : masterApi;
provideWorkspaceApi(computed(() => api));
const appInfo = ref<AppInfo | null>(null);
const { wordPageLayout } = useWordPageLayout();
const nodes = ref<NodeSummary[]>([]);
const platforms = ref<PlatformDto[]>([]);
const variables = ref<VariableDefDto[]>([]);
const presets = ref<PresetDto[]>([]);
const languages = ref<LanguageDto[]>([]);
const activePlatformId = ref<number | null>(null);

const ACTIVE_LANG_STORAGE_KEY = 't-manual:active-lang:v1';
function loadSavedLang(): string {
  try {
    return window.localStorage.getItem(ACTIVE_LANG_STORAGE_KEY) || 'zh';
  } catch {
    return 'zh';
  }
}
const activeLang = ref<string>(loadSavedLang());
const defaultLangCode = computed(
  () => languages.value.find((l) => l.isDefault)?.code ?? 'zh',
);
const activeLangObj = computed(
  () => languages.value.find((l) => l.code === activeLang.value) ?? null,
);
const activeLangName = computed(() => activeLangObj.value?.name ?? activeLang.value);

const selectedNodeId = ref<number | null>(null);
const activePresetId = ref<number | null>(null);
const currentFragment = ref<FragmentDetail | null>(null);
const referenceFragment = ref<FragmentDetail | null>(null);
const highlights = ref<MatchHighlightDto[]>([]);
const renderPreview = ref<RenderPreviewResult | null>(null);
const activeBindingId = ref<number | null>(null);
const rebindTargetBindingId = ref<number | null>(null);
const pendingReanchorMeta = ref<{
  bindingId: number;
  variableId?: number;
  scope?: BindingScope;
} | null>(null);

const overrides = reactive<Record<string, string>>({});
const loading = ref(false);
const copying = ref(false);
const exporting = ref(false);
const quickOpening = ref(false);

// Modals & Drawers
const activeView = ref<'editor' | 'assembly' | 'library'>('editor');
const assemblyRef = ref<InstanceType<typeof ManualAssemblyView> | null>(null);
const libraryRef = ref<InstanceType<typeof PreassemblyLibrary> | null>(null);
const taskTreeRef = ref<InstanceType<typeof PreassemblyTaskTree> | null>(null);
const presetModalOpen = ref(false);
const backupModalOpen = ref(false);
const captureWorkbenchOpen = ref(false);
const tocImportModalOpen = ref(false);
const tocImportInitialPlatformId = ref<number | null>(null);
const languageModalOpen = ref(false);
const platformModalOpen = ref(false);
const platformEditId = ref<number | null>(null);
const continuousCaptureState = ref<ContinuousCaptureStateDto | null>(null);
let unlistenCaptureUpdated: UnlistenFn | null = null;
let unlistenCaptureOpenWorkbench: UnlistenFn | null = null;
const queueOpen = ref(false);
const treeModalOpen = ref(false);
const copyQueue = ref<CopyQueueItem[]>([]);
const queueIndex = ref(0);

// In-app confirmation modal (avoids Tauri dialog plugin async window.confirm bug)
const confirmState = reactive({
  open: false,
  title: '',
  message: '',
  confirmText: '确认',
  cancelText: '取消',
  danger: true,
});
let confirmResolver: ((result: boolean) => void) | null = null;

function askConfirm(opts: {
  title: string;
  message: string;
  confirmText?: string;
  cancelText?: string;
  danger?: boolean;
}): Promise<boolean> {
  if (confirmResolver) {
    confirmResolver(false);
    confirmResolver = null;
  }
  confirmState.title = opts.title;
  confirmState.message = opts.message;
  confirmState.confirmText = opts.confirmText ?? '确认';
  confirmState.cancelText = opts.cancelText ?? '取消';
  confirmState.danger = opts.danger ?? true;
  confirmState.open = true;
  return new Promise((resolve) => {
    confirmResolver = resolve;
  });
}

function resolveConfirm(result: boolean) {
  confirmState.open = false;
  const resolver = confirmResolver;
  confirmResolver = null;
  resolver?.(result);
}

function countDescendants(nodeId: number): number {
  const seen = new Set<number>([nodeId]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const n of nodes.value) {
      if (n.parentId !== null && seen.has(n.parentId) && !seen.has(n.id)) {
        seen.add(n.id);
        changed = true;
      }
    }
  }
  return seen.size - 1;
}

// Toast notifications
const toasts = ref<ToastItem[]>([]);
let toastSeq = 0;

function notify(text: string, kind: 'success' | 'error' | 'info' = 'info') {
  const id = ++toastSeq;
  toasts.value.push({ id, kind, text });
  setTimeout(() => {
    toasts.value = toasts.value.filter((t) => t.id !== id);
  }, 4200);
}

const project = usePreassemblyEditor(
  workspaceId ?? '',
  nodes,
  selectedNodeId,
  activePresetId,
  overrides,
  notify,
  activeLang
);
const { state: projectState, cards: noteCards, saving, error: saveError, packaging, globalNote, chapterNotes, wordIds } = project;

async function startPreassembly() {
  activeView.value = 'assembly';
  await nextTick();
  await assemblyRef.value?.enterPreassemblyMode();
}

async function leaveProject() {
  if (await flushEdits()) emit('close-workspace');
}

async function exportProjectWord() {
  if (!projectState.value || exporting.value) return;
  const layoutError = validateWordPageLayout(wordPageLayout.value);
  if (layoutError) {
    notify(`页面格式设置无效：${layoutError}`, 'error');
    return;
  }
  exporting.value = true;
  try {
    if (!(await project.flush())) return;
    const path = await api.pickAssemblyWordSavePath(projectState.value.summary.title);
    if (!path) return;
    const result = await api.exportAssembledManualToWord(
      wordIds.value,
      activePresetId.value,
      getOverridesPayload(),
      path,
      false,
      activeLang.value,
      false,
      sanitizeWordPageLayout(wordPageLayout.value)
    );
    notify(`已导出 ${result.chapterCount} 章至 ${result.path}`, 'success');
    for (const warning of result.warnings) notify(warning, 'info');
  } catch (err) {
    notify(formatError(err), 'error');
  } finally {
    exporting.value = false;
  }
}

function restoreDraftSettings(id: number | null, values: Record<string, string>) {
  activePresetId.value = presets.value.some(p => p.id === id) ? id : null;
  clearOverrides();
  for (const variable of variables.value) {
    if (String(variable.id) in values) overrides[String(variable.id)] = values[String(variable.id)];
  }
}

const workspaceRef = ref<InstanceType<typeof FragmentWorkspace> | null>(null);
const treeRef = ref<InstanceType<typeof ChapterTree> | null>(null);
const workstationRef = ref<HTMLElement | null>(null);

// ==================== Resizable 3-Column Layout ====================
const {
  paneWidths: panelWidths,
  resizingSide,
  startResize,
  resetPane: resetPanelWidth,
  onSplitterKeyDown,
} = useThreeColumnLayout(workstationRef, {
  storageKey: 't-manual:layout-widths:v1',
  defaultLeft: 304,
  defaultRight: 344,
  minLeft: 220,
  maxLeft: 560,
  minRight: 250,
  maxRight: 560,
  minCenter: 340,
  narrowMinLeft: 180,
  narrowMinRight: 200,
});

const selectedNode = computed(
  () => nodes.value.find((n) => n.id === selectedNodeId.value) ?? null
);

const activePresetName = computed(
  () => presets.value.find((p) => p.id === activePresetId.value)?.name ?? '默认基础值'
);

function getOverridesPayload(): Record<string, string> | null {
  const keys = Object.keys(overrides);
  if (keys.length === 0) return null;
  return { ...overrides };
}

function clearOverrides() {
  for (const k of Object.keys(overrides)) delete overrides[k];
}

async function refreshGlobalState() {
  const langList = await api.listLanguages();
  languages.value = langList;
  if (langList.length > 0 && !langList.some((l) => l.code === activeLang.value)) {
    activeLang.value = langList.find((l) => l.isDefault)?.code ?? langList[0].code;
  }
  const [info, platformList, nodeList, varList, presetList] = await Promise.all([
    api.getAppInfo(),
    api.listPlatforms(),
    api.listNodes(activeLang.value),
    api.listVariables(),
    api.listPresets(),
  ]);
  appInfo.value = info;
  platforms.value = platformList;
  nodes.value = nodeList;
  variables.value = varList;
  presets.value = presetList;
  project.refreshTasks();

  if (activePlatformId.value !== null && !platformList.some((p) => p.id === activePlatformId.value)) {
    activePlatformId.value = null;
  }

  if (activePresetId.value !== null && !presetList.some((p) => p.id === activePresetId.value)) {
    activePresetId.value = presetList[0]?.id ?? null;
  }
  if (selectedNodeId.value !== null && !nodeList.some((n) => n.id === selectedNodeId.value)) {
    selectedNodeId.value = nodeList[0]?.id ?? null;
  }
}

let fragmentLoadSeq = 0;

async function loadSelectedFragment() {
  const seq = ++fragmentLoadSeq;
  const targetNodeId = selectedNodeId.value;
  activeBindingId.value = null;
  rebindTargetBindingId.value = null;
  pendingReanchorMeta.value = null;
  // Clear previous node's fragment immediately when switching nodes or languages
  if (
    currentFragment.value &&
    (currentFragment.value.nodeId !== targetNodeId || currentFragment.value.lang !== activeLang.value)
  ) {
    currentFragment.value = null;
    highlights.value = [];
    renderPreview.value = null;
  }
  if (targetNodeId === null) {
    currentFragment.value = null;
    referenceFragment.value = null;
    highlights.value = [];
    renderPreview.value = null;
    loading.value = false;
    return;
  }
  loading.value = true;
  try {
    const curLang = activeLang.value;
    const defLang = defaultLangCode.value;
    const [frag, refFrag] = await Promise.all([
      api.getFragment(targetNodeId, curLang),
      curLang !== defLang ? api.getFragment(targetNodeId, defLang) : Promise.resolve(null),
    ]);
    if (seq !== fragmentLoadSeq) return;
    currentFragment.value = frag;
    referenceFragment.value = refFrag;
    if (frag) {
      await Promise.all([refreshHighlights(seq), refreshRenderPreview(seq)]);
    } else {
      highlights.value = [];
      renderPreview.value = null;
    }
  } catch (err) {
    if (seq === fragmentLoadSeq) {
      notify(`加载片段失败：${formatError(err)}`, 'error');
    }
  } finally {
    if (seq === fragmentLoadSeq) {
      loading.value = false;
    }
  }
}

async function refreshHighlights(expectedSeq?: number) {
  const targetSeq = expectedSeq ?? fragmentLoadSeq;
  const targetNodeId = selectedNodeId.value;
  if (targetNodeId === null || !currentFragment.value || currentFragment.value.nodeId !== targetNodeId) {
    highlights.value = [];
    return;
  }
  try {
    const list = await api.locateVariableMatches(targetNodeId, null, null, activeLang.value);
    if (targetSeq !== fragmentLoadSeq || selectedNodeId.value !== targetNodeId) return;
    highlights.value = list;
  } catch {
    if (targetSeq === fragmentLoadSeq && selectedNodeId.value === targetNodeId) {
      highlights.value = [];
    }
  }
}

async function refreshRenderPreview(expectedSeq?: number) {
  const targetSeq = expectedSeq ?? fragmentLoadSeq;
  const targetNodeId = selectedNodeId.value;
  if (targetNodeId === null || !currentFragment.value || currentFragment.value.nodeId !== targetNodeId) {
    renderPreview.value = null;
    return;
  }
  try {
    const result = await api.previewRenderedFragment(
      targetNodeId,
      activePresetId.value,
      getOverridesPayload(),
      activeLang.value
    );
    if (targetSeq !== fragmentLoadSeq || selectedNodeId.value !== targetNodeId) return;
    renderPreview.value = result;
  } catch (err) {
    if (targetSeq === fragmentLoadSeq && selectedNodeId.value === targetNodeId) {
      notify(`计算预览失败：${formatError(err)}`, 'error');
    }
  }
}

watch(selectedNodeId, () => {
  loadSelectedFragment();
});

async function handleSelectLang(code: string) {
  if (!code || code === activeLang.value) return;
  activeLang.value = code;
  try {
    window.localStorage.setItem(ACTIVE_LANG_STORAGE_KEY, code);
  } catch {
    // Ignore storage errors
  }
  await refreshGlobalState();
  await loadSelectedFragment();
}

async function handleUpsertLanguage(input: UpsertLanguageInput) {
  try {
    languages.value = await api.upsertLanguage(input);
    notify(`已保存语种「${input.name}」`, 'success');
  } catch (err) {
    notify(`保存语种失败：${formatError(err)}`, 'error');
  }
}

async function handleDeleteLanguage(code: string) {
  try {
    languages.value = await api.deleteLanguage(code);
    if (activeLang.value === code) {
      await handleSelectLang(defaultLangCode.value);
    }
    notify(`已移除语种 ${code}`, 'info');
  } catch (err) {
    notify(`移除语种失败：${formatError(err)}`, 'error');
  }
}

async function handleCopyFromDefaultLang() {
  if (selectedNodeId.value === null) return;
  const targetNodeId = selectedNodeId.value;
  const seq = ++fragmentLoadSeq;
  loading.value = true;
  try {
    const frag = await api.copyFragmentToLang(targetNodeId, defaultLangCode.value, activeLang.value);
    await refreshGlobalState();
    if (seq === fragmentLoadSeq && selectedNodeId.value === targetNodeId) {
      currentFragment.value = frag;
      await Promise.all([refreshHighlights(seq), refreshRenderPreview(seq)]);
    }
    notify(`已将原稿模板复制到「${activeLangName.value}」`, 'success');
  } catch (err) {
    notify(`复制模板失败：${formatError(err)}`, 'error');
  } finally {
    if (seq === fragmentLoadSeq) loading.value = false;
  }
}

watch(activePresetId, () => {
  clearOverrides();
  refreshRenderPreview();
}, { flush: 'sync' });

// ==================== Platform Actions ====================

function openPlatformManager(editId?: number | null) {
  platformEditId.value = editId ?? null;
  platformModalOpen.value = true;
}

function openTocImportModal(platformId?: number | null) {
  tocImportInitialPlatformId.value = platformId ?? activePlatformId.value;
  tocImportModalOpen.value = true;
}

async function handleCreatePlatform(input: CreatePlatformInput) {
  try {
    const created = await api.createPlatform(input);
    await refreshGlobalState();
    notify(`已创建平台文件夹「${created.name}」`, 'success');
  } catch (err) {
    notify(`创建平台失败：${formatError(err)}`, 'error');
  }
}

async function handleUpdatePlatform(input: UpdatePlatformInput) {
  try {
    const updated = await api.updatePlatform(input);
    await refreshGlobalState();
    notify(`平台「${updated.name}」已更新`, 'success');
  } catch (err) {
    notify(`更新平台失败：${formatError(err)}`, 'error');
  }
}

async function handleReorderPlatforms(platformIds: number[]) {
  try {
    platforms.value = await api.reorderPlatforms({ platformIds });
  } catch (err) {
    notify(`调整平台顺序失败：${formatError(err)}`, 'error');
  }
}

async function handleDeletePlatform(input: DeletePlatformInput) {
  try {
    if (workspaceId && !(await project.flush())) return;
    await api.deletePlatform(input);
    if (activePlatformId.value === input.id) {
      activePlatformId.value = null;
    }
    await refreshGlobalState();
    notify(
      input.migrateToPlatformId != null ? '章节已迁移并删除原平台' : '平台文件夹已删除',
      'info'
    );
  } catch (err) {
    notify(`删除平台失败：${formatError(err)}`, 'error');
  }
}

// ==================== Tree Actions ====================

async function handleCreateNode(input: CreateNodeInput) {
  try {
    const created = await api.createNode(input);
    await refreshGlobalState();
    selectedNodeId.value = created.id;
    notify(`已创建章节「${created.title}」`, 'success');
  } catch (err) {
    notify(`创建失败：${formatError(err)}`, 'error');
  }
}

async function handleUpdateNode(input: UpdateNodeInput) {
  try {
    await api.updateNode(input);
    await refreshGlobalState();
    notify('章节信息已更新', 'success');
  } catch (err) {
    notify(`更新失败：${formatError(err)}`, 'error');
  }
}

async function handleUpdateNodeColumns(payload: { nodeId: number; layoutColumns: LayoutColumns }) {
  try {
    const updated = await api.updateNode({
      id: payload.nodeId,
      layoutColumns: payload.layoutColumns,
    });
    nodes.value = nodes.value.map((n) =>
      n.id === updated.id
        ? { ...n, layoutColumns: updated.layoutColumns, updatedAt: updated.updatedAt }
        : n
    );
    notify(
      `已将章节「${updated.title}」设为${updated.layoutColumns === 2 ? '两栏' : '单栏'}排版`,
      'success'
    );
  } catch (err) {
    notify(`更新章节分栏失败：${formatError(err)}`, 'error');
  }
}

async function handleMoveNode(payload: { id: number; newParentId: number | null; newPlatformId?: number | null; newSortOrder: number }) {
  try {
    await api.moveNode(payload);
    const [platformList, nodeList] = await Promise.all([
      api.listPlatforms(),
      api.listNodes(activeLang.value),
    ]);
    platforms.value = platformList;
    nodes.value = nodeList;
  } catch (err) {
    notify(`移动节点失败：${formatError(err)}`, 'error');
  }
}

async function handleDuplicateNode(id: number, includeChildren: boolean) {
  try {
    await api.duplicateNode(id, includeChildren);
    await refreshGlobalState();
    notify('已复制章节节点', 'success');
  } catch (err) {
    notify(`复制节点失败：${formatError(err)}`, 'error');
  }
}

async function handleDeleteNode(id: number) {
  const target = nodes.value.find((n) => n.id === id);
  if (!target) return;
  const descendantCount = countDescendants(id);
  const extra = descendantCount > 0 ? `及其下全部 ${descendantCount} 个子章节` : '';
  const confirmed = await askConfirm({
    title: '删除章节',
    message: `确定要删除章节「${target.title}」${extra}吗？\n删除后将一并清除关联的说明书片段与变量绑定，此操作不可撤销。`,
    confirmText: '确认删除',
    danger: true,
  });
  if (!confirmed) return;

  try {
    if (workspaceId && !(await project.flush())) return;
    await api.deleteNode(id);
    if (selectedNodeId.value === id) selectedNodeId.value = null;
    await refreshGlobalState();
    notify('节点已删除', 'info');
  } catch (err) {
    notify(`删除节点失败：${formatError(err)}`, 'error');
  }
}

async function handleRenameTag(oldTag: string, newTag: string) {
  try {
    await api.renameNodeTag(oldTag, newTag);
    nodes.value = await api.listNodes(activeLang.value);
    notify(`标签「${oldTag}」已重命名为「${newTag}」`, 'success');
  } catch (err) {
    notify(`重命名标签失败：${formatError(err)}`, 'error');
  }
}

async function handleDeleteTag(tag: string) {
  const confirmed = await askConfirm({
    title: '删除自定义标签',
    message: `确定从所有章节中移除标签「${tag}」吗？章节本身及其内容不会被删除。`,
    confirmText: '确认移除',
    danger: true,
  });
  if (!confirmed) return;

  try {
    await api.deleteNodeTag(tag);
    nodes.value = await api.listNodes(activeLang.value);
    notify(`已移除标签「${tag}」`, 'info');
  } catch (err) {
    notify(`移除标签失败：${formatError(err)}`, 'error');
  }
}

// ==================== Fragment & Clipboard Actions ====================

async function handleCaptureClipboard() {
  if (selectedNodeId.value === null) return;
  const targetNodeId = selectedNodeId.value;
  const seq = ++fragmentLoadSeq;
  loading.value = true;
  try {
    const res = await api.captureFragmentFromClipboard(targetNodeId, activeLang.value);
    await refreshGlobalState();
    if (seq === fragmentLoadSeq && selectedNodeId.value === targetNodeId) {
      currentFragment.value = res.fragment;
      await Promise.all([refreshHighlights(seq), refreshRenderPreview(seq)]);
    }
    if (res.staleBindingsCount > 0) {
      notify(
        `已入库（RTF ${(res.fragment.rtfBytesLen / 1024).toFixed(1)} KB），有 ${res.staleBindingsCount} 个原有锚点需重新确认`,
        'info'
      );
    } else {
      notify(
        `已原格式入库！RTF ${(res.fragment.rtfBytesLen / 1024).toFixed(1)} KB（${res.fragment.segments.length} 个独立段）`,
        'success'
      );
    }
  } catch (err) {
    notify(`从剪贴板入库失败：${formatError(err)}`, 'error');
  } finally {
    if (seq === fragmentLoadSeq) {
      loading.value = false;
    }
  }
}

async function handleCopyRaw() {
  if (selectedNodeId.value === null) return;
  copying.value = true;
  try {
    const res = await api.copyRawFragmentToClipboard(selectedNodeId.value, activeLang.value);
    notify(`已复制原稿 RTF (${(res.rtfBytesLen / 1024).toFixed(1)} KB)，回 WPS 按 Ctrl+V 即可`, 'success');
  } catch (err) {
    notify(`复制原稿失败：${formatError(err)}`, 'error');
  } finally {
    copying.value = false;
  }
}

async function handleDeleteFragment() {
  if (selectedNodeId.value === null) return;
  const confirmed = await askConfirm({
    title: `清空「${activeLangName.value}」说明书片段`,
    message: `确定清空此节点在「${activeLangName.value}」下的说明书片段及其全部变量绑定吗？其他语种不受影响，此操作不可撤销。`,
    confirmText: '确认清空',
    danger: true,
  });
  if (!confirmed) return;
  try {
    await api.deleteFragment(selectedNodeId.value, activeLang.value);
    currentFragment.value = null;
    highlights.value = [];
    renderPreview.value = null;
    await refreshGlobalState();
    notify('片段已清空', 'info');
  } catch (err) {
    notify(`清空失败：${formatError(err)}`, 'error');
  }
}

// ==================== Binding & Variable Actions ====================

async function handleCreateBinding(payload: {
  variableId: number | null;
  newVarKey: string;
  newVarLabel: string;
  newVarDefault: string;
  newVarCategory: string;
  newVarDescription: string;
  mode: BindingMode;
  sourceText: string;
  scope: BindingScope;
  segmentId: number;
  charStart: number;
  charEnd: number;
}) {
  if (!currentFragment.value) return;
  try {
    let varId = payload.variableId;
    if (varId === null) {
      const created = await api.upsertVariable({
        key: payload.newVarKey,
        label: payload.newVarLabel,
        defaultValue: payload.newVarDefault,
        category: payload.newVarCategory,
        description: payload.newVarDescription,
      });
      varId = created.id;
    }

    const res = await api.createBinding({
      fragmentId: currentFragment.value.id,
      variableId: varId,
      mode: payload.mode,
      sourceText: payload.sourceText,
      scope: payload.scope,
      segmentId: payload.mode === 'exact_occurrence' ? payload.segmentId : null,
      charStart: payload.mode === 'exact_occurrence' ? payload.charStart : null,
      charEnd: payload.mode === 'exact_occurrence' ? payload.charEnd : null,
    });

    await refreshGlobalState();
    await loadSelectedFragment();
    activeBindingId.value = res.binding.id;
    const scopeHint =
      res.binding.mode === 'global_text'
        ? `当前片段命中 ${res.matchCount} 处，全文影响 ${res.globalAffectedFragments} 章 ${res.globalAffectedOccurrences} 处`
        : `命中 ${res.matchCount} 处`;
    notify(
      `已绑定变量「${res.binding.variableLabel}」（${scopeHint}）${res.warnings.length ? ' · ' + res.warnings[0] : ''}`,
      'success'
    );
  } catch (err) {
    notify(`绑定变量失败：${formatError(err)}`, 'error');
  }
}

function handleStartReanchorBinding(payload: {
  bindingId: number;
  variableId?: number;
  scope?: BindingScope;
}) {
  pendingReanchorMeta.value = payload;
  rebindTargetBindingId.value = payload.bindingId;
  notify('请在中间「标变量视图」中用鼠标划选新的目标文字以完成定位', 'info');
}

function handleCancelRebind() {
  rebindTargetBindingId.value = null;
  pendingReanchorMeta.value = null;
}

async function handleCompleteRebind(payload: {
  bindingId: number;
  segmentId: number;
  charStart: number;
  charEnd: number;
}) {
  if (!currentFragment.value) return;
  const meta =
    pendingReanchorMeta.value?.bindingId === payload.bindingId
      ? pendingReanchorMeta.value
      : null;
  try {
    if (meta) {
      const targetSeg = currentFragment.value.segments.find(
        (s) => s.segmentId === payload.segmentId
      );
      const nextScope: BindingScope =
        targetSeg?.kind === 'shape_text' ? 'shape_only' : 'all';
      await api.updateBinding({
        bindingId: payload.bindingId,
        variableId: meta.variableId ?? null,
        mode: 'exact_occurrence',
        scope: nextScope,
        fragmentId: currentFragment.value.id,
        segmentId: payload.segmentId,
        charStart: payload.charStart,
        charEnd: payload.charEnd,
      });
    } else {
      await api.rebindStaleBinding(
        payload.bindingId,
        payload.segmentId,
        payload.charStart,
        payload.charEnd
      );
    }
    rebindTargetBindingId.value = null;
    pendingReanchorMeta.value = null;
    await refreshGlobalState();
    await loadSelectedFragment();
    notify('已重新锁定精准锚点', 'success');
  } catch (err) {
    notify(`重绑失败：${formatError(err)}`, 'error');
  }
}

async function handleSaveBindingEdit(payload: {
  bindingId: number;
  variableUpdate: UpsertVariableInput | null;
  bindingUpdate: UpdateBindingInput | null;
  done?: (ok: boolean) => void;
}) {
  try {
    if (payload.variableUpdate) {
      await api.upsertVariable(payload.variableUpdate);
    }
    let updatedRes = null;
    if (payload.bindingUpdate) {
      updatedRes = await api.updateBinding(payload.bindingUpdate);
    }
    await refreshGlobalState();
    await loadSelectedFragment();
    if (updatedRes && updatedRes.binding.mode === 'global_text') {
      notify(
        `已更新全文变量「${updatedRes.binding.variableLabel}」（全文影响 ${updatedRes.globalAffectedFragments} 章 ${updatedRes.globalAffectedOccurrences} 处）`,
        'success'
      );
    } else {
      notify('变量与绑定修改已保存', 'success');
    }
    payload.done?.(true);
  } catch (err) {
    payload.done?.(false);
    notify(`保存修改失败：${formatError(err)}`, 'error');
  }
}

async function handleToggleFragmentDecoupled(decoupled: boolean) {
  if (selectedNodeId.value === null) return;
  try {
    const updated = await api.setFragmentGlobalDecoupled(
      selectedNodeId.value,
      decoupled,
      activeLang.value
    );
    currentFragment.value = updated;
    await Promise.all([refreshGlobalState(), refreshHighlights(), refreshRenderPreview()]);
    notify(
      decoupled
        ? '当前片段已解耦全文变量（仅保留精准锚点）'
        : '当前片段已恢复全文变量联动',
      'success'
    );
  } catch (err) {
    notify(`切换解耦状态失败：${formatError(err)}`, 'error');
  }
}

async function handleToggleBindingExcluded(payload: { bindingId: number; excluded: boolean }) {
  if (!currentFragment.value) return;
  try {
    await api.setFragmentBindingExcluded(
      currentFragment.value.id,
      payload.bindingId,
      payload.excluded
    );
    await refreshGlobalState();
    await loadSelectedFragment();
    notify(
      payload.excluded
        ? '已在本片段单独解耦该全文变量'
        : '已恢复该全文变量在本片段的联动',
      'success'
    );
  } catch (err) {
    notify(`切换单条解耦状态失败：${formatError(err)}`, 'error');
  }
}

async function handleDeleteBinding(binding: VariableBindingDto) {
  if (binding.mode === 'global_text') {
    const confirmed = await askConfirm({
      title: '删除全文变量规则',
      message: `确定删除全文内变量规则「${binding.variableLabel}」（原文："${binding.sourceText}"）吗？\n当前影响全库 ${binding.globalAffectedFragments} 个章节共 ${binding.globalAffectedOccurrences} 处。\n如果只想让当前片段不受此规则影响，请取消后点击卡片上的「本片段解耦」图标。`,
      confirmText: '确认全库删除',
      danger: true,
    });
    if (!confirmed) return;
  }
  try {
    await api.deleteBinding(binding.id);
    await refreshGlobalState();
    await loadSelectedFragment();
    notify(
      binding.mode === 'global_text' ? '已删除全文变量规则' : '已解除变量绑定',
      'info'
    );
  } catch (err) {
    notify(`解绑失败：${formatError(err)}`, 'error');
  }
}

function handleLocateBinding(binding: VariableBindingDto) {
  activeBindingId.value = binding.id;
  const hit = highlights.value.find((h) => h.bindingId === binding.id);
  if (hit && workspaceRef.value) {
    workspaceRef.value.scrollToSegment(hit.segmentId);
  } else {
    notify('当前片段中未找到该绑定的有效匹配位置', 'info');
  }
}

let previewTimer: ReturnType<typeof setTimeout> | null = null;
function handleUpdateOverride(variableId: number, value: string) {
  overrides[String(variableId)] = value;
  if (previewTimer) clearTimeout(previewTimer);
  previewTimer = setTimeout(() => {
    refreshRenderPreview();
  }, 160);
}

async function handleSaveOverrideToPreset(variableId: number, value: string) {
  if (activePresetId.value === null) return;
  const preset = presets.value.find((p) => p.id === activePresetId.value);
  if (!preset) return;
  try {
    const nextValues = { ...preset.values, [String(variableId)]: value };
    await api.setPresetValues(activePresetId.value, nextValues);
    delete overrides[String(variableId)];
    await refreshGlobalState();
    await refreshRenderPreview();
    notify(`已保存到机型方案「${preset.name}」`, 'success');
  } catch (err) {
    notify(`保存失败：${formatError(err)}`, 'error');
  }
}

async function handleSaveOverrideToDefault(variableId: number, value: string) {
  const variable = variables.value.find((v) => v.id === variableId);
  if (!variable) return;
  try {
    await api.upsertVariable({
      id: variable.id,
      key: variable.key,
      label: variable.label,
      defaultValue: value,
      category: variable.category,
      description: variable.description,
    });
    delete overrides[String(variableId)];
    await refreshGlobalState();
    await loadSelectedFragment();
    notify(`已更新「${variable.label}」的默认基础值`, 'success');
  } catch (err) {
    notify(`保存默认值失败：${formatError(err)}`, 'error');
  }
}

async function handleUpdateVariableDescription(payload: {
  variableId: number;
  description: string;
  done?: (ok: boolean) => void;
}) {
  try {
    const updated = await api.updateVariableDescription(payload.variableId, payload.description);
    variables.value = variables.value.map((v) => (v.id === updated.id ? updated : v));
    if (currentFragment.value) {
      currentFragment.value = {
        ...currentFragment.value,
        bindings: currentFragment.value.bindings.map((b) =>
          b.variableId === updated.id
            ? { ...b, variableDescription: updated.description }
            : b
        ),
      };
    }
    payload.done?.(true);
  } catch (err) {
    payload.done?.(false);
    notify(`保存变量备注失败：${formatError(err)}`, 'error');
  }
}

function handleParallelImagesChanged(payload: { nodeId: number; count: number }) {
  nodes.value = nodes.value.map((n) =>
    n.id === payload.nodeId ? { ...n, parallelImageCount: payload.count } : n
  );
}

async function handleCopyRendered(allowUnresolved: boolean) {
  if (selectedNodeId.value === null) return;
  copying.value = true;
  try {
    const res = await api.copyRenderedFragmentToClipboard(
      selectedNodeId.value,
      activePresetId.value,
      getOverridesPayload(),
      allowUnresolved,
      activeLang.value
    );
    const shapeInfo = res.shapeReplacedCount > 0 ? `（含 ${res.shapeReplacedCount} 处组合图标注）` : '';
    notify(
      `已复制替换后成品 RTF！共替换 ${res.replacedCount} 处${shapeInfo}，直接回 WPS 按 Ctrl+V`,
      'success'
    );
  } catch (err) {
    notify(`复制成品失败：${formatError(err)}`, 'error');
  } finally {
    copying.value = false;
  }
}

async function handleExportWord() {
  if (selectedNodeId.value === null || !currentFragment.value) return;
  if ((renderPreview.value?.conflicts.length ?? 0) > 0) {
    notify('当前片段存在变量区域重叠冲突，请先处理冲突后再导出', 'error');
    return;
  }

  let allowUnresolved = false;
  const unresolvedCount = renderPreview.value?.unresolvedBindings.length ?? 0;
  if (unresolvedCount > 0) {
    const confirmed = await askConfirm({
      title: '存在未匹配或失效的变量绑定',
      message: `当前片段有 ${unresolvedCount} 个绑定未匹配或已失效，是否忽略失效项并继续导出为 Word 文档？`,
      confirmText: '忽略并继续导出',
      danger: false,
    });
    if (!confirmed) return;
    allowUnresolved = true;
  }

  const nodeTitle = selectedNode.value?.title?.trim() || '说明书成品';
  const defaultBaseName =
    activePresetId.value !== null ? `${nodeTitle}-${activePresetName.value}` : nodeTitle;

  const layoutError = validateWordPageLayout(wordPageLayout.value);
  if (layoutError) {
    notify(`页面格式设置无效：${layoutError}`, 'error');
    return;
  }

  try {
    const targetPath = await api.pickWordSavePath(defaultBaseName);
    if (!targetPath) return;

    exporting.value = true;
    const res = await api.exportRenderedFragmentToWord(
      selectedNodeId.value,
      activePresetId.value,
      getOverridesPayload(),
      targetPath,
      allowUnresolved,
      activeLang.value,
      sanitizeWordPageLayout(wordPageLayout.value)
    );
    const fileName = res.path.split(/[\\/]/).pop() || res.path;
    const shapeInfo = res.shapeReplacedCount > 0 ? `，含 ${res.shapeReplacedCount} 处组合图标注` : '';
    const formatLabel = res.format === 'rtf' ? 'RTF 文档' : 'Word 文档';
    notify(
      `已导出 ${formatLabel}「${fileName}」（${formatBytes(res.bytesLen)}，共替换 ${res.replacedCount} 处${shapeInfo}）`,
      'success'
    );
  } catch (err) {
    notify(`导出 Word 失败：${formatError(err)}`, 'error');
  } finally {
    exporting.value = false;
  }
}

async function handleQuickOpenWord() {
  if (selectedNodeId.value === null || !currentFragment.value) return;
  if ((renderPreview.value?.conflicts.length ?? 0) > 0) {
    notify('当前片段存在变量区域重叠冲突，请先处理冲突后再打开', 'error');
    return;
  }

  let allowUnresolved = false;
  const unresolvedCount = renderPreview.value?.unresolvedBindings.length ?? 0;
  if (unresolvedCount > 0) {
    const confirmed = await askConfirm({
      title: '存在未匹配或失效的变量绑定',
      message: `当前片段有 ${unresolvedCount} 个绑定未匹配或已失效，是否忽略失效项并快速在 Word 中打开预览？`,
      confirmText: '忽略并快速打开',
      danger: false,
    });
    if (!confirmed) return;
    allowUnresolved = true;
  }

  const layoutError = validateWordPageLayout(wordPageLayout.value);
  if (layoutError) {
    notify(`页面格式设置无效：${layoutError}`, 'error');
    return;
  }

  const targetNodeId = selectedNodeId.value;
  const nodeTitle = selectedNode.value?.title?.trim() || '当前章节';
  try {
    quickOpening.value = true;
    const res = await api.quickOpenFragmentInWord(
      targetNodeId,
      activePresetId.value,
      getOverridesPayload(),
      allowUnresolved,
      activeLang.value,
      sanitizeWordPageLayout(wordPageLayout.value)
    );
    const cleanupNotes: string[] = [];
    if (res.cleanedTempCount > 0) {
      cleanupNotes.push(`已清理 ${res.cleanedTempCount} 个已关闭临时文件`);
    }
    if (res.keptOpenTempCount > 0) {
      cleanupNotes.push(`${res.keptOpenTempCount} 个旧临时文件仍在打开或刚启动，暂保留`);
    }
    if (res.warnings.length > 0) {
      cleanupNotes.push(res.warnings[0]);
    }
    const formatLabel = res.format === 'rtf' ? 'RTF 临时文件' : 'Word';
    const suffix = cleanupNotes.length > 0 ? `（${cleanupNotes.join('；')}）` : '';
    notify(`已用 ${formatLabel} 快速打开「${nodeTitle}」${suffix}`, 'success');
  } catch (err) {
    notify(`快速打开 Word 失败：${formatError(err)}`, 'error');
  } finally {
    quickOpening.value = false;
  }
}

// ==================== Ordered Copy Queue ====================

function buildCopyQueueItem(node: NodeSummary): CopyQueueItem {
  const showPlatform = platforms.value.length > 1;
  const platform = showPlatform ? platforms.value.find((p) => p.id === node.platformId) : null;
  return {
    nodeId: node.id,
    title: node.title,
    conditionNote: node.conditionNote,
    platformId: platform?.id,
    platformName: platform ? (platform.code || platform.name) : undefined,
    platformColor: platform?.color,
    copied: false,
    lastCopiedAt: null,
  };
}

function handleEnqueueNodes(nodeIds: number[]) {
  const existingSet = new Set(copyQueue.value.map((i) => i.nodeId));
  let added = 0;
  for (const id of nodeIds) {
    if (existingSet.has(id)) continue;
    const node = nodes.value.find((n) => n.id === id);
    if (node && node.hasFragment) {
      copyQueue.value.push(buildCopyQueueItem(node));
      added++;
    }
  }
  if (added > 0) {
    queueOpen.value = true;
    notify(`已添加 ${added} 个章节到按序复制队列`, 'success');
  }
}

function handleEnqueueCurrent() {
  if (selectedNodeId.value !== null) {
    handleEnqueueNodes([selectedNodeId.value]);
  }
}

function handleReplaceCopyQueueFromAssembly(nodeIds: number[]) {
  const nextQueue: CopyQueueItem[] = [];
  const seen = new Set<number>();
  for (const id of nodeIds) {
    if (seen.has(id)) continue;
    seen.add(id);
    const node = nodes.value.find((n) => n.id === id);
    if (node && node.hasFragment) {
      nextQueue.push(buildCopyQueueItem(node));
    }
  }
  copyQueue.value = nextQueue;
  queueIndex.value = 0;
  if (nextQueue.length > 0) {
    queueOpen.value = true;
    notify(`已将组装清单的 ${nextQueue.length} 个章节导入按序复制队列`, 'success');
  }
}

function handleJumpToEditor(nodeId: number) {
  selectedNodeId.value = nodeId;
  activeView.value = 'editor';
}

async function copyQueueCurrent(advance: boolean) {
  const item = copyQueue.value[queueIndex.value];
  if (!item) return;
  copying.value = true;
  try {
    const res = await api.copyRenderedFragmentToClipboard(
      item.nodeId,
      activePresetId.value,
      getOverridesPayload(),
      false,
      activeLang.value
    );
    item.copied = true;
    item.lastCopiedAt = new Date().toLocaleTimeString();
    notify(
      `[${queueIndex.value + 1}/${copyQueue.value.length}] 已复制「${item.title}」（替换 ${res.replacedCount} 处），请回 WPS 按 Ctrl+V`,
      'success'
    );
    if (advance && queueIndex.value < copyQueue.value.length - 1) {
      queueIndex.value++;
      selectedNodeId.value = copyQueue.value[queueIndex.value].nodeId;
    }
  } catch (err) {
    notify(`复制队列第 ${queueIndex.value + 1} 项失败：${formatError(err)}`, 'error');
  } finally {
    copying.value = false;
  }
}

// ==================== Preset & Variable Modal Handlers ====================

async function handleCreatePreset(name: string, description: string, cloneFromId: number | null) {
  try {
    const created = await api.createPreset(name, description, cloneFromId);
    await refreshGlobalState();
    activePresetId.value = created.id;
    notify(`已创建机型方案「${created.name}」`, 'success');
  } catch (err) {
    notify(`创建机型失败：${formatError(err)}`, 'error');
  }
}

async function handleUpdatePreset(id: number, name: string, description: string) {
  try {
    await api.updatePreset(id, name, description);
    await refreshGlobalState();
    notify('机型方案已更新', 'success');
  } catch (err) {
    notify(`更新失败：${formatError(err)}`, 'error');
  }
}

async function handleSavePresetValues(presetId: number, values: Record<string, string>) {
  try {
    await api.setPresetValues(presetId, values);
    clearOverrides();
    await refreshGlobalState();
    await refreshRenderPreview();
    notify('机型参数已保存', 'success');
  } catch (err) {
    notify(`保存机型参数失败：${formatError(err)}`, 'error');
  }
}

async function handleDeletePreset(id: number) {
  const preset = presets.value.find((p) => p.id === id);
  const confirmed = await askConfirm({
    title: '删除机型方案',
    message: `确定删除机型方案${preset ? `「${preset.name}」` : ''}吗？此操作不可撤销。`,
    confirmText: '确认删除',
    danger: true,
  });
  if (!confirmed) return;
  try {
    await api.deletePreset(id);
    await refreshGlobalState();
    notify('机型方案已删除', 'info');
  } catch (err) {
    notify(`删除失败：${formatError(err)}`, 'error');
  }
}

async function handleUpsertVariable(input: UpsertVariableInput) {
  try {
    await api.upsertVariable(input);
    await refreshGlobalState();
    await loadSelectedFragment();
    notify('变量定义已保存', 'success');
  } catch (err) {
    notify(`保存变量失败：${formatError(err)}`, 'error');
  }
}

async function handleDeleteVariable(id: number) {
  const variable = variables.value.find((v) => v.id === id);
  const confirmed = await askConfirm({
    title: '删除变量定义',
    message: `确定删除变量${variable ? `「${variable.label}」` : ''}及其在所有片段中的绑定吗？此操作不可撤销。`,
    confirmText: '确认删除',
    danger: true,
  });
  if (!confirmed) return;
  try {
    if (workspaceId && !(await project.flush())) return;
    await api.deleteVariable(id);
    delete overrides[String(id)];
    await refreshGlobalState();
    await loadSelectedFragment();
    notify('变量已删除', 'info');
  } catch (err) {
    notify(`删除变量失败：${formatError(err)}`, 'error');
  }
}

// ==================== Backup / Restore ====================

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

async function openBackupModal() {
  backupModalOpen.value = true;
  try {
    appInfo.value = await api.getAppInfo();
  } catch {
    // Keep existing appInfo if refresh fails
  }
}

async function handleCompactDatabase() {
  try {
    loading.value = true;
    const res = await api.compactDatabase();
    appInfo.value = await api.getAppInfo();
    if (res.reclaimedBytesLen > 0) {
      notify(
        `数据库整理完成：${formatBytes(res.beforeBytesLen)} → ${formatBytes(res.afterBytesLen)}（已释放 ${formatBytes(res.reclaimedBytesLen)}）`,
        'success'
      );
    } else {
      notify(`数据库已是最紧凑状态（当前 ${formatBytes(res.afterBytesLen)}）`, 'info');
    }
  } catch (err) {
    notify(`整理压缩数据库失败：${formatError(err)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function handleExportZip() {
  try {
    const path = await api.pickBackupSavePath();
    if (!path) return;
    loading.value = true;
    const res = await api.exportBackupZip(path);
    notify(`备份导出成功！大小 ${(res.bytesLen / 1024).toFixed(1)} KB`, 'success');
  } catch (err) {
    notify(`导出备份失败：${formatError(err)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function handleImportZip() {
  try {
    const path = await api.pickBackupOpenPath();
    if (!path) return;
    const confirmed = await askConfirm({
      title: '确认导入备份',
      message: '导入将覆盖当前模板库数据（系统会自动保留原 .bak 备份），确认继续吗？',
      confirmText: '确认导入',
      danger: true,
    });
    if (!confirmed) return;
    loading.value = true;
    await api.importBackupZip(path);
    clearOverrides();
    copyQueue.value = [];
    selectedNodeId.value = null;
    await refreshGlobalState();
    treeRef.value?.expandAll();
    workspaceRef.value?.clearImageCaches();
    backupModalOpen.value = false;
    notify('备份已成功导入并校验通过！', 'success');
  } catch (err) {
    notify(`导入备份失败：${formatError(err)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function flushEdits() {
  if (packaging.value || assemblyRef.value?.exportingPreassembly || libraryRef.value?.importing) {
    notify('正在处理预组包，请稍候再关闭。', 'info');
    return false;
  }
  if (workspaceId) return project.flush();
  return await assemblyRef.value?.flushDraft() ?? true;
}
defineExpose({ flushEdits });

async function switchView(view: 'editor' | 'library' | 'assembly') {
  if (await flushEdits()) activeView.value = view;
}

const captureStagedCount = computed(() => continuousCaptureState.value?.items.length ?? 0);
const isCaptureRunning = computed(() => continuousCaptureState.value?.status === 'capturing');

async function refreshContinuousCaptureState() {
  try {
    continuousCaptureState.value = await continuousCaptureApi.getState(api.target);
  } catch {
    // Non-fatal on startup or browser preview
  }
}

async function openCaptureWorkbench() {
  await refreshContinuousCaptureState();
  captureWorkbenchOpen.value = true;
}

async function handleTocImported(result: BatchCreateNodesResult) {
  await refreshGlobalState();
  if (workspaceId) {
    await project.load();
  }
  treeRef.value?.expandAll();
  if (result.createdNodeIds.length > 0) {
    selectedNodeId.value = result.createdNodeIds[0];
  }
  notify(`已从目录生成 ${result.createdCount} 个章节`, 'success');
  for (const w of result.warnings.slice(0, 3)) {
    notify(w, 'info');
  }
}

async function handleCaptureCommitted(result: CommitCaptureResult) {
  continuousCaptureState.value = result.state;
  const committedLang = result.lang || activeLang.value;
  const langChanged = committedLang !== activeLang.value;
  if (langChanged) {
    activeLang.value = committedLang;
    try {
      window.localStorage.setItem(ACTIVE_LANG_STORAGE_KEY, committedLang);
    } catch {
      // Ignore storage errors
    }
  }
  nodes.value = result.nodes;
  workspaceRef.value?.clearImageCaches();
  await refreshGlobalState();
  if (workspaceId) {
    await project.load();
  }
  if (result.createdNodeIds.length > 0) {
    treeRef.value?.expandAll();
  }
  const focusNodeId = result.updatedNodeIds[0] ?? result.createdNodeIds[0] ?? null;
  if (focusNodeId !== null) {
    if (selectedNodeId.value !== focusNodeId) {
      selectedNodeId.value = focusNodeId;
    } else {
      await loadSelectedFragment();
    }
  } else if (langChanged) {
    await loadSelectedFragment();
  }
  const committedLangName =
    languages.value.find((l) => l.code === committedLang)?.name ?? committedLang;
  const parts: string[] = [];
  if (result.updatedNodeIds.length > 0) {
    parts.push(`写入 ${result.updatedNodeIds.length} 个已有章节（${committedLangName}）`);
  }
  if (result.createdNodeIds.length > 0) {
    parts.push(`新建 ${result.createdNodeIds.length} 个章节（${committedLangName}）`);
  }
  if (result.attachedImageCount > 0) parts.push(`挂载 ${result.attachedImageCount} 张并行图`);
  if (result.skippedCount > 0) parts.push(`跳过 ${result.skippedCount} 项`);
  const summaryText = parts.length > 0 ? `批量入库完成：${parts.join('，')}` : '未写入新内容';
  notify(summaryText, 'success');
  for (const w of result.warnings.slice(0, 3)) {
    notify(w, 'info');
  }
  if (result.state.items.length === 0) {
    captureWorkbenchOpen.value = false;
  }
}

watch(
  () => props.suspended,
  (suspended) => {
    if (!suspended) {
      void refreshContinuousCaptureState();
    }
  }
);

onMounted(async () => {
  try {
    unlistenCaptureUpdated = await continuousCaptureApi.onUpdated((next) => {
      continuousCaptureState.value = next;
    });
    unlistenCaptureOpenWorkbench = await continuousCaptureApi.onOpenWorkbench((next) => {
      continuousCaptureState.value = next;
      if (!props.suspended) {
        captureWorkbenchOpen.value = true;
      }
    });
  } catch {
    // Ignore outside Tauri runtime
  }

  try {
    await refreshGlobalState();
    await refreshContinuousCaptureState();
    if (workspaceId) await project.load();
    treeRef.value?.expandAll();
    if (nodes.value.length > 0 && selectedNodeId.value === null) {
      selectedNodeId.value = nodes.value[0].id;
    }
  } catch (err) {
    notify(`初始化失败：${formatError(err)}`, 'error');
  }
});

onBeforeUnmount(() => {
  if (previewTimer) clearTimeout(previewTimer);
  unlistenCaptureUpdated?.();
  unlistenCaptureUpdated = null;
  unlistenCaptureOpenWorkbench?.();
  unlistenCaptureOpenWorkbench = null;
});
</script>

<template>
  <div class="flex h-screen w-screen flex-col overflow-hidden bg-slate-50">
    <!-- Top Header Bar -->
    <AppHeaderBar
      :workspace-id="workspaceId"
      :project-title="projectState?.summary.title"
      :has-project-state="Boolean(projectState)"
      :save-error="saveError"
      :saving="saving"
      :packaging="packaging"
      :exporting="exporting"
      :word-count="wordIds.length"
      :active-view="activeView"
      :is-capture-running="isCaptureRunning"
      :capture-staged-count="captureStagedCount"
      :languages="languages"
      :active-lang="activeLang"
      :active-preset-name="activePresetName"
      :copy-queue-count="copyQueue.length"
      @leave-project="leaveProject"
      @retry-save="project.flush"
      @export-package="project.exportPackage"
      @export-project-word="exportProjectWord"
      @switch-view="switchView"
      @open-capture="openCaptureWorkbench"
      @select-lang="handleSelectLang"
      @open-language-modal="languageModalOpen = true"
      @open-preset-modal="presetModalOpen = true"
      @toggle-queue="queueOpen = !queueOpen"
      @open-backup-modal="openBackupModal"
    />

    <PreassemblyLibrary
      v-if="activeView === 'library' && !props.suspended"
      ref="libraryRef"
      @open="emit('open-workspace', $event)"
      @create="startPreassembly"
      @error="notify($event, 'error')"
    />
    <div v-show="activeView === 'editor' && (!workspaceId || projectState)" ref="workstationRef" class="flex min-h-0 flex-1 overflow-hidden">
      <PreassemblyTaskTree
        v-if="projectState"
        ref="taskTreeRef"
        :style="{ width: `${panelWidths.left}px` }"
        :nodes="nodes"
        :selected-node-id="selectedNodeId"
        :notes="projectState.notes"
        :node-tasks="projectState.nodeTasks"
        :languages="languages"
        :active-lang="activeLang"
        @select-node="selectedNodeId = $event"
        @toggle-node-done="project.setTask"
        @toggle-node-included="project.setTask"
        @create-node="handleCreateNode"
        @update-node="handleUpdateNode"
        @move-node="handleMoveNode"
        @delete-node="handleDeleteNode($event.id)"
        @add-gap-note="project.saveNote({ ...$event, kind: 'gap' })"
        @update-gap-note="project.editGap"
        @delete-gap-note="project.deleteNote"
        @create-node-from-gap="project.insertChapter"
        @open-toc-import="openTocImportModal(null)"
      />
      <ChapterTree
        v-else-if="!workspaceId"
        ref="treeRef"
        :style="{ width: `${panelWidths.left}px` }"
        :nodes="nodes"
        :platforms="platforms"
        :active-platform-id="activePlatformId"
        :selected-node-id="selectedNodeId"
        :languages="languages"
        :active-lang="activeLang"
        @select="selectedNodeId = $event"
        @select-platform="activePlatformId = $event"
        @open-platform-manager="openPlatformManager"
        @create-node="handleCreateNode"
        @update-node="handleUpdateNode"
        @move-node="handleMoveNode"
        @duplicate-node="handleDuplicateNode"
        @delete-node="handleDeleteNode"
        @enqueue-nodes="handleEnqueueNodes"
        @rename-tag="handleRenameTag"
        @delete-tag="handleDeleteTag"
        @modal-open-change="treeModalOpen = $event"
        @open-toc-import="openTocImportModal"
      />

      <!-- Left / Center Resizable Splitter -->
      <PaneSplitter
        side="left"
        :resizing-side="resizingSide"
        label="调整左侧章节目录宽度"
        @pointerdown="startResize('left', $event)"
        @reset="resetPanelWidth('left')"
        @keydown="onSplitterKeyDown('left', $event)"
      />

      <div class="flex min-w-0 flex-1 flex-col">
        <PreassemblyNoteCards
          v-if="projectState"
          ref="noteCards"
          class="max-h-[35%] overflow-y-auto"
          :global-note="globalNote"
          :selected-node="selectedNode"
          :chapter-notes="chapterNotes"
          @save-note="project.saveNote"
          @delete-note="project.deleteNote"
        />
        <FragmentWorkspace
          v-if="!props.suspended"
          ref="workspaceRef"
          :node="selectedNode"
          :fragment="currentFragment"
          :variables="variables"
          :highlights="highlights"
          :active-binding-id="activeBindingId"
          :render-preview="renderPreview"
          :rebind-target-binding-id="rebindTargetBindingId"
          :loading="loading"
          :editor-active="activeView === 'editor' && !presetModalOpen && !backupModalOpen && !confirmState.open && !queueOpen && !treeModalOpen && !tocImportModalOpen && !languageModalOpen && !platformModalOpen"
          :languages="languages"
          :platforms="platforms"
          :active-lang="activeLang"
          :reference-fragment="referenceFragment"
          @capture-clipboard="handleCaptureClipboard"
          @copy-raw="handleCopyRaw"
          @delete-fragment="handleDeleteFragment"
          @select-lang="handleSelectLang"
          @manage-languages="languageModalOpen = true"
          @copy-from-default-lang="handleCopyFromDefaultLang"
          @create-binding="handleCreateBinding"
          @complete-rebind="handleCompleteRebind"
          @cancel-rebind="handleCancelRebind"
          @select-binding="activeBindingId = $event"
          @toggle-fragment-decoupled="handleToggleFragmentDecoupled"
          @manage-tags="workspaceId ? taskTreeRef?.openTagEditorForNode($event) : treeRef?.openTagEditor($event)"
          @update-node-columns="handleUpdateNodeColumns"
          @parallel-images-changed="handleParallelImagesChanged"
          @notify="notify($event.text, $event.kind)"
        />
      </div>
      <!-- Center / Right Resizable Splitter -->
      <PaneSplitter
        side="right"
        :resizing-side="resizingSide"
        label="调整右侧变量替换面板宽度"
        @pointerdown="startResize('right', $event)"
        @reset="resetPanelWidth('right')"
        @keydown="onSplitterKeyDown('right', $event)"
      />

      <VariablePanel
        :style="{ width: `${panelWidths.right}px` }"
        :fragment="currentFragment"
        :variables="variables"
        :presets="presets"
        :active-preset-id="activePresetId"
        :overrides="overrides"
        :active-binding-id="activeBindingId"
        :render-preview="renderPreview"
        :copying="copying"
        :exporting="exporting"
        :quick-opening="quickOpening"
        @change-preset="activePresetId = $event"
        @open-preset-manager="presetModalOpen = true"
        @update-override="handleUpdateOverride"
        @save-override-to-preset="handleSaveOverrideToPreset"
        @save-override-to-default="handleSaveOverrideToDefault"
        @update-variable-description="handleUpdateVariableDescription"
        @save-binding-edit="handleSaveBindingEdit"
        @start-reanchor-binding="handleStartReanchorBinding"
        @toggle-fragment-decoupled="handleToggleFragmentDecoupled"
        @toggle-binding-excluded="handleToggleBindingExcluded"
        @locate-binding="handleLocateBinding"
        @rebind-stale="pendingReanchorMeta = null; rebindTargetBindingId = $event"
        @delete-binding="handleDeleteBinding"
        @copy-rendered="handleCopyRendered"
        @export-word="handleExportWord"
        @quick-open-word="handleQuickOpenWord"
        @enqueue-current="handleEnqueueCurrent"
      />
    </div>

    <!-- Full-Width Manual Assembly Workstation -->
    <ManualAssemblyView
      v-if="activeView === 'assembly'"
      ref="assemblyRef"
      @restore-draft-settings="restoreDraftSettings"
      :nodes="nodes"
      :variables="variables"
      :presets="presets"
      :active-preset-id="activePresetId"
      :overrides="overrides"
      :languages="languages"
      :platforms="platforms"
      :active-lang="activeLang"
      @change-preset="activePresetId = $event"
      @change-lang="handleSelectLang"
      @open-preset-manager="presetModalOpen = true"
      @update-override="handleUpdateOverride"
      @save-override-to-preset="handleSaveOverrideToPreset"
      @update-variable-description="handleUpdateVariableDescription"
      @send-to-queue="handleReplaceCopyQueueFromAssembly"
      @jump-to-editor="handleJumpToEditor"
      @update-node-columns="handleUpdateNodeColumns"
      @notify="notify($event.text, $event.kind)"
    />

    <!-- Full-screen resize guard overlay (prevents sandboxed iframe from swallowing pointer events) -->
    <div
      v-if="resizingSide !== null"
      class="fixed inset-0 z-50 cursor-col-resize select-none"
    />

    <!-- Ordered Copy Queue Drawer -->
    <CopyQueueDrawer
      :open="queueOpen"
      :items="copyQueue"
      :current-index="queueIndex"
      :preset-name="activePresetName"
      :copying="copying"
      :active-lang-name="activeLangName"
      @close="queueOpen = false"
      @select-index="queueIndex = $event; if (copyQueue[$event]) selectedNodeId = copyQueue[$event].nodeId"
      @copy-current="copyQueueCurrent(false)"
      @copy-and-next="copyQueueCurrent(true)"
      @remove-item="copyQueue.splice($event, 1); if (queueIndex >= copyQueue.length) queueIndex = Math.max(0, copyQueue.length - 1)"
      @clear="copyQueue = []; queueIndex = 0"
    />

    <!-- Modals -->
    <PresetManagerModal
      :open="presetModalOpen"
      :presets="presets"
      :variables="variables"
      :active-preset-id="activePresetId"
      @close="presetModalOpen = false"
      @create-preset="handleCreatePreset"
      @update-preset="handleUpdatePreset"
      @save-preset-values="handleSavePresetValues"
      @delete-preset="handleDeletePreset"
      @upsert-variable="handleUpsertVariable"
      @delete-variable="handleDeleteVariable"
    />

    <BackupModal
      :open="backupModalOpen"
      :app-info="appInfo"
      :busy="loading"
      @close="backupModalOpen = false"
      @export-zip="handleExportZip"
      @import-zip="handleImportZip"
      @compact-db="handleCompactDatabase"
    />

    <ContinuousCaptureWorkbench
      :open="captureWorkbenchOpen"
      :target="api.target"
      :state="continuousCaptureState"
      :existing-nodes="nodes"
      :selected-node-id="selectedNodeId"
      :languages="languages"
      :platforms="platforms"
      :active-platform-id="activePlatformId"
      :active-lang="activeLang"
      @close="captureWorkbenchOpen = false"
      @state-changed="continuousCaptureState = $event"
      @committed="handleCaptureCommitted"
      @notify="notify($event.text, $event.kind)"
    />

    <LanguageManagerModal
      :open="languageModalOpen"
      :languages="languages"
      :active-lang="activeLang"
      @close="languageModalOpen = false"
      @upsert="handleUpsertLanguage"
      @delete="handleDeleteLanguage"
      @select="handleSelectLang($event); languageModalOpen = false"
    />

    <PlatformManagerModal
      :open="platformModalOpen"
      :platforms="platforms"
      :initial-edit-id="platformEditId"
      @close="platformModalOpen = false"
      @create="handleCreatePlatform"
      @update="handleUpdatePlatform"
      @reorder="handleReorderPlatforms"
      @delete="handleDeletePlatform"
    />

    <TocImportModal
      :open="tocImportModalOpen"
      :target="api.target"
      :existing-nodes="nodes"
      :selected-node-id="selectedNodeId"
      :platforms="platforms"
      :initial-platform-id="tocImportInitialPlatformId"
      @close="tocImportModalOpen = false"
      @imported="handleTocImported"
      @notify="notify($event.text, $event.kind)"
    />

    <ConfirmModal
      :open="confirmState.open"
      :title="confirmState.title"
      :message="confirmState.message"
      :confirm-text="confirmState.confirmText"
      :cancel-text="confirmState.cancelText"
      :danger="confirmState.danger"
      @confirm="resolveConfirm(true)"
      @cancel="resolveConfirm(false)"
    />

    <!-- Toast Stack -->
    <ToastStack :toasts="toasts" />
  </div>
</template>
