<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import {
  ChevronLeft,
  ChevronRight,
  Image as ImageIcon,
  Loader2,
  Maximize2,
  RotateCcw,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-vue-next';
import type { FragmentImageDto } from '../types/api';

const props = defineProps<{
  images: FragmentImageDto[];
  loading: boolean;
  error?: string | null;
  chapterTitle?: string;
}>();

const lightboxIndex = ref<number | null>(null);
const zoom = ref(1);

const activeImage = computed(() =>
  lightboxIndex.value !== null ? (props.images[lightboxIndex.value] ?? null) : null
);

watch(
  () => props.images,
  (list) => {
    if (lightboxIndex.value !== null && lightboxIndex.value >= list.length) {
      closeLightbox();
    }
  }
);

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function formatBadge(fmt: string): string {
  if (fmt === 'emf') return 'EMF → PNG';
  return fmt.toUpperCase();
}

function sourceLabel(kind: string): string {
  if (kind === 'shape_base') return '组合图底图';
  if (kind === 'shape_inline') return '标注框内图标';
  return '内嵌图片';
}

function openLightbox(idx: number) {
  lightboxIndex.value = idx;
  zoom.value = 1;
  window.addEventListener('keydown', onKeyDown);
}

function closeLightbox() {
  lightboxIndex.value = null;
  zoom.value = 1;
  window.removeEventListener('keydown', onKeyDown);
}

function stepImage(delta: number) {
  if (lightboxIndex.value === null || props.images.length === 0) return;
  const next = (lightboxIndex.value + delta + props.images.length) % props.images.length;
  lightboxIndex.value = next;
  zoom.value = 1;
}

function adjustZoom(delta: number) {
  zoom.value = Math.min(4, Math.max(0.25, Math.round((zoom.value + delta) * 100) / 100));
}

function onLightboxWheel(e: WheelEvent) {
  e.preventDefault();
  adjustZoom(e.deltaY < 0 ? 0.2 : -0.2);
}

function onKeyDown(e: KeyboardEvent) {
  if (lightboxIndex.value === null) return;
  if (e.key === 'Escape') {
    e.preventDefault();
    closeLightbox();
  } else if (e.key === 'ArrowLeft') {
    e.preventDefault();
    stepImage(-1);
  } else if (e.key === 'ArrowRight') {
    e.preventDefault();
    stepImage(1);
  } else if (e.key === '+' || e.key === '=') {
    e.preventDefault();
    adjustZoom(0.25);
  } else if (e.key === '-') {
    e.preventDefault();
    adjustZoom(-0.25);
  } else if (e.key === '0') {
    e.preventDefault();
    zoom.value = 1;
  }
}

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeyDown);
});
</script>

