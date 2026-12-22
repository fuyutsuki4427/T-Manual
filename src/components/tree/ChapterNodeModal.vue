<script setup lang="ts">
import { computed, reactive, watch } from 'vue';
import { Columns2, CornerDownRight, Folder, GitBranch, Plus, X } from 'lucide-vue-next';
import type { LayoutColumns, NodeKind, PlatformDto } from '../../types/api';
import { getPlatformTheme } from '../../utils/platforms';
import { normalizeTags, parseTagInput, tagBadgeStyle } from '../../utils/tags';
import { normalizeLayoutColumns } from '../../utils/wordLayout';

export interface ChapterNodeModalInitial {
  mode: 'create' | 'edit';
  id: number;
  parentId: number | null;
  platformId: number | null;
  kind: NodeKind;
  layoutColumns: LayoutColumns;
  title: string;
  conditionNote: string;
  tags: string[];
}

const props = defineProps<{
  open: boolean;
  initial: ChapterNodeModalInitial | null;
  allTagStats: { name: string; count: number }[];
  platforms?: PlatformDto[];
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'submit', payload: {
    mode: 'create' | 'edit';
    id: number;
    parentId: number | null;
    platformId: number | null;
    kind: NodeKind;
    layoutColumns: LayoutColumns;
    title: string;
    conditionNote: string;
    tags: string[];
  }): void;
}>();

const form = reactive({
  mode: 'create' as 'create' | 'edit',
  id: 0,
  parentId: null as number | null,
  platformId: null as number | null,
  kind: 'normal' as NodeKind,
  layoutColumns: 1 as LayoutColumns,
  title: '',
  conditionNote: '',
  tags: [] as string[],
  tagDraft: '',
});

const defaultPlatformId = computed(
  () => props.platforms?.find((p) => p.isDefault)?.id ?? props.platforms?.[0]?.id ?? null,
);

const inheritedPlatform = computed(
  () => props.platforms?.find((p) => p.id === form.platformId) ?? null,
);

watch(
  [() => props.open, () => props.initial],
  ([isOpen, init]) => {
    if (!isOpen || !init) return;
    form.mode = init.mode;
    form.id = init.id;
    form.parentId = init.parentId;
    form.platformId = init.platformId ?? defaultPlatformId.value;
    form.kind = init.parentId === null ? 'normal' : init.kind;
    form.layoutColumns = normalizeLayoutColumns(init.layoutColumns);
    form.title = init.title;
    form.conditionNote = init.conditionNote;
    form.tags = normalizeTags(init.tags);
    form.tagDraft = '';
  },
  { immediate: true }
);

function addTagDraft() {
  const added = parseTagInput(form.tagDraft);
  if (added.length > 0) {
    form.tags = normalizeTags([...form.tags, ...added]);
  }
  form.tagDraft = '';
}

function toggleTag(tag: string) {
  if (form.tags.includes(tag)) {
    form.tags = form.tags.filter((t) => t !== tag);
  } else {
    form.tags = normalizeTags([...form.tags, tag]);
  }
}

