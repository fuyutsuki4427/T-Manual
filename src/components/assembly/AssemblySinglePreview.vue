<script setup lang="ts">
import { Columns2, Eye, Layers, Loader2, Sparkles } from 'lucide-vue-next';
import type {
  FragmentDetail,
  FragmentImageDto,
  LayoutColumns,
  NodeSummary,
  RenderPreviewResult,
  SegmentPreviewDto,
} from '../../types/api';
import FragmentImageGallery from '../FragmentImageGallery.vue';

defineProps<{
  focusedNode: NodeSummary | null;
  focusedFragment: FragmentDetail | null;
  focusedRenderPreview: RenderPreviewResult | null;
  focusedChangedSegments: SegmentPreviewDto[];
  focusedImages: FragmentImageDto[];
  focusedLayoutColumns: LayoutColumns;
  singleSubView: 'html' | 'text' | 'images';
  singleHtmlSrcDoc: string;
  wordPageLayoutSummary: string;
  loadingFragment: boolean;
  loadingImages: boolean;
  imageError?: string | null;
  loadingFocusedPreview: boolean;
}>();

const emit = defineEmits<{
  (e: 'update:singleSubView', view: 'html' | 'text' | 'images'): void;
  (e: 'update-columns', cols: LayoutColumns): void;
}>();
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col overflow-hidden p-4">
    <div
      v-if="!focusedNode"
      class="flex flex-1 flex-col items-center justify-center text-center text-xs text-slate-400"
    >
      <Eye class="mb-2 h-10 w-10 text-slate-300" />
      点击左侧任意章节或并行备选项，在这里实时预览图文和变量替换效果
    </div>

    <div
      v-else-if="!focusedNode.hasFragment"
      class="mx-auto my-auto max-w-md rounded-xl border border-dashed border-slate-300 bg-white p-8 text-center"
    >
      <Layers class="mx-auto mb-2.5 h-9 w-9 text-slate-300" />
      <p class="text-sm font-medium text-slate-700">「{{ focusedNode.title }}」是分组容器节点</p>
      <p class="mt-1 text-xs text-slate-400">
        此节点本身未录入正文片段，可点击其下方的子章节或上方并行快速切换栏预览具体内容。
      </p>
    </div>

    <!-- Single: Visual HTML Sub-view -->
    <div v-else-if="singleSubView === 'html'" class="flex min-h-0 flex-1 flex-col gap-2.5">
      <!-- Page Layout & Per-Chapter Column Bar -->
      <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-[11px] text-slate-600">
        <span class="truncate" :title="wordPageLayoutSummary">
          版面预览：<strong>{{ wordPageLayoutSummary }}</strong>
          <span v-if="focusedLayoutColumns === 2" class="ml-1 text-indigo-700">（两栏流式近似预览）</span>
        </span>
        <div class="inline-flex shrink-0 items-center gap-1 rounded-md bg-slate-100 p-0.5">
          <span class="px-1.5 text-[10px] font-medium text-slate-500">本章分栏</span>
          <button
            type="button"
            class="rounded px-2 py-0.5 text-[11px] font-medium transition-colors"
            :class="
              focusedLayoutColumns === 1
                ? 'bg-white text-blue-700 shadow-2xs'
                : 'text-slate-600 hover:text-slate-900'
            "
            @click="emit('update-columns', 1)"
          >
            单栏
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium transition-colors"
            :class="
              focusedLayoutColumns === 2
                ? 'bg-indigo-600 text-white shadow-2xs'
                : 'text-slate-600 hover:text-slate-900'
            "
            @click="emit('update-columns', 2)"
          >
            <Columns2 class="h-3 w-3" />
            两栏
          </button>
        </div>
      </div>

      <!-- Live Variable Replacement Banner above HTML preview -->
      <div
        v-if="focusedRenderPreview && focusedRenderPreview.replacedCount > 0"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-emerald-200 bg-emerald-50/70 px-3 py-1.5 text-[11px] text-emerald-900"
      >
        <span class="inline-flex items-center gap-1.5 font-medium">
          <Sparkles class="h-3.5 w-3.5 shrink-0 text-emerald-600" />
          当前机型下本章将自动替换 <strong>{{ focusedRenderPreview.replacedCount }}</strong> 处变量
          <template v-if="focusedRenderPreview.shapeReplacedCount > 0">
            （含 {{ focusedRenderPreview.shapeReplacedCount }} 处组合图标注）
          </template>
        </span>
        <button
          type="button"
          class="shrink-0 font-medium text-emerald-700 underline hover:text-emerald-900"
          @click="emit('update:singleSubView', 'text')"
        >
          查看逐段替换明细 →
        </button>
      </div>

      <div
        v-if="loadingFragment"
        class="flex flex-1 items-center justify-center rounded-xl border border-slate-200 bg-white text-xs text-slate-400"
      >
        <Loader2 class="mr-2 h-4 w-4 animate-spin text-blue-500" />
        正在加载图文视觉预览...
      </div>

      <div
        v-else-if="!focusedFragment?.previewHtml"
        class="flex flex-1 flex-col items-center justify-center rounded-xl border border-slate-200 bg-white p-8 text-center text-xs text-slate-400"
      >
        <p>该章节入库时未携带 HTML 图文预览缓存，请切换到「变量替换对照」查看完整文本内容。</p>
        <button
          type="button"
          class="mt-3 rounded-md bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
          @click="emit('update:singleSubView', 'text')"
        >
          切换至变量替换对照
        </button>
      </div>

      <iframe
        v-else
        sandbox=""
        :srcdoc="singleHtmlSrcDoc"
        class="min-h-0 w-full flex-1 rounded-xl border border-slate-200 bg-white shadow-xs"
        title="单章图文视觉预览"
      />
    </div>

    <!-- Single: Chapter Images Gallery Sub-view -->
    <div v-else-if="singleSubView === 'images'" class="flex-1 overflow-y-auto pr-0.5">
      <FragmentImageGallery
        :images="focusedImages"
        :loading="loadingImages"
        :error="imageError"
        :chapter-title="focusedNode.title"
      />
    </div>

    <!-- Single: Replaced Text Sub-view -->
    <div v-else class="flex-1 overflow-y-auto space-y-3 pr-0.5">
      <div
        v-if="loadingFocusedPreview && !focusedRenderPreview"
        class="flex items-center justify-center py-16 text-xs text-slate-400"
      >
        <Loader2 class="mr-2 h-4 w-4 animate-spin text-blue-500" />
        正在计算变量替换预览...
      </div>

      <template v-else-if="focusedRenderPreview">
        <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs text-slate-600">
          <span>
            共 <strong>{{ focusedRenderPreview.segmentPreviews.length }}</strong> 段 ·
            预计替换 <strong class="text-emerald-700">{{ focusedRenderPreview.replacedCount }}</strong> 处
            <template v-if="focusedChangedSegments.length > 0">
              （{{ focusedChangedSegments.length }} 段有变化，已用绿色高亮）
            </template>
          </span>
          <span
            v-if="focusedRenderPreview.conflicts.length > 0"
            class="rounded bg-rose-100 px-2 py-0.5 font-medium text-rose-700"
          >
            存在 {{ focusedRenderPreview.conflicts.length }} 处重叠冲突
          </span>
          <span
            v-else-if="focusedRenderPreview.unresolvedBindings.length > 0"
            class="rounded bg-amber-100 px-2 py-0.5 font-medium text-amber-800"
          >
            存在 {{ focusedRenderPreview.unresolvedBindings.length }} 处失效/未匹配绑定
          </span>
        </div>

        <div class="rounded-xl border border-slate-200 bg-white divide-y divide-slate-100 shadow-xs">
          <div
            v-for="seg in focusedRenderPreview.segmentPreviews"
            :key="seg.segmentId"
            class="flex items-start gap-3 px-4 py-2.5"
            :class="seg.changedCount > 0 ? 'bg-emerald-50/45' : ''"
          >
            <span
              class="mt-0.5 min-w-[5.25rem] shrink-0 whitespace-nowrap rounded px-1.5 py-0.5 text-center text-[10px] font-medium"
              :class="
                seg.kind === 'shape_text'
                  ? 'bg-indigo-50 text-indigo-700 ring-1 ring-indigo-200/70'
                  : seg.kind === 'table_cell'
                    ? 'bg-teal-50 text-teal-700 ring-1 ring-teal-200/60'
                    : 'bg-slate-100 text-slate-500'
              "
            >
              {{ seg.label }}
            </span>
            <div class="min-w-0 flex-1 space-y-1">
              <div
                class="whitespace-pre-wrap break-words text-sm leading-relaxed"
                :class="seg.changedCount > 0 ? 'font-medium text-emerald-900' : 'text-slate-800'"
              >
                {{ seg.renderedText }}
              </div>
              <div
                v-if="seg.changedCount > 0"
                class="whitespace-pre-wrap break-words text-[11px] text-slate-400 line-through"
              >
                原文：{{ seg.originalText }}
              </div>
            </div>
          </div>
        </div>
      </template>
    </div>
  </div>
</template>