<template>
  <div class="space-y-3">
    <!-- Loading State -->
    <div
      v-if="loading"
      class="flex flex-col items-center justify-center rounded-xl border border-slate-200 bg-white py-16 text-xs text-slate-400"
    >
      <Loader2 class="mb-2.5 h-6 w-6 animate-spin text-blue-500" />
      正在从 RTF 原稿提取本章图片...
    </div>

    <!-- Error State -->
    <div
      v-else-if="error"
      class="rounded-xl border border-rose-200 bg-rose-50 p-6 text-center text-xs text-rose-700"
    >
      图片提取失败：{{ error }}
    </div>

    <!-- Empty State -->
    <div
      v-else-if="images.length === 0"
      class="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-300 bg-white py-16 text-center text-xs text-slate-400"
    >
      <ImageIcon class="mb-2.5 h-10 w-10 text-slate-300" />
      <p class="font-medium text-slate-600">当前章节未检测到内嵌图片</p>
      <p class="mt-1 text-[11px]">支持从已入库的 RTF 原稿直接提取 PNG、JPEG 及 EMF 矢量底图（无需重新入库）</p>
    </div>

    <!-- Gallery Grid -->
    <template v-else>
      <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-blue-100 bg-blue-50/70 px-3.5 py-2 text-xs text-blue-900">
        <span>
          从 RTF 原稿提取到 <strong>{{ images.length }}</strong> 张底图（暂不含组合图引线与序号标注）；点击任意图片可放大查看与滚轮缩放。
        </span>
      </div>

      <div class="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-3">
        <button
          v-for="(img, idx) in images"
          :key="`${img.index}-${img.hash}`"
          type="button"
          class="group flex flex-col overflow-hidden rounded-xl border border-slate-200 bg-white text-left shadow-2xs transition-all hover:border-blue-400 hover:shadow-md focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
          @click="openLightbox(idx)"
        >
          <!-- Thumbnail Container -->
          <div class="relative flex h-44 w-full items-center justify-center overflow-hidden bg-slate-50 p-3">
            <img
              :src="img.dataUrl"
              :alt="`图片 #${img.index}`"
              loading="lazy"
              class="max-h-full max-w-full object-contain transition-transform duration-200 group-hover:scale-[1.03]"
            />
            <span class="absolute left-2 top-2 rounded bg-slate-900/75 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-white">
              #{{ img.index }}
            </span>
            <span class="absolute right-2 top-2 hidden items-center gap-1 rounded bg-blue-600/90 px-1.5 py-0.5 text-[10px] font-medium text-white group-hover:inline-flex">
              <Maximize2 class="h-2.5 w-2.5" />
              放大
            </span>
          </div>

          <!-- Metadata Footer -->
          <div class="flex flex-col gap-1 border-t border-slate-100 px-3 py-2 text-[11px]">
            <div class="flex items-center justify-between gap-1.5">
              <span
                class="rounded px-1.5 py-0.2 text-[10px] font-medium"
                :class="
                  img.sourceKind === 'shape_base'
                    ? 'bg-indigo-50 text-indigo-700 ring-1 ring-indigo-200/70'
                    : img.sourceKind === 'shape_inline'
                      ? 'bg-violet-50 text-violet-700 ring-1 ring-violet-200/70'
                      : 'bg-slate-100 text-slate-600'
                "
              >
                {{ sourceLabel(img.sourceKind) }}
              </span>
              <span class="rounded bg-slate-100 px-1.5 py-0.2 font-mono text-[10px] text-slate-500">
                {{ formatBadge(img.originalFormat) }}
              </span>
            </div>
            <div class="flex items-center justify-between text-[10px] text-slate-400">
              <span class="font-mono">
                {{ img.width && img.height ? `${img.width} × ${img.height}` : '尺寸未知' }}
              </span>
              <span class="font-mono">{{ formatBytes(img.bytesLen) }}</span>
            </div>
          </div>
        </button>
      </div>
    </template>

    <!-- Full-Screen Lightbox Modal -->
    <Teleport to="body">
      <div
        v-if="activeImage && lightboxIndex !== null"
        class="fixed inset-0 z-[70] flex flex-col bg-slate-950/90 text-white backdrop-blur-xs"
        @click.self="closeLightbox"
      >
        <!-- Top Lightbox Toolbar -->
        <div class="flex flex-wrap items-center justify-between gap-2 border-b border-white/10 bg-slate-900/80 px-4 py-2.5 text-xs">
          <div class="flex min-w-0 items-center gap-2">
            <span class="rounded bg-blue-600 px-2 py-0.5 font-mono text-[11px] font-semibold">
              {{ lightboxIndex + 1 }} / {{ images.length }}
            </span>
            <span v-if="chapterTitle" class="truncate font-medium text-slate-200">{{ chapterTitle }}</span>
            <span class="rounded bg-white/10 px-1.5 py-0.5 text-[10px] text-slate-300">
              {{ sourceLabel(activeImage.sourceKind) }}
            </span>
            <span class="rounded bg-white/10 px-1.5 py-0.5 font-mono text-[10px] text-slate-300">
              {{ formatBadge(activeImage.originalFormat) }}
              <template v-if="activeImage.width && activeImage.height">
                · {{ activeImage.width }} × {{ activeImage.height }}
              </template>
              · {{ formatBytes(activeImage.bytesLen) }}
            </span>
          </div>

          <div class="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              class="rounded p-1.5 text-slate-300 hover:bg-white/10 hover:text-white"
              title="缩小 (-)"
              @click="adjustZoom(-0.25)"
            >
              <ZoomOut class="h-4 w-4" />
            </button>
            <span class="min-w-[3.2rem] text-center font-mono text-[11px] text-slate-200">
              {{ Math.round(zoom * 100) }}%
            </span>
            <button
              type="button"
              class="rounded p-1.5 text-slate-300 hover:bg-white/10 hover:text-white"
              title="放大 (+)"
              @click="adjustZoom(0.25)"
            >
              <ZoomIn class="h-4 w-4" />
            </button>
            <button
              type="button"
              class="rounded p-1.5 text-slate-300 hover:bg-white/10 hover:text-white"
              title="重置缩放 (0)"
              @click="zoom = 1"
            >
              <RotateCcw class="h-3.5 w-3.5" />
            </button>
            <div class="mx-1 h-4 w-px bg-white/15" />
            <button
              type="button"
              class="rounded p-1.5 text-slate-300 hover:bg-rose-500/80 hover:text-white"
              title="关闭 (Esc)"
              @click="closeLightbox"
            >
              <X class="h-4 w-4" />
            </button>
          </div>
        </div>

        <!-- Center Stage -->
        <div
          class="relative flex min-h-0 flex-1 items-center justify-center overflow-auto p-6"
          @wheel="onLightboxWheel"
          @click.self="closeLightbox"
        >
          <button
            v-if="images.length > 1"
            type="button"
            class="fixed left-4 top-1/2 z-10 -translate-y-1/2 rounded-full bg-slate-900/75 p-2.5 text-white ring-1 ring-white/20 transition hover:bg-blue-600"
            title="上一张 (←)"
            @click.stop="stepImage(-1)"
          >
            <ChevronLeft class="h-5 w-5" />
          </button>

          <div
            class="flex items-center justify-center rounded-lg bg-white p-3 shadow-2xl transition-transform duration-150"
            :style="{ transform: `scale(${zoom})`, transformOrigin: 'center center' }"
          >
            <img
              :src="activeImage.dataUrl"
              :alt="`图片 #${activeImage.index}`"
              class="max-h-[76vh] max-w-[82vw] object-contain select-none"
              draggable="false"
            />
          </div>

          <button
            v-if="images.length > 1"
            type="button"
            class="fixed right-4 top-1/2 z-10 -translate-y-1/2 rounded-full bg-slate-900/75 p-2.5 text-white ring-1 ring-white/20 transition hover:bg-blue-600"
            title="下一张 (→)"
            @click.stop="stepImage(1)"
          >
            <ChevronRight class="h-5 w-5" />
          </button>
        </div>

        <!-- Bottom Hint -->
        <div class="border-t border-white/10 bg-slate-900/80 px-4 py-1.5 text-center text-[11px] text-slate-400">
          滚轮缩放 · 键盘 ← / → 切换图片 · 0 重置比例 · Esc 关闭
        </div>
      </div>
    </Teleport>
  </div>
</template>
