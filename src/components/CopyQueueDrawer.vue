<script setup lang="ts">
import { computed } from 'vue';
import {
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  ClipboardCopy,
  Trash2,
  X,
} from 'lucide-vue-next';
import type { CopyQueueItem } from '../types/api';
import { getPlatformTheme } from '../utils/platforms';

const props = defineProps<{
  open: boolean;
  items: CopyQueueItem[];
  currentIndex: number;
  presetName: string;
  copying: boolean;
  activeLangName?: string;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'select-index', index: number): void;
  (e: 'copy-current'): void;
  (e: 'copy-and-next'): void;
  (e: 'remove-item', index: number): void;
  (e: 'clear'): void;
}>();

const completedCount = computed(() => props.items.filter((i) => i.copied).length);
const currentItem = computed(() => props.items[props.currentIndex] ?? null);
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-y-0 right-0 z-40 flex w-96 flex-col border-l border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <div class="flex items-center justify-between border-b border-slate-200 px-4 py-3">
      <div>
        <div class="flex items-center gap-1.5">
          <h3 class="text-sm font-semibold text-slate-900">按序复制队列</h3>
          <span
            v-if="activeLangName"
            class="rounded bg-blue-50 px-1.5 py-0.5 text-[10px] font-semibold text-blue-700 ring-1 ring-blue-200"
          >
            {{ activeLangName }}
          </span>
        </div>
        <p class="text-[11px] text-slate-500">
          当前机型：{{ presetName }} · 进度 {{ completedCount }} / {{ items.length }}
        </p>
      </div>
      <button
        type="button"
        class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
        @click="emit('close')"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <!-- Tip -->
    <div class="border-b border-blue-100 bg-blue-50/60 px-4 py-2 text-[11px] text-blue-800 leading-relaxed">
      按顺序点「复制当前」后回 WPS 按 <kbd class="rounded bg-white px-1 py-0.5 font-mono shadow-xs">Ctrl+V</kbd>，由 WPS 自动融合每章字体、表格与编号样式，100% 避免跨文档样式冲突。
    </div>

    <!-- Queue List -->
    <div class="flex-1 overflow-y-auto p-3 space-y-1.5">
      <div
        v-if="items.length === 0"
        class="py-16 text-center text-xs text-slate-400"
      >
        队列为空。请在左侧目录点「多选」勾选章节，或在右侧面板点「加入复制队列」。
      </div>
      <div
        v-for="(item, idx) in items"
        :key="`${item.nodeId}-${idx}`"
        class="flex items-center gap-2 rounded-lg border px-3 py-2 text-xs transition-colors cursor-pointer"
        :class="
          idx === currentIndex
            ? 'border-blue-400 bg-blue-50/80 text-blue-950'
            : item.copied
              ? 'border-emerald-200 bg-emerald-50/40 text-slate-600'
              : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'
        "
        @click="emit('select-index', idx)"
      >
        <span class="w-6 shrink-0 font-mono text-[11px] text-slate-400">
          {{ idx + 1 }}/{{ items.length }}
        </span>
        <CheckCircle2
          v-if="item.copied"
          class="h-4 w-4 shrink-0 text-emerald-600"
        />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-1.5">
            <span
              v-if="item.platformName"
              class="inline-flex shrink-0 items-center gap-1 rounded px-1 py-0 text-[9.5px] font-semibold ring-1"
              :class="getPlatformTheme(item.platformColor).softSurface"
            >
              <span class="h-1.5 w-1.5 rounded-full" :class="getPlatformTheme(item.platformColor).dot" />
              {{ item.platformName }}
            </span>
            <span class="truncate font-medium">{{ item.title }}</span>
          </div>
          <div v-if="item.conditionNote" class="truncate text-[10px] text-slate-400">
            {{ item.conditionNote }}
          </div>
        </div>
        <button
          type="button"
          class="rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
          title="移出队列"
          @click.stop="emit('remove-item', idx)"
        >
          <Trash2 class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    <!-- Action Bar -->
    <div class="border-t border-slate-200 bg-slate-50 p-3 space-y-2">
      <div class="flex items-center gap-2">
        <button
          type="button"
          class="flex-1 inline-flex items-center justify-center gap-1.5 rounded-md bg-blue-600 px-3 py-2 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-40"
          :disabled="!currentItem || copying"
          @click="emit('copy-current')"
        >
          <ClipboardCopy class="h-3.5 w-3.5" />
          复制当前章节
        </button>
        <button
          type="button"
          class="flex-1 inline-flex items-center justify-center gap-1 rounded-md bg-emerald-600 px-3 py-2 text-xs font-medium text-white hover:bg-emerald-700 disabled:opacity-40"
          :disabled="!currentItem || copying"
          @click="emit('copy-and-next')"
        >
          复制并下一章
          <ChevronRight class="h-3.5 w-3.5" />
        </button>
      </div>
      <div class="flex items-center justify-between text-xs">
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="inline-flex items-center gap-0.5 rounded border border-slate-200 bg-white px-2 py-1 text-slate-600 hover:bg-slate-100 disabled:opacity-40"
            :disabled="currentIndex <= 0"
            @click="emit('select-index', currentIndex - 1)"
          >
            <ChevronLeft class="h-3.5 w-3.5" />
            上一章
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-0.5 rounded border border-slate-200 bg-white px-2 py-1 text-slate-600 hover:bg-slate-100 disabled:opacity-40"
            :disabled="currentIndex >= items.length - 1"
            @click="emit('select-index', currentIndex + 1)"
          >
            跳过
            <ChevronRight class="h-3.5 w-3.5" />
          </button>
        </div>
        <button
          type="button"
          class="text-slate-400 hover:text-rose-600 disabled:opacity-40"
          :disabled="items.length === 0"
          @click="emit('clear')"
        >
          清空队列
        </button>
      </div>
    </div>
  </div>
</template>
