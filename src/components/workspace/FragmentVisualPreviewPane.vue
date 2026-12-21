<script setup lang="ts">
import { Columns2 } from 'lucide-vue-next';
import type { LayoutColumns } from '../../types/api';

defineProps<{
  pageLayoutSummary: string;
  nodeLayoutColumns: LayoutColumns;
  hasPreviewHtml: boolean;
  safeHtmlSrcDoc: string;
}>();

const emit = defineEmits<{
  (e: 'update-columns', cols: LayoutColumns): void;
}>();
</script>

<template>
  <div class="mx-auto flex h-full max-w-5xl flex-col gap-3">
    <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-blue-100 bg-blue-50/70 px-3.5 py-2 text-xs text-blue-800">
      <div class="min-w-0 flex-1">
        <span class="font-medium">离线版面预览</span>
        <span class="mx-1.5 text-blue-300">|</span>
        <span>{{ pageLayoutSummary }}</span>
        <span class="ml-1.5 text-[11px] text-blue-700/80">
          {{ nodeLayoutColumns === 2 ? '（近似流式两栏预览，最终分页断点以 WPS/Word 导出为准）' : '（当前章节预设单栏）' }}
        </span>
      </div>
      <div class="inline-flex shrink-0 items-center gap-1 rounded-md bg-white/90 p-0.5 ring-1 ring-blue-200/80">
        <span class="px-1.5 text-[11px] font-medium text-slate-500">本章 Word 分栏</span>
        <button
          type="button"
          class="rounded px-2 py-0.5 text-[11px] font-medium transition-colors"
          :class="
            nodeLayoutColumns === 1
              ? 'bg-blue-600 text-white shadow-2xs'
              : 'text-slate-600 hover:bg-slate-100'
          "
          @click="emit('update-columns', 1)"
        >
          单栏
        </button>
        <button
          type="button"
          class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium transition-colors"
          :class="
            nodeLayoutColumns === 2
              ? 'bg-indigo-600 text-white shadow-2xs'
              : 'text-slate-600 hover:bg-slate-100'
          "
          @click="emit('update-columns', 2)"
        >
          <Columns2 class="h-3 w-3" />
          两栏
        </button>
      </div>
    </div>
    <div
      v-if="!hasPreviewHtml"
      class="flex flex-1 items-center justify-center rounded-xl border border-slate-200 bg-white p-10 text-xs text-slate-400"
    >
      此次从 WPS 复制的内容未包含 HTML 预览缓存（不影响原生 RTF 储存与高保真复制，可切至「本章图片」查看内嵌图片）。
    </div>
    <iframe
      v-else
      sandbox=""
      :srcdoc="safeHtmlSrcDoc"
      class="min-h-[520px] flex-1 w-full rounded-xl border border-slate-200 bg-white shadow-xs"
      title="离线图文视觉预览"
    />
  </div>
</template>
