<script setup lang="ts">
import { ref, watch } from 'vue';
import { Pencil, Tag, Trash2, X } from 'lucide-vue-next';
import { tagBadgeStyle } from '../../utils/tags';

const props = defineProps<{
  open: boolean;
  allTagStats: { name: string; count: number }[];
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'rename-tag', oldTag: string, newTag: string): void;
  (e: 'delete-tag', tag: string): void;
}>();

const renamingTag = ref<string | null>(null);
const renameTagDraft = ref('');

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      renamingTag.value = null;
      renameTagDraft.value = '';
    }
  }
);

watch(
  () => props.allTagStats,
  (stats) => {
    if (renamingTag.value && !stats.some((s) => s.name === renamingTag.value)) {
      renamingTag.value = null;
      renameTagDraft.value = '';
    }
  }
);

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
  emit('rename-tag', oldTag, newTag);
  renamingTag.value = null;
  renameTagDraft.value = '';
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
    @click.self="emit('close')"
  >
    <div class="w-full max-w-md rounded-xl bg-white p-5 shadow-xl ring-1 ring-slate-200">
      <div class="mb-3 flex items-center justify-between">
        <div class="flex items-center gap-1.5">
          <Tag class="h-4 w-4 text-blue-600" />
          <h3 class="text-base font-semibold text-slate-900">管理全部自定义标签</h3>
        </div>
        <button type="button" class="text-slate-400 hover:text-slate-600" @click="emit('close')">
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
          @click="emit('close')"
        >
          关闭
        </button>
      </div>
    </div>
  </div>
</template>
