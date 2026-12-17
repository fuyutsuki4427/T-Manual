<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  AlertTriangle,
  Eye,
  FileText,
  GitBranch,
  Image as ImageIcon,
  Layers,
  Loader2,
  Plus,
  Table2,
  Tag,
  X,
} from 'lucide-vue-next';
import { continuousCaptureApi, formatError } from '../services/tauri';
import type {
  CaptureContentKind,
  CaptureDraftItemDto,
  CaptureItemPreviewDto,
  CaptureItemTargetMode,
  CommitCaptureMode,
  NodeKind,
  NodeSummary,
  UpdateCaptureItemInput,
} from '../types/api';
import { tagBadgeStyle } from '../utils/tags';

const props = defineProps<{
  item: CaptureDraftItemDto | null;
  allItems: CaptureDraftItemDto[];
  existingNodes: NodeSummary[];
  busy: boolean;
  commitMode?: CommitCaptureMode;
  commitLang?: string;
  commitLangName?: string;
  commitLangShort?: string;
  currentTargetKey?: string;
  fallbackTargetNodeId?: number | null;
  isSingleChapterCommit?: boolean;
}>();

const emit = defineEmits<{
  (e: 'update-item', input: UpdateCaptureItemInput): void;
}>();

const preview = ref<CaptureItemPreviewDto | null>(null);
const previewLoading = ref(false);
const previewError = ref<string | null>(null);
const previewTab = ref<'html' | 'text'>('html');
const newTag = ref('');

let loadSeq = 0;

watch(
  () => props.item?.id ?? null,
  async (id) => {
    const seq = ++loadSeq;
    preview.value = null;
    previewError.value = null;
    if (!id) return;
    previewLoading.value = true;
    try {
      const data = await continuousCaptureApi.getItemPreview(id);
      if (seq !== loadSeq) return;
      preview.value = data;
      previewTab.value = data.previewHtml ? 'html' : 'text';
    } catch (err) {
      if (seq !== loadSeq) return;
      previewError.value = formatError(err);
    } finally {
      if (seq === loadSeq) previewLoading.value = false;
    }
  },
  { immediate: true }
);

const candidateChapterItems = computed(() => {
  if (!props.item) return [];
  return props.allItems.filter(
    (other) => other.id !== props.item!.id && other.targetMode === 'chapter'
  );
});

const attachTargetSelectValue = computed(() => {
  const item = props.item;
  if (!item) return 'auto';
  if (item.attachToItemId) return `item:${item.attachToItemId}`;
  if (item.attachToNodeId !== null) return `node:${item.attachToNodeId}`;
  return 'auto';
});

const isBindExistingMode = computed(() => props.commitMode === 'bind_existing');
const activeLangCode = computed(() => props.commitLang ?? 'zh');
const activeLangLabel = computed(() => props.commitLangName ?? activeLangCode.value);
const activeLangShortLabel = computed(() => props.commitLangShort ?? activeLangCode.value);

const orderedNodeOptions = computed(() => {
  const byParent = new Map<number | null, NodeSummary[]>();
  for (const n of props.existingNodes) {
    const arr = byParent.get(n.parentId) ?? [];
    arr.push(n);
    byParent.set(n.parentId, arr);
  }
  for (const arr of byParent.values()) {
    arr.sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  }
  const out: Array<{ node: NodeSummary; label: string; hasLang: boolean }> = [];
  const walk = (pid: number | null, depth: number) => {
    const children = byParent.get(pid) ?? [];
    for (const c of children) {
      const prefix = depth > 0 ? `${'　'.repeat(depth)}└ ` : '';
      const hasLang = (c.availableLangs ?? []).includes(activeLangCode.value);
      const statusSuffix = hasLang ? `（已有${activeLangShortLabel.value}·覆盖）` : `（缺${activeLangShortLabel.value}）`;
      out.push({ node: c, label: `${prefix}${c.title} ${statusSuffix}`, hasLang });
      walk(c.id, depth + 1);
    }
  };
  walk(null, 0);
  return out;
});

const scopedItemBindNodeId = computed<number | null>(() => {
  const item = props.item;
  if (!item || item.bindToNodeId == null) return null;
  if (props.currentTargetKey && item.bindTargetKey && item.bindTargetKey !== props.currentTargetKey) {
    return null;
  }
  return item.bindToNodeId;
});

