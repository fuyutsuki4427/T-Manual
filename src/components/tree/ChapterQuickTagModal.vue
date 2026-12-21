<script setup lang="ts">
import { ref, watch } from 'vue';
import { Check, Plus, Tag, X } from 'lucide-vue-next';
import type { NodeSummary } from '../../types/api';
import { normalizeTags, parseTagInput, tagBadgeStyle } from '../../utils/tags';

const props = defineProps<{
  open: boolean;
  node: NodeSummary | null;
  allTagStats: { name: string; count: number }[];
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'save', payload: { id: number; tags: string[] }): void;
}>();

const tags = ref<string[]>([]);
const draft = ref('');

watch(
  [() => props.open, () => props.node?.id],
  ([isOpen]) => {
    if (!isOpen || !props.node) return;
    tags.value = normalizeTags(props.node.tags);
    draft.value = '';
  },
  { immediate: true }
);

function addDraft() {
  const added = parseTagInput(draft.value);
  if (added.length > 0) {
    tags.value = normalizeTags([...tags.value, ...added]);
  }
  draft.value = '';
}

function toggleTag(tag: string) {
  if (tags.value.includes(tag)) {
    tags.value = tags.value.filter((t) => t !== tag);
  } else {
    tags.value = normalizeTags([...tags.value, tag]);
  }
}

function submit() {
  if (!props.node) return;
  addDraft();
  emit('save', {
    id: props.node.id,
    tags: normalizeTags(tags.value),
  });
}
</script>

<template>
  <div
    v-if="open && node"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
    @click.self="emit('close')"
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
                node.kind === 'parallel'
                  ? 'bg-violet-100 text-violet-700'
                  : 'bg-slate-100 text-slate-600'
              "
            >
              {{
                node.parentId === null
                  ? '大章节'
                  : node.kind === 'parallel'
                    ? '并行子章节'
                    : '子章节'
              }}
            </span>
          </div>
          <p class="mt-0.5 truncate text-xs text-slate-500">{{ node.title }}</p>
        </div>
        <button type="button" class="text-slate-400 hover:text-slate-600" @click="emit('close')">
          <X class="h-4 w-4" />
        </button>
      </div>

      <form class="space-y-3.5" @submit.prevent="submit">
        <div>
          <div class="mb-1.5 text-xs font-medium text-slate-700">当前标签</div>
          <div v-if="tags.length > 0" class="flex flex-wrap gap-1.5">
            <span
              v-for="tag in tags"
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
              v-model="draft"
              type="text"
              autofocus
              placeholder="输入新标签名，按回车添加（支持逗号分隔多个）"
              class="min-w-0 flex-1 rounded-md border border-slate-300 px-3 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
              @keydown.enter.prevent="addDraft"
            />
            <button
              type="button"
              class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
              @click="addDraft"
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
              :class="tagBadgeStyle(item.name, tags.includes(item.name))"
              @click="toggleTag(item.name)"
            >
              <Check v-if="tags.includes(item.name)" class="h-3 w-3" />
              <span>{{ item.name }}</span>
              <span class="text-[10px] opacity-75">{{ item.count }}</span>
            </button>
          </div>
        </div>

        <div class="flex justify-end gap-2 pt-1">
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
            保存标签
          </button>
        </div>
      </form>
    </div>
  </div>
</template>