function submit() {
  const title = form.title.trim();
  if (!title) return;
  addTagDraft();
  emit('submit', {
    mode: form.mode,
    id: form.id,
    parentId: form.parentId,
    platformId: form.platformId,
    kind: form.parentId === null ? 'normal' : form.kind,
    layoutColumns: normalizeLayoutColumns(form.layoutColumns),
    title,
    conditionNote: form.conditionNote.trim(),
    tags: normalizeTags(form.tags),
  });
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
    @click.self="emit('close')"
  >
    <div class="w-full max-w-md rounded-xl bg-white p-5 shadow-xl ring-1 ring-slate-200">
      <div class="mb-4 flex items-center justify-between">
        <h3 class="text-base font-semibold text-slate-900">
          {{
            form.mode === 'create'
              ? form.parentId === null
                ? '新建根章节'
                : form.kind === 'parallel'
                  ? '新建并行子章节'
                  : '新建子章节'
              : '编辑章节信息'
          }}
        </h3>
        <button type="button" class="text-slate-400 hover:text-slate-600" @click="emit('close')">
          <X class="h-4 w-4" />
        </button>
      </div>

      <form class="space-y-3.5" @submit.prevent="submit">
        <!-- Platform Selection (root chapter) or Read-Only Badge (child chapter) -->
        <div v-if="platforms && platforms.length > 0">
          <template v-if="form.parentId === null">
            <label class="mb-1.5 block text-xs font-medium text-slate-700">所属平台文件夹</label>
            <div class="grid grid-cols-2 gap-1.5 max-h-28 overflow-y-auto pr-0.5">
              <button
                v-for="platform in platforms"
                :key="platform.id"
                type="button"
                class="flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-left text-xs transition-all"
                :class="
                  form.platformId === platform.id
                    ? `${getPlatformTheme(platform.color).cardBorderActive} bg-slate-50/90 ring-1 ring-blue-200`
                    : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'
                "
                @click="form.platformId = platform.id"
              >
                <span class="h-2.5 w-2.5 shrink-0 rounded-full" :class="getPlatformTheme(platform.color).dot" />
                <span class="min-w-0 flex-1 truncate font-semibold text-slate-800">{{ platform.name }}</span>
                <span
                  v-if="platform.code"
                  class="shrink-0 rounded px-1 py-0 text-[9px] font-bold ring-1"
                  :class="getPlatformTheme(platform.color).codeBadge"
                >
                  {{ platform.code }}
                </span>
              </button>
            </div>
            <p v-if="form.mode === 'edit'" class="mt-1 text-[10px] text-slate-400">
              切换平台后，该根章节及其全部下级子章节会一并移入目标平台
            </p>
          </template>
          <div
            v-else-if="inheritedPlatform"
            class="flex items-center gap-2 rounded-lg border border-slate-200 bg-slate-50/80 px-2.5 py-1.5 text-[11px] text-slate-600"
          >
            <Folder class="h-3.5 w-3.5 shrink-0 text-slate-400" />
            <span>所属平台（跟随父章节）：</span>
            <span
              class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-semibold ring-1"
              :class="getPlatformTheme(inheritedPlatform.color).softSurface"
            >
              <span class="h-1.5 w-1.5 rounded-full" :class="getPlatformTheme(inheritedPlatform.color).dot" />
              {{ inheritedPlatform.name }}
            </span>
          </div>
        </div>

        <div v-if="form.parentId !== null">
          <label class="mb-1.5 block text-xs font-medium text-slate-700">章节类型</label>
          <div class="grid grid-cols-2 gap-2">
            <button
              type="button"
              class="flex items-start gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors"
              :class="
                form.kind === 'normal'
                  ? 'border-blue-500 bg-blue-50/70 ring-1 ring-blue-200'
                  : 'border-slate-200 bg-white hover:bg-slate-50'
              "
              @click="form.kind = 'normal'"
            >
              <CornerDownRight
                class="mt-0.5 h-3.5 w-3.5 shrink-0"
                :class="form.kind === 'normal' ? 'text-blue-600' : 'text-slate-400'"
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
                form.kind === 'parallel'
                  ? 'border-violet-500 bg-violet-50/80 ring-1 ring-violet-200'
                  : 'border-slate-200 bg-white hover:bg-slate-50'
              "
              @click="form.kind = 'parallel'"
            >
              <GitBranch
                class="mt-0.5 h-3.5 w-3.5 shrink-0"
                :class="form.kind === 'parallel' ? 'text-violet-600' : 'text-slate-400'"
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
            v-model="form.title"
            type="text"
            required
            autofocus
            :placeholder="
              form.kind === 'parallel'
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
                form.layoutColumns === 1
                  ? 'border-blue-500 bg-blue-50/70 ring-1 ring-blue-200'
                  : 'border-slate-200 bg-white hover:bg-slate-50'
              "
              @click="form.layoutColumns = 1"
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
                form.layoutColumns === 2
                  ? 'border-indigo-500 bg-indigo-50/80 ring-1 ring-indigo-200'
                  : 'border-slate-200 bg-white hover:bg-slate-50'
              "
              @click="form.layoutColumns = 2"
            >
              <Columns2
                class="mt-0.5 h-3.5 w-3.5 shrink-0"
                :class="form.layoutColumns === 2 ? 'text-indigo-600' : 'text-slate-400'"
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
            v-model="form.conditionNote"
            type="text"
            placeholder="例如：仅适用于 380V 出口机型"
            class="w-full rounded-md border border-slate-300 px-3 py-2 text-sm focus:border-blue-500 focus:outline-none"
          />
        </div>

        <div>
          <label class="mb-1 block text-xs font-medium text-slate-700">自定义标签</label>
          <div v-if="form.tags.length > 0" class="mb-2 flex flex-wrap gap-1.5">
            <span
              v-for="tag in form.tags"
              :key="tag"
              class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-xs font-medium ring-1"
              :class="tagBadgeStyle(tag, false)"
            >
              <span>{{ tag }}</span>
              <button
                type="button"
                class="rounded-full p-0.5 opacity-70 hover:opacity-100"
                :title="`移除标签「${tag}」`"
                @click="toggleTag(tag)"
              >
                <X class="h-3 w-3" />
              </button>
            </span>
          </div>
          <div class="flex items-center gap-1.5">
            <input
              v-model="form.tagDraft"
              type="text"
              placeholder="输入自定义标签后回车或点添加（支持逗号分隔）"
              class="min-w-0 flex-1 rounded-md border border-slate-300 px-3 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
              @keydown.enter.prevent="addTagDraft"
            />
            <button
              type="button"
              class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
              @click="addTagDraft"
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
                :class="tagBadgeStyle(item.name, form.tags.includes(item.name))"
                @click="toggleTag(item.name)"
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
            @click="emit('close')"
          >
            取消
          </button>
          <button
            type="submit"
            class="rounded-md bg-blue-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-blue-700"
          >
            {{ form.mode === 'create' ? '创建' : '保存' }}
          </button>
        </div>
      </form>
    </div>
  </div>
</template>