const isStaleBindTarget = computed(() => {
  const id = scopedItemBindNodeId.value;
  return id !== null && !props.existingNodes.some((n) => n.id === id);
});

const effectiveBoundNodeId = computed<number | null>(() => {
  const item = props.item;
  if (!item) return null;
  if (scopedItemBindNodeId.value !== null) {
    return isStaleBindTarget.value ? null : scopedItemBindNodeId.value;
  }
  if (props.isSingleChapterCommit && props.fallbackTargetNodeId != null) {
    return props.fallbackTargetNodeId;
  }
  return null;
});

const effectiveBoundNode = computed<NodeSummary | null>(() => {
  const id = effectiveBoundNodeId.value;
  if (id === null) return null;
  return props.existingNodes.find((n) => n.id === id) ?? null;
});

function handleBindNodeSelectChange(ev: Event) {
  const raw = (ev.target as HTMLSelectElement).value;
  if (!raw) {
    patch({ updateBindTarget: true, bindToNodeId: null, bindTargetKey: null });
    return;
  }
  const nodeId = Number(raw);
  patch({
    updateBindTarget: true,
    bindToNodeId: Number.isFinite(nodeId) ? nodeId : null,
    bindTargetKey: Number.isFinite(nodeId) ? (props.currentTargetKey ?? null) : null,
  });
}

function formatBytes(len: number | null): string {
  if (!len || len <= 0) return '0 B';
  if (len < 1024) return `${len} B`;
  if (len < 1024 * 1024) return `${(len / 1024).toFixed(1)} KB`;
  return `${(len / (1024 * 1024)).toFixed(2)} MB`;
}

function kindLabel(kind: CaptureContentKind): string {
  switch (kind) {
    case 'rtf_table':
      return '表格片段';
    case 'rtf_mixed':
      return '图文混排';
    case 'rtf_image_only':
      return '纯图 RTF';
    case 'pure_image':
      return '纯图片';
    default:
      return '富文本片段';
  }
}

function patch(partial: Omit<UpdateCaptureItemInput, 'id'>) {
  if (!props.item) return;
  emit('update-item', { id: props.item.id, ...partial });
}

function handleTargetModeChange(mode: CaptureItemTargetMode) {
  patch({ targetMode: mode });
}

function handleNodeKindChange(kind: NodeKind) {
  patch({ nodeKind: kind });
}

function handleAttachSelectChange(ev: Event) {
  const val = (ev.target as HTMLSelectElement).value;
  if (val === 'auto') {
    patch({ updateAttachTarget: true, attachToItemId: null, attachToNodeId: null });
  } else if (val.startsWith('item:')) {
    patch({ updateAttachTarget: true, attachToItemId: val.slice(5), attachToNodeId: null });
  } else if (val.startsWith('node:')) {
    const nodeId = Number(val.slice(5));
    patch({
      updateAttachTarget: true,
      attachToItemId: null,
      attachToNodeId: Number.isFinite(nodeId) ? nodeId : null,
    });
  }
}

function handleAddTag() {
  if (!props.item) return;
  const tag = newTag.value.trim();
  if (!tag) return;
  if (!props.item.tags.includes(tag)) {
    patch({ tags: [...props.item.tags, tag] });
  }
  newTag.value = '';
}

function handleRemoveTag(tag: string) {
  if (!props.item) return;
  patch({ tags: props.item.tags.filter((t) => t !== tag) });
}
</script>

