<script setup lang="ts">
import { X } from 'lucide-vue-next';
import type { FragmentDetail } from '../../types/api';

defineProps<{
  defaultLangName: string;
  referenceFragment: FragmentDetail;
  langRefMode: 'text' | 'html';
  referenceHtmlSrcDoc: string;
}>();

const emit = defineEmits<{
  (e: 'update:langRefMode', mode: 'text' | 'html'): void;
  (e: 'close'): void;
}>();
</script>

<template>
  <div class="shrink-0 border-b border-amber-200 bg-amber-50/45 px-4 py-2.5">
    <div class="mx-auto max-w-5xl space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div class="flex items-center gap-2">
          <span class="rounded bg-amber-100 px-2 py-0.5 text-[11px] font-semibold text-amber-900">
            {{ defaultLangName }}参考原稿
          </span>
          <div class="inline-flex rounded-md bg-white p-0.5 text-[11px] ring-1 ring-amber-200">
            <button
              type="button"
              class="rounded px-2 py-0.5 font-medium transition-colors"
              :class="langRefMode === 'text' ? 'bg-amber-500 text-white' : 'text-slate-600 hover:text-slate-900'"
              @click="emit('update:langRefMode', 'text')"
            >
              正文与已标变量
            </button>
            <button
              v-if="referenceFragment.previewHtml"
              type="button"
              class="rounded px-2 py-0.5 font-medium transition-colors"
              :class="langRefMode === 'html' ? 'bg-amber-500 text-white' : 'text-slate-600 hover:text-slate-900'"
              @click="emit('update:langRefMode', 'html')"
            >
              排版预览
            </button>
          </div>
          <span
            v-if="referenceFragment.bindings.length > 0"
            class="text-[11px] text-amber-800/80"
          >
            原稿已标 {{ referenceFragment.bindings.length }} 个变量
          </span>
        </div>
        <button
          type="button"
          class="rounded p-1 text-amber-700 hover:bg-amber-100"
          title="收起对照面板"
          @click="emit('close')"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>

      <div
        v-if="langRefMode === 'text' || !referenceFragment.previewHtml"
        class="max-h-44 space-y-2 overflow-y-auto rounded-lg border border-amber-200/80 bg-white p-3 text-xs"
      >
        <div
          v-if="referenceFragment.bindings.length > 0"
          class="flex flex-wrap items-center gap-1 border-b border-slate-100 pb-2"
        >
          <span class="text-[10px] font-medium text-slate-400">原稿变量：</span>
          <span
            v-for="b in referenceFragment.bindings"
            :key="b.id"
            class="inline-flex items-center gap-1 rounded bg-blue-50 px-1.5 py-0.5 text-[10px] text-blue-800 ring-1 ring-blue-200/70"
            :title="`变量 ${b.variableKey} ← 原文「${b.sourceText}」`"
          >
            <span class="font-semibold">{{ b.variableLabel }}</span>
            <span class="text-blue-500">({{ b.sourceText }})</span>
          </span>
        </div>
        <pre class="whitespace-pre-wrap font-sans text-xs leading-relaxed text-slate-700">{{ referenceFragment.plainText }}</pre>
      </div>

      <div
        v-else
        class="h-48 overflow-hidden rounded-lg border border-amber-200/80 bg-white"
      >
        <iframe
          sandbox=""
          :srcdoc="referenceHtmlSrcDoc"
          class="h-full w-full bg-white"
          title="原稿排版参考预览"
        />
      </div>
    </div>
  </div>
</template>
