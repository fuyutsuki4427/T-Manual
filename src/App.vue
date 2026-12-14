<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import {
  Archive,
  BookOpen,
  CheckCircle2,
  ListOrdered,
  SlidersHorizontal,
  XCircle,
} from 'lucide-vue-next';
import { api, formatError } from './services/tauri';
import type {
  AppInfo,
  BindingMode,
  BindingScope,
  CopyQueueItem,
  CreateNodeInput,
  FragmentDetail,
  MatchHighlightDto,
  NodeSummary,
  PresetDto,
  RenderPreviewResult,
  UpdateNodeInput,
  UpsertVariableInput,
  VariableBindingDto,
  VariableDefDto,
} from './types/api';
import ChapterTree from './components/ChapterTree.vue';
import FragmentWorkspace from './components/FragmentWorkspace.vue';
import VariablePanel from './components/VariablePanel.vue';
import CopyQueueDrawer from './components/CopyQueueDrawer.vue';
import PresetManagerModal from './components/PresetManagerModal.vue';
import BackupModal from './components/BackupModal.vue';
import ConfirmModal from './components/ConfirmModal.vue';

const appInfo = ref<AppInfo | null>(null);
const nodes = ref<NodeSummary[]>([]);
const variables = ref<VariableDefDto[]>([]);
const presets = ref<PresetDto[]>([]);

const selectedNodeId = ref<number | null>(null);
const activePresetId = ref<number | null>(null);
const currentFragment = ref<FragmentDetail | null>(null);
const highlights = ref<MatchHighlightDto[]>([]);
const renderPreview = ref<RenderPreviewResult | null>(null);
const activeBindingId = ref<number | null>(null);
const rebindTargetBindingId = ref<number | null>(null);

const overrides = reactive<Record<string, string>>({});
const loading = ref(false);
const copying = ref(false);
const exporting = ref(false);

// Modals & Drawers
const presetModalOpen = ref(false);
const backupModalOpen = ref(false);
const queueOpen = ref(false);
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
interface ToastItem {
  id: number;
  kind: 'success' | 'error' | 'info';
  text: string;
}
const toasts = ref<ToastItem[]>([]);
let toastSeq = 0;

function notify(text: string, kind: 'success' | 'error' | 'info' = 'info') {
  const id = ++toastSeq;
  toasts.value.push({ id, kind, text });
  setTimeout(() => {
    toasts.value = toasts.value.filter((t) => t.id !== id);
  }, 4200);
}

const workspaceRef = ref<InstanceType<typeof FragmentWorkspace> | null>(null);
const treeRef = ref<InstanceType<typeof ChapterTree> | null>(null);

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
  const [info, nodeList, varList, presetList] = await Promise.all([
    api.getAppInfo(),
    api.listNodes(),
    api.listVariables(),
    api.listPresets(),
  ]);
  appInfo.value = info;
  nodes.value = nodeList;
  variables.value = varList;
  presets.value = presetList;

  if (activePresetId.value !== null && !presetList.some((p) => p.id === activePresetId.value)) {
    activePresetId.value = presetList[0]?.id ?? null;
  }
  if (selectedNodeId.value !== null && !nodeList.some((n) => n.id === selectedNodeId.value)) {
    selectedNodeId.value = nodeList[0]?.id ?? null;
  }
}

async function loadSelectedFragment() {
  activeBindingId.value = null;
  rebindTargetBindingId.value = null;
  if (selectedNodeId.value === null) {
    currentFragment.value = null;
    highlights.value = [];
    renderPreview.value = null;
    return;
  }
  loading.value = true;
  try {
    const frag = await api.getFragment(selectedNodeId.value);
    currentFragment.value = frag;
    if (frag) {
      await Promise.all([refreshHighlights(), refreshRenderPreview()]);
    } else {
      highlights.value = [];
      renderPreview.value = null;
    }
  } catch (err) {
    notify(`加载片段失败：${formatError(err)}`, 'error');
  } finally {
    loading.value = false;
  }
}

async function refreshHighlights() {
  if (selectedNodeId.value === null || !currentFragment.value) {
    highlights.value = [];
    return;
  }
  try {
    highlights.value = await api.locateVariableMatches(selectedNodeId.value, null, null);
  } catch {
    highlights.value = [];
  }
}

async function refreshRenderPreview() {
  if (selectedNodeId.value === null || !currentFragment.value) {
    renderPreview.value = null;
    return;
  }
  try {
    renderPreview.value = await api.previewRenderedFragment(
      selectedNodeId.value,
      activePresetId.value,
      getOverridesPayload()
    );
  } catch (err) {
    notify(`计算预览失败：${formatError(err)}`, 'error');
  }
}

watch(selectedNodeId, () => {
  loadSelectedFragment();
});

watch(activePresetId, () => {
  clearOverrides();
  refreshRenderPreview();
});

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

