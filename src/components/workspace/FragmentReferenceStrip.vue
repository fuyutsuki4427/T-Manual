<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { Eye, Image as ImageIcon, Maximize2, X } from 'lucide-vue-next';
import type { FragmentImageDto } from '../../types/api';

const props = defineProps<{
  hasReferenceImages: boolean;
  hasReferenceHtml: boolean;
  referenceMode: 'images' | 'html';
  referenceHeight: 'sm' | 'md' | 'lg';
  hasLoadedCurrentImages: boolean;
  currentChapterImages: FragmentImageDto[];
  loadingChapterImages: boolean;
  chapterImagesError: string | null;
  hasPreviewHtml: boolean;
  safeHtmlSrcDoc: string;
  resetKey?: string | number | null;
}>();

const emit = defineEmits<{
  (e: 'update:referenceMode', mode: 'images' | 'html'): void;
  (e: 'update:referenceHeight', height: 'sm' | 'md' | 'lg'): void;
  (e: 'close'): void;
}>();

const zoomedImage = ref<FragmentImageDto | null>(null);

const referenceHeightClass = computed(() => {
  if (props.referenceHeight === 'sm') return 'h-48';
  if (props.referenceHeight === 'lg') return 'h-96';
  return 'h-64';
});

watch(
  () => props.resetKey,
  () => {
    zoomedImage.value = null;
  }
);

function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape' && zoomedImage.value) {
    zoomedImage.value = null;
  }
}

window.addEventListener('keydown', onKeyDown);
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeyDown);
});
</script>