<template>
  <div class="flex h-full flex-col overflow-hidden bg-white">
    <div
      v-if="!item"
      class="flex h-full flex-col items-center justify-center gap-2 p-6 text-center text-slate-400"
    >
      <Eye class="h-7 w-7 text-slate-300" />
      <p class="text-xs font-medium text-slate-500">选择左侧任意采集项查看预览与属性</p>
    </div>

    <template v-else>
      <!-- Header Meta -->
      <div class="shrink-0 border-b border-slate-200 px-4 py-3 space-y-2.5 bg-slate-50/70">
        <div class="flex items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-1.5">
            <span class="inline-flex items-center gap-1 rounded bg-slate-200/80 px-2 py-0.5 text-[11px] font-medium text-slate-700">
              <Table2 v-if="item.contentKind === 'rtf_table'" class="h-3 w-3 text-amber-600" />
              <ImageIcon v-else-if="item.contentKind === 'pure_image' || item.contentKind === 'rtf_image_only'" class="h-3 w-3 text-fuchsia-600" />
              <FileText v-else class="h-3 w-3 text-blue-600" />
              {{ kindLabel(item.contentKind) }}
            </span>
            <span v-if="item.rtfBytesLen" class="text-[11px] text-slate-500">
              RTF {{ formatBytes(item.rtfBytesLen) }}
            </span>
            <span v-if="item.imageBytesLen" class="text-[11px] text-slate-500">
              {{ item.imageWidth && item.imageHeight ? `${item.imageWidth}×${item.imageHeight} · ` : '' }}{{ formatBytes(item.imageBytesLen) }}
            </span>
            <span v-if="item.hasTables" class="rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 ring-1 ring-amber-200">
              {{ item.hasFloatingTables ? '含浮动表格' : '含表格' }}
            </span>
            <span v-if="item.hasGroupShapes" class="rounded bg-indigo-50 px-1.5 py-0.5 text-[10px] font-medium text-indigo-700 ring-1 ring-indigo-200">
              含组合图形
            </span>
            <span v-if="item.hasPictures && item.contentKind !== 'pure_image'" class="rounded bg-sky-50 px-1.5 py-0.5 text-[10px] font-medium text-sky-700 ring-1 ring-sky-200">
              含嵌入图
            </span>
          </div>
          <span class="shrink-0 text-[10px] font-mono text-slate-400" :title="item.contentHash">
            #{{ item.contentHash.slice(0, 8) }}
          </span>
        </div>

        <!-- Duplicate warnings -->
        <div
          v-if="item.duplicateInSessionOfId || item.duplicateInLibrary.length > 0"
          class="rounded-md border border-amber-200 bg-amber-50 px-2.5 py-2 text-[11px] text-amber-800 space-y-1"
        >
          <div class="flex items-center gap-1.5 font-semibold">
            <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600" />
            <span>检测到重复内容</span>
          </div>
          <p v-if="item.duplicateInSessionOfId" class="pl-5 text-amber-700">
            • 本次采集暂存队列中已存在内容完全相同的条目
          </p>
          <p v-if="item.duplicateInLibrary.length > 0" class="pl-5 text-amber-700">
            • 当前工作区已有相同片段：{{ item.duplicateInLibrary.map((m) => `《${m.title}》`).join('、') }}
          </p>
        </div>

        <!-- Target Mode & Kind Controls -->
        <div class="grid grid-cols-1 gap-2">
          <div v-if="item.contentKind === 'pure_image'" class="flex flex-wrap items-center gap-2 text-xs">
            <span class="text-[11px] font-medium text-slate-600">入库方式：</span>
            <button
              type="button"
              class="rounded border px-2 py-0.5 text-[11px] font-medium"
              :class="item.targetMode === 'attach_parallel_image' ? 'border-fuchsia-600 bg-fuchsia-600 text-white' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'"
              :disabled="busy"
              @click="handleTargetModeChange('attach_parallel_image')"
            >
              挂为并行备选图
            </button>
            <button
              type="button"
              class="rounded border px-2 py-0.5 text-[11px] font-medium"
              :class="item.targetMode === 'chapter' ? 'border-blue-600 bg-blue-600 text-white' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'"
              :disabled="busy"
              @click="handleTargetModeChange('chapter')"
            >
              新建章节并挂载
            </button>
            <button
              type="button"
              class="rounded border px-2 py-0.5 text-[11px] font-medium"
              :class="item.targetMode === 'discard' ? 'border-slate-600 bg-slate-600 text-white' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'"
              :disabled="busy"
              @click="handleTargetModeChange('discard')"
            >
              跳过忽略
            </button>
          </div>

          <div
            v-if="item.contentKind === 'pure_image' && item.targetMode === 'attach_parallel_image'"
            class="flex items-center gap-2 text-xs"
          >
            <label class="shrink-0 text-[11px] font-medium text-slate-600">挂载目标：</label>
            <select
              :value="attachTargetSelectValue"
              class="min-w-0 flex-1 rounded border border-slate-300 bg-white px-2 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              :disabled="busy"
              @change="handleAttachSelectChange"
            >
              <option value="auto">自动挂到上方最近的新建章节</option>
              <optgroup v-if="candidateChapterItems.length > 0" label="本次采集的章节">
                <option v-for="c in candidateChapterItems" :key="c.id" :value="`item:${c.id}`">
                  [新] {{ c.title }}
                </option>
              </optgroup>
              <optgroup v-if="existingNodes.length > 0" label="目录树已有章节">
                <option v-for="n in existingNodes" :key="n.id" :value="`node:${n.id}`">
                  {{ n.title }}
                </option>
              </optgroup>
            </select>
          </div>

          <div
            v-if="item.contentKind === 'pure_image' && item.targetMode !== 'discard'"
            class="flex items-center gap-2 text-xs"
          >
            <label class="shrink-0 text-[11px] font-medium text-slate-600">图片备注：</label>
            <input
              type="text"
              :value="item.imageNote"
              placeholder="例如：欧版四驱前桥示意"
              class="min-w-0 flex-1 rounded border border-slate-300 bg-white px-2 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              :disabled="busy"
              @change="patch({ imageNote: ($event.target as HTMLInputElement).value })"
            />
          </div>

          <template v-if="item.targetMode === 'chapter' && isBindExistingMode">
            <div class="rounded-md border border-emerald-200 bg-emerald-50/70 p-2.5 space-y-2">
              <div class="flex items-center gap-2 text-xs">
                <label class="shrink-0 text-[11px] font-semibold text-emerald-900">写入目标章节：</label>
                <select
                  :value="isStaleBindTarget ? '' : (scopedItemBindNodeId ?? '')"
                  class="min-w-0 flex-1 rounded border border-emerald-300 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none"
                  :disabled="busy"
                  @change="handleBindNodeSelectChange"
                >
                  <option value="">
                    {{
                      isStaleBindTarget
                        ? '— 原绑定章节已删，请重新选择 —'
                        : isSingleChapterCommit && fallbackTargetNodeId != null
                          ? '跟随底部目标章节'
                          : '— 请选择已有章节 —'
                    }}
                  </option>
                  <option v-for="opt in orderedNodeOptions" :key="opt.node.id" :value="opt.node.id">
                    {{ opt.label }}
                  </option>
                </select>
              </div>
              <p v-if="isStaleBindTarget" class="text-[11px] font-medium text-rose-700">
                原绑定的目标章节已不存在，请重新选择目标章节或点击左侧「清除绑定」。
              </p>
              <p v-else-if="effectiveBoundNode" class="text-[11px] leading-snug" :class="(effectiveBoundNode.availableLangs ?? []).includes(activeLangCode) ? 'text-amber-800' : 'text-emerald-800'">
                <template v-if="(effectiveBoundNode.availableLangs ?? []).includes(activeLangCode)">
                  将覆盖「{{ effectiveBoundNode.title }}」的 <strong>{{ activeLangLabel }}</strong> 内容（章节标题与其它语种保留不变）。
                </template>
                <template v-else>
                  将作为「{{ effectiveBoundNode.title }}」的 <strong>{{ activeLangLabel }}</strong> 多语种版本写入（不会新建子章节）。
                </template>
              </p>
              <p v-else class="text-[11px] text-slate-600">
                请选择已有章节，或在左侧列表点击「智能匹配 / 顺位绑定」批量指定。
              </p>
            </div>
          </template>

          <template v-else-if="item.targetMode === 'chapter'">
            <div class="flex items-center justify-between gap-2 text-xs">
              <div class="flex items-center gap-1.5">
                <span class="text-[11px] font-medium text-slate-600">章节类型：</span>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11px] font-medium"
                  :class="item.nodeKind === 'normal' ? 'border-blue-600 bg-blue-600 text-white' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'"
                  :disabled="busy"
                  @click="handleNodeKindChange('normal')"
                >
                  <Layers class="h-3 w-3" />
                  常规章节
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11px] font-medium"
                  :class="item.nodeKind === 'parallel' ? 'border-violet-600 bg-violet-600 text-white' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'"
                  :disabled="busy"
                  @click="handleNodeKindChange('parallel')"
                >
                  <GitBranch class="h-3 w-3" />
                  并行章节
                </button>
              </div>
              <span class="text-[11px] text-slate-500">当前缩进：L{{ item.depth + 1 }}</span>
            </div>

            <div class="flex items-center gap-2 text-xs">
              <label class="shrink-0 text-[11px] font-medium text-slate-600">适用条件：</label>
              <input
                type="text"
                :value="item.conditionNote"
                placeholder="例如：仅四驱安全架机型适用（选填）"
                class="min-w-0 flex-1 rounded border border-slate-300 bg-white px-2 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
                :disabled="busy"
                @change="patch({ conditionNote: ($event.target as HTMLInputElement).value })"
              />
            </div>

            <!-- Tags -->
            <div class="space-y-1.5">
              <div class="flex flex-wrap items-center gap-1">
                <span class="inline-flex items-center gap-1 text-[11px] font-medium text-slate-600 mr-1">
                  <Tag class="h-3 w-3" />
                  标签：
                </span>
                <span
                  v-for="tag in item.tags"
                  :key="tag"
                  class="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10px] font-medium"
                  :style="tagBadgeStyle(tag)"
                >
                  {{ tag }}
                  <button
                    type="button"
                    class="opacity-70 hover:opacity-100"
                    @click="handleRemoveTag(tag)"
                  >
                    <X class="h-2.5 w-2.5" />
                  </button>
                </span>
                <div class="inline-flex items-center gap-1">
                  <input
                    v-model="newTag"
                    type="text"
                    placeholder="添加标签回车"
                    class="w-24 rounded border border-slate-300 bg-white px-1.5 py-0.5 text-[11px] text-slate-800 focus:border-blue-500 focus:outline-none"
                    @keydown.enter.prevent="handleAddTag"
                  />
                  <button
                    type="button"
                    class="rounded border border-slate-200 bg-white p-0.5 text-slate-600 hover:bg-slate-100"
                    title="添加标签"
                    @click="handleAddTag"
                  >
                    <Plus class="h-3 w-3" />
                  </button>
                </div>
              </div>
            </div>
          </template>
        </div>
      </div>

      <!-- Content Preview -->
      <div class="flex min-h-0 flex-1 flex-col overflow-hidden">
        <div
          v-if="preview && item.contentKind !== 'pure_image'"
          class="flex shrink-0 items-center justify-between border-b border-slate-200 bg-white px-4 py-1.5"
        >
          <div class="flex items-center gap-1">
            <button
              v-if="preview.previewHtml"
              type="button"
              class="rounded px-2 py-0.5 text-[11px] font-medium"
              :class="previewTab === 'html' ? 'bg-blue-50 text-blue-700' : 'text-slate-500 hover:bg-slate-100'"
              @click="previewTab = 'html'"
            >
              富文本预览
            </button>
            <button
              type="button"
              class="rounded px-2 py-0.5 text-[11px] font-medium"
              :class="previewTab === 'text' ? 'bg-blue-50 text-blue-700' : 'text-slate-500 hover:bg-slate-100'"
              @click="previewTab = 'text'"
            >
              纯文本内容
            </button>
          </div>
          <span class="text-[10px] text-slate-400">入库时将完整保留原始 RTF 格式</span>
        </div>

        <div class="min-h-0 flex-1 overflow-auto bg-slate-50/50 p-3">
          <div v-if="previewLoading" class="flex h-full items-center justify-center gap-2 text-xs text-slate-400">
            <Loader2 class="h-4 w-4 animate-spin" />
            正在加载内容预览…
          </div>

          <div v-else-if="previewError" class="rounded border border-rose-200 bg-rose-50 p-3 text-xs text-rose-700">
            预览加载失败：{{ previewError }}
          </div>

          <div
            v-else-if="preview?.imageDataUrl"
            class="flex h-full flex-col items-center justify-center gap-2"
          >
            <img
              :src="preview.imageDataUrl"
              :alt="item.title"
              class="max-h-full max-w-full rounded border border-slate-200 bg-white object-contain shadow-xs"
            />
          </div>

          <iframe
            v-else-if="preview?.previewHtml && previewTab === 'html'"
            :srcdoc="preview.previewHtml"
            sandbox="allow-same-origin"
            class="h-full w-full rounded border border-slate-200 bg-white"
          />

          <pre
            v-else-if="preview"
            class="whitespace-pre-wrap break-words rounded border border-slate-200 bg-white p-3 font-sans text-xs leading-relaxed text-slate-700"
          >{{ preview.plainText || '（无纯文本内容，仅包含图片或图形）' }}</pre>
        </div>
      </div>
    </template>
  </div>
</template>