async function handleMoveNode(payload: { id: number; newParentId: number | null; newSortOrder: number }) {
  try {
    nodes.value = await api.moveNode(payload);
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
    nodes.value = await api.renameNodeTag(oldTag, newTag);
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
    nodes.value = await api.deleteNodeTag(tag);
    notify(`已移除标签「${tag}」`, 'info');
  } catch (err) {
    notify(`移除标签失败：${formatError(err)}`, 'error');
  }
}

// ==================== Fragment & Clipboard Actions ====================

async function handleCaptureClipboard() {
  if (selectedNodeId.value === null) return;
  loading.value = true;
  try {
    const res = await api.captureFragmentFromClipboard(selectedNodeId.value);
    currentFragment.value = res.fragment;
    await refreshGlobalState();
    await Promise.all([refreshHighlights(), refreshRenderPreview()]);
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
    loading.value = false;
  }
}

async function handleCopyRaw() {
  if (selectedNodeId.value === null) return;
  copying.value = true;
  try {
    const res = await api.copyRawFragmentToClipboard(selectedNodeId.value);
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
    title: '清空说明书片段',
    message: '确定清空此节点的说明书片段及其全部变量绑定吗？此操作不可撤销。',
    confirmText: '确认清空',
    danger: true,
  });
  if (!confirmed) return;
  try {
    await api.deleteFragment(selectedNodeId.value);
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
        description: '',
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
    notify(
      `已绑定变量「${res.binding.variableLabel}」（命中 ${res.matchCount} 处）${res.warnings.length ? ' · ' + res.warnings[0] : ''}`,
      'success'
    );
  } catch (err) {
    notify(`绑定变量失败：${formatError(err)}`, 'error');
  }
}

async function handleCompleteRebind(payload: {
  bindingId: number;
  segmentId: number;
  charStart: number;
  charEnd: number;
}) {
  try {
    await api.rebindStaleBinding(
      payload.bindingId,
      payload.segmentId,
      payload.charStart,
      payload.charEnd
    );
    rebindTargetBindingId.value = null;
    await refreshGlobalState();
    await loadSelectedFragment();
    notify('已重新锁定精准锚点', 'success');
  } catch (err) {
    notify(`重绑失败：${formatError(err)}`, 'error');
  }
}