<template>
  <div class="shrink-0 border-b border-indigo-200 bg-indigo-50/35 px-4 py-2.5">
    <div class="mx-auto max-w-5xl">
      <div class="mb-2 flex flex-wrap items-center justify-between gap-2 text-xs">
        <div class="flex items-center gap-1.5">
          <button
            v-if="hasReferenceImages"
            type="button"
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors"
            :class="
              referenceMode === 'images'
                ? 'bg-indigo-600 text-white shadow-xs'
                : 'bg-white text-slate-600 ring-1 ring-slate-200 hover:bg-slate-50'
            "
            @click="emit('update:referenceMode', 'images')"
          >
            <ImageIcon class="h-3 w-3" />
            本章原图
            <span v-if="hasLoadedCurrentImages" class="opacity-85">({{ currentChapterImages.length }})</span>
          </button>
          <button
            v-if="hasReferenceHtml"
            type="button"
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors"
            :class="
              referenceMode === 'html'
                ? 'bg-indigo-600 text-white shadow-xs'
                : 'bg-white text-slate-600 ring-1 ring-slate-200 hover:bg-slate-50'
            "
            @click="emit('update:referenceMode', 'html')"
          >
            <Eye class="h-3 w-3" />
            图文视觉预览
          </button>
          <span class="hidden text-[11px] text-slate-500 sm:inline">
            滚动下方表格或标注框时，对照区会保持固定在顶部
          </span>
        </div>

        <div class="flex items-center gap-1.5 text-[11px]">
          <span class="text-slate-400">高度</span>
          <div class="inline-flex rounded bg-white p-0.5 ring-1 ring-slate-200">
            <button
              v-for="opt in [
                { id: 'sm', label: '小' },
                { id: 'md', label: '中' },
                { id: 'lg', label: '大' },
              ] as const"
              :key="opt.id"
              type="button"
              class="rounded px-1.5 py-0.5 font-medium"
              :class="
                referenceHeight === opt.id
                  ? 'bg-indigo-100 text-indigo-700'
                  : 'text-slate-500 hover:text-slate-800'
              "
              @click="emit('update:referenceHeight', opt.id)"
            >
              {{ opt.label }}
            </button>
          </div>
          <button
            type="button"
            class="inline-flex items-center gap-0.5 rounded bg-white px-2 py-1 text-slate-500 ring-1 ring-slate-200 hover:bg-slate-50 hover:text-slate-800"
            @click="emit('close')"
          >
            <X class="h-3 w-3" />
            收起
          </button>
        </div>
      </div>

      <!-- Reference Mode: Chapter Images -->
      <div
        v-if="referenceMode === 'images'"
        class="overflow-auto rounded-lg border border-slate-200 bg-white p-2.5"
        :class="referenceHeightClass"
      >
        <div
          v-if="loadingChapterImages"
          class="flex h-full items-center justify-center text-xs text-slate-400"
        >
          正在提取本章内嵌图片...
        </div>
        <div
          v-else-if="chapterImagesError"
          class="flex h-full items-center justify-center text-xs text-rose-600"
        >
          提取原图失败：{{ chapterImagesError }}
        </div>
        <div
          v-else-if="currentChapterImages.length === 0"
          class="flex h-full flex-col items-center justify-center gap-1 text-xs text-slate-400"
        >
          <span>未提取到独立内嵌图片</span>
          <button
            v-if="hasReferenceHtml"
            type="button"
            class="text-indigo-600 underline hover:text-indigo-700"
            @click="emit('update:referenceMode', 'html')"
          >
            切换至图文视觉预览
          </button>
        </div>
        <div v-else class="flex h-full items-stretch gap-3 overflow-x-auto pb-1">
          <div
            v-for="img in currentChapterImages"
            :key="`${img.hash}-${img.index}`"
            class="group/refimg relative flex shrink-0 cursor-zoom-in flex-col overflow-hidden rounded-lg border border-slate-200 bg-slate-50/70 transition-all hover:border-indigo-400 hover:shadow-xs"
            title="点击放大查看细节"
            @click="zoomedImage = img"
          >
            <div class="flex min-h-0 flex-1 items-center justify-center bg-white p-1.5">
              <img
                :src="img.dataUrl"
                :alt="`图片 #${img.index + 1}`"
                class="max-h-full max-w-[360px] object-contain"
              />
            </div>
            <div class="flex items-center justify-between gap-2 border-t border-slate-100 bg-slate-50 px-2 py-1 text-[10px] text-slate-500">
              <span>图 #{{ img.index + 1 }}</span>
              <span v-if="img.width && img.height" class="font-mono">{{ img.width }}×{{ img.height }}</span>
              <span class="inline-flex items-center gap-0.5 text-indigo-600 opacity-75 group-hover/refimg:opacity-100">
                <Maximize2 class="h-2.5 w-2.5" />
                放大
              </span>
            </div>
          </div>
        </div>
      </div>

      <!-- Reference Mode: HTML Visual Preview -->
      <div
        v-else
        class="overflow-hidden rounded-lg border border-slate-200 bg-white"
        :class="referenceHeightClass"
      >
        <iframe
          v-if="hasPreviewHtml"
          sandbox=""
          :srcdoc="safeHtmlSrcDoc"
          class="h-full w-full bg-white"
          title="标变量对照图文预览"
        />
        <div
          v-else
          class="flex h-full items-center justify-center text-xs text-slate-400"
        >
          该章节未包含 HTML 预览缓存
        </div>
      </div>
    </div>
  </div>

  <!-- Reference Image Zoom Lightbox -->
  <div
    v-if="zoomedImage"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 p-6"
    @click.self="zoomedImage = null"
  >
    <div class="relative flex max-h-[90vh] max-w-[92vw] flex-col overflow-hidden rounded-xl bg-white shadow-2xl">
      <div class="flex items-center justify-between gap-4 border-b border-slate-200 bg-slate-50 px-4 py-2.5 text-xs">
        <span class="font-semibold text-slate-800">
          图 #{{ zoomedImage.index + 1 }}
          <span v-if="zoomedImage.width && zoomedImage.height" class="ml-1 font-mono font-normal text-slate-500">
            ({{ zoomedImage.width }}×{{ zoomedImage.height }})
          </span>
        </span>
        <button
          type="button"
          class="inline-flex items-center gap-1 rounded border border-slate-200 bg-white px-2 py-1 text-slate-600 hover:bg-slate-100"
          @click="zoomedImage = null"
        >
          <X class="h-3.5 w-3.5" />
          关闭 (Esc)
        </button>
      </div>
      <div class="overflow-auto bg-slate-100 p-4">
        <img
          :src="zoomedImage.dataUrl"
          :alt="`图片 #${zoomedImage.index + 1}`"
          class="mx-auto max-h-[78vh] max-w-full rounded bg-white object-contain shadow-xs"
        />
      </div>
    </div>
  </div>
</template>
