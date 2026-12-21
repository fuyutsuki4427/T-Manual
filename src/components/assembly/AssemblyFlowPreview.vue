<script setup lang="ts">
import { BookOpen, Loader2 } from 'lucide-vue-next';
import type { ManualAssemblyPreviewResult } from '../../types/api';

defineProps<{
  orderedCheckedCount: number;
  checkedTwoColumnCount: number;
  loadingAssemblyPreview: boolean;
  assemblyPreview: ManualAssemblyPreviewResult | null;
  flowSubView: 'html' | 'text';
  wordPageLayoutSummary: string;
  flowHtmlLoadingCount: number;
  combinedFlowHtmlDoc: string;
}>();

const emit = defineEmits<{
  (e: 'scroll-to-chapter', nodeId: number): void;
  (e: 'focus-single', nodeId: number): void;
  (e: 'remove-chapter', nodeId: number): void;
}>();
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col overflow-hidden p-4">
    <div
      v-if="orderedCheckedCount === 0"
      class="mx-auto my-auto max-w-md rounded-2xl border-2 border-dashed border-slate-300 bg-white p-10 text-center"
    >
      <BookOpen class="mx-auto mb-3 h-10 w-10 text-slate-300" />
      <p class="text-sm font-semibold text-slate-700">尚未勾选要组装的章节</p>
      <p class="mt-1.5 text-xs leading-relaxed text-slate-400">
        在左侧勾选常规章节与并行备选分支，或点击「恢复上次勾选」/「全选常规章」，这里就会实时连贯预览整份说明书。
      </p>
    </div>

    <div
      v-else-if="loadingAssemblyPreview && !assemblyPreview"
      class="flex flex-1 items-center justify-center text-xs text-slate-400"
    >
      <Loader2 class="mr-2 h-4 w-4 animate-spin text-blue-500" />
      正在生成整份说明书组装预览...
    </div>

    <!-- Full Flow: Combined Single Sandboxed Visual Document -->
    <div v-else-if="flowSubView === 'html'" class="flex min-h-0 flex-1 flex-col gap-2">
      <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-blue-100 bg-blue-50/70 px-3 py-1.5 text-[11px] text-blue-800">
        <span>
          已按 <strong>{{ wordPageLayoutSummary }}</strong> 拼合 <strong>{{ orderedCheckedCount }}</strong> 章
          <template v-if="checkedTwoColumnCount > 0">
            （含 <strong class="text-indigo-700">{{ checkedTwoColumnCount }}</strong> 章两栏近似预览，精确分页以 WPS/Word 导出为准）
          </template>
          <template v-else>（点上方目录标签可快速跳转）</template>
        </span>
        <span v-if="flowHtmlLoadingCount > 0" class="inline-flex shrink-0 items-center gap-1 text-blue-600">
          <Loader2 class="h-3 w-3 animate-spin" />
          正在加载 {{ flowHtmlLoadingCount }} 章图文...
        </span>
      </div>

      <iframe
        sandbox=""
        :srcdoc="combinedFlowHtmlDoc"
        class="min-h-0 w-full flex-1 rounded-xl border border-slate-200 bg-white shadow-xs"
        title="整份组装说明书图文视觉流预览"
      />
    </div>

    <!-- Full Flow: Continuous Replaced Text Stream -->
    <div v-else-if="assemblyPreview" class="flex min-h-0 flex-1 flex-col gap-2.5 overflow-hidden">
      <!-- Outline Quick Jump Strip -->
      <div class="flex max-h-20 flex-wrap gap-1.5 overflow-y-auto rounded-lg border border-slate-200 bg-white p-2">
        <button
          v-for="(ch, idx) in assemblyPreview.chapters"
          :key="ch.nodeId"
          type="button"
          class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] transition-colors"
          :class="
            ch.conflicts.length > 0
              ? 'bg-rose-100 text-rose-800 hover:bg-rose-200'
              : ch.unresolvedBindings.length > 0
                ? 'bg-amber-100 text-amber-800 hover:bg-amber-200'
                : ch.kind === 'parallel'
                  ? 'bg-violet-100 text-violet-800 hover:bg-violet-200'
                  : 'bg-slate-100 text-slate-700 hover:bg-blue-100 hover:text-blue-800'
          "
          @click="emit('scroll-to-chapter', ch.nodeId)"
        >
          <span class="font-mono text-[10px] opacity-70">{{ idx + 1 }}</span>
          <span class="max-w-[140px] truncate">{{ ch.title }}</span>
        </button>
      </div>

      <!-- Continuous Chapters Stack -->
      <div class="flex-1 overflow-y-auto space-y-3 pr-0.5">
        <section
          v-for="(ch, idx) in assemblyPreview.chapters"
          :id="`asm-flow-text-${ch.nodeId}`"
          :key="ch.nodeId"
          class="rounded-xl border bg-white shadow-xs overflow-hidden"
          :class="
            ch.conflicts.length > 0
              ? 'border-rose-300'
              : ch.unresolvedBindings.length > 0
                ? 'border-amber-300'
                : ch.kind === 'parallel'
                  ? 'border-violet-200'
                  : 'border-slate-200'
          "
        >
          <div class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-100 bg-slate-50/90 px-4 py-2">
            <div class="flex min-w-0 items-center gap-2">
              <span class="rounded bg-blue-100 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-blue-700">
                #{{ idx + 1 }}
              </span>
              <span
                v-if="ch.kind === 'parallel'"
                class="rounded bg-violet-100 px-1.5 py-0.5 text-[10px] font-medium text-violet-700"
              >
                并行
              </span>
              <span class="truncate text-xs font-semibold text-slate-900">{{ ch.title }}</span>
              <span
                v-if="ch.replacedCount > 0"
                class="rounded bg-emerald-100 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700"
              >
                替换 {{ ch.replacedCount }} 处
              </span>
            </div>

            <div class="flex shrink-0 items-center gap-1.5 text-[11px]">
              <button
                type="button"
                class="rounded border border-slate-200 bg-white px-2 py-0.5 text-slate-600 hover:bg-slate-100"
                @click="emit('focus-single', ch.nodeId)"
              >
                单章视图
              </button>
              <button
                type="button"
                class="rounded border border-slate-200 bg-white px-2 py-0.5 text-slate-500 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
                @click="emit('remove-chapter', ch.nodeId)"
              >
                移出
              </button>
            </div>
          </div>

          <div class="divide-y divide-slate-100">
            <div
              v-for="seg in ch.segmentPreviews"
              :key="seg.segmentId"
              class="flex items-start gap-3 px-4 py-2 text-sm"
              :class="seg.changedCount > 0 ? 'bg-emerald-50/45' : ''"
            >
              <span
                class="mt-0.5 min-w-[5.25rem] shrink-0 whitespace-nowrap rounded px-1.5 py-0.5 text-center text-[10px] font-medium"
                :class="
                  seg.kind === 'shape_text'
                    ? 'bg-indigo-50 text-indigo-700'
                    : seg.kind === 'table_cell'
                      ? 'bg-teal-50 text-teal-700'
                      : 'bg-slate-100 text-slate-500'
                "
              >
                {{ seg.label }}
              </span>
              <div class="min-w-0 flex-1 whitespace-pre-wrap break-words leading-relaxed">
                <span :class="seg.changedCount > 0 ? 'font-medium text-emerald-900' : 'text-slate-800'">
                  {{ seg.renderedText }}
                </span>
                <div v-if="seg.changedCount > 0" class="text-[11px] text-slate-400 line-through">
                  原文：{{ seg.originalText }}
                </div>
              </div>
            </div>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>