async function handleDeleteBinding(bindingId: number) {
  try {
    await api.deleteBinding(bindingId);
    await refreshGlobalState();
    await loadSelectedFragment();
    notify('已解除变量绑定', 'info');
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

async function handleCopyRendered(allowUnresolved: boolean) {
  if (selectedNodeId.value === null) return;
  copying.value = true;
  try {
    const res = await api.copyRenderedFragmentToClipboard(
      selectedNodeId.value,
      activePresetId.value,
      getOverridesPayload(),
      allowUnresolved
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

  try {
    const targetPath = await api.pickWordSavePath(defaultBaseName);
    if (!targetPath) return;

    exporting.value = true;
    const res = await api.exportRenderedFragmentToWord(
      selectedNodeId.value,
      activePresetId.value,
      getOverridesPayload(),
      targetPath,
      allowUnresolved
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

// ==================== Ordered Copy Queue ====================

function handleEnqueueNodes(nodeIds: number[]) {
  const existingSet = new Set(copyQueue.value.map((i) => i.nodeId));
  let added = 0;
  for (const id of nodeIds) {
    if (existingSet.has(id)) continue;
    const node = nodes.value.find((n) => n.id === id);
    if (node && node.hasFragment) {
      copyQueue.value.push({
        nodeId: node.id,
        title: node.title,
        conditionNote: node.conditionNote,
        copied: false,
        lastCopiedAt: null,
      });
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

async function copyQueueCurrent(advance: boolean) {
  const item = copyQueue.value[queueIndex.value];
  if (!item) return;
  copying.value = true;
  try {
    const res = await api.copyRenderedFragmentToClipboard(
      item.nodeId,
      activePresetId.value,
      getOverridesPayload(),
      false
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
    await refreshRenderPreview();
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
    await api.deleteVariable(id);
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
    backupModalOpen.value = false;
    notify('备份已成功导入并校验通过！', 'success');
  } catch (err) {
    notify(`导入备份失败：${formatError(err)}`, 'error');
  } finally {
    loading.value = false;
  }
}

onMounted(async () => {
  try {
    await refreshGlobalState();
    treeRef.value?.expandAll();
    if (nodes.value.length > 0 && selectedNodeId.value === null) {
      selectedNodeId.value = nodes.value[0].id;
    }
  } catch (err) {
    notify(`初始化失败：${formatError(err)}`, 'error');
  }
});
</script>

<template>
  <div class="flex h-screen w-screen flex-col overflow-hidden bg-slate-50">
    <!-- Top Header Bar -->
    <header class="flex h-12 shrink-0 items-center justify-between border-b border-slate-200 bg-white px-4 shadow-2xs">
      <div class="flex items-center gap-2.5">
        <div class="flex h-7 w-7 items-center justify-center rounded-lg bg-blue-600 text-xs font-bold text-white shadow-xs">
          TM
        </div>
        <div class="flex items-baseline gap-2">
          <span class="text-sm font-bold tracking-tight text-slate-900">T-Manual</span>
          <span class="text-xs text-slate-400">说明书离线模板库</span>
        </div>
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-md border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
          @click="presetModalOpen = true"
        >
          <SlidersHorizontal class="h-3.5 w-3.5 text-blue-600" />
          机型方案：{{ activePresetName }}
        </button>

        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-xs font-medium transition-colors"
          :class="
            copyQueue.length > 0
              ? 'border-blue-300 bg-blue-50 text-blue-700 hover:bg-blue-100'
              : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'
          "
          @click="queueOpen = !queueOpen"
        >
          <ListOrdered class="h-3.5 w-3.5" />
          按序复制队列
          <span
            v-if="copyQueue.length > 0"
            class="rounded-full bg-blue-600 px-1.5 py-0.2 text-[10px] font-semibold text-white"
          >
            {{ copyQueue.length }}
          </span>
        </button>

        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-md border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          @click="openBackupModal"
        >
          <Archive class="h-3.5 w-3.5 text-slate-500" />
          备份 / 恢复
        </button>
      </div>
    </header>

    <!-- Main 3-Column Workstation -->
    <div class="flex min-h-0 flex-1 overflow-hidden">
      <ChapterTree
        ref="treeRef"
        :nodes="nodes"
        :selected-node-id="selectedNodeId"
        @select="selectedNodeId = $event"
        @create-node="handleCreateNode"
        @update-node="handleUpdateNode"
        @move-node="handleMoveNode"
        @duplicate-node="handleDuplicateNode"
        @delete-node="handleDeleteNode"
        @enqueue-nodes="handleEnqueueNodes"
        @rename-tag="handleRenameTag"
        @delete-tag="handleDeleteTag"
      />

      <FragmentWorkspace
        ref="workspaceRef"
        :node="selectedNode"
        :fragment="currentFragment"
        :variables="variables"
        :highlights="highlights"
        :active-binding-id="activeBindingId"
        :render-preview="renderPreview"
        :rebind-target-binding-id="rebindTargetBindingId"
        :loading="loading"
        @capture-clipboard="handleCaptureClipboard"
        @copy-raw="handleCopyRaw"
        @delete-fragment="handleDeleteFragment"
        @create-binding="handleCreateBinding"
        @complete-rebind="handleCompleteRebind"
        @cancel-rebind="rebindTargetBindingId = null"
        @select-binding="activeBindingId = $event"
        @manage-tags="treeRef?.openTagEditor($event)"
        @toggle-tag-filter="treeRef?.toggleTagFilter($event)"
      />

      <VariablePanel
        :fragment="currentFragment"
        :variables="variables"
        :presets="presets"
        :active-preset-id="activePresetId"
        :overrides="overrides"
        :active-binding-id="activeBindingId"
        :render-preview="renderPreview"
        :copying="copying"
        :exporting="exporting"
        @change-preset="activePresetId = $event"
        @open-preset-manager="presetModalOpen = true"
        @update-override="handleUpdateOverride"
        @save-override-to-preset="handleSaveOverrideToPreset"
        @locate-binding="handleLocateBinding"
        @rebind-stale="rebindTargetBindingId = $event"
        @delete-binding="handleDeleteBinding"
        @copy-rendered="handleCopyRendered"
        @export-word="handleExportWord"
        @enqueue-current="handleEnqueueCurrent"
      />
    </div>

    <!-- Ordered Copy Queue Drawer -->
    <CopyQueueDrawer
      :open="queueOpen"
      :items="copyQueue"
      :current-index="queueIndex"
      :preset-name="activePresetName"
      :copying="copying"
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
    <div class="pointer-events-none fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-md">
      <div
        v-for="t in toasts"
        :key="t.id"
        class="pointer-events-auto flex items-center gap-2 rounded-lg px-3.5 py-2.5 text-xs font-medium shadow-lg ring-1"
        :class="
          t.kind === 'success'
            ? 'bg-emerald-600 text-white ring-emerald-700'
            : t.kind === 'error'
              ? 'bg-rose-600 text-white ring-rose-700'
              : 'bg-slate-800 text-white ring-slate-700'
        "
      >
        <CheckCircle2 v-if="t.kind === 'success'" class="h-4 w-4 shrink-0" />
        <XCircle v-else-if="t.kind === 'error'" class="h-4 w-4 shrink-0" />
        <BookOpen v-else class="h-4 w-4 shrink-0" />
        <span class="leading-snug">{{ t.text }}</span>
      </div>
    </div>
  </div>
</template>
