<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import {
  Check,
  ChevronLeft,
  ChevronRight,
  ClipboardCopy,
  ClipboardPaste,
  ImagePlus,
  Images,
  Loader2,
  Maximize2,
  RotateCcw,
  StickyNote,
  Trash2,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-vue-next';
import { formatError } from '../services/tauri';
import { useWorkspaceApi } from '../composables/useWorkspaceApi';
import type { ParallelImageDto } from '../types/api';

const IMAGE_FILE_RE = /\.(png|jpe?g|bmp|webp|gif)$/i;

const props = defineProps<{
  nodeId: number;
  chapterTitle: string;
  images: ParallelImageDto[];
  loading: boolean;
  active: boolean;
  error?: string | null;
}>();

const emit = defineEmits<{
  (e: 'images-added', payload: { nodeId: number; images: ParallelImageDto[] }): void;
  (e: 'image-deleted', payload: { nodeId: number; imageId: number }): void;
  (e: 'save-note', payload: {
    nodeId: number;
    imageId: number;
    note: string;
    done: (ok: boolean) => void;
  }): void;
  (e: 'reload-requested', nodeId: number): void;
  (e: 'notify', payload: { text: string; kind: 'success' | 'error' | 'info' }): void;
}>();

const workspaceApi = useWorkspaceApi();
const busy = ref(false);
const dragOver = ref(false);
const copiedId = ref<number | null>(null);
let copiedTimer: ReturnType<typeof setTimeout> | null = null;
let unlistenTauriDragDrop: (() => void) | null = null;
let disposed = false;

// Inline editable note drafts keyed by image id; dirtyNoteIds prevents external refreshes from wiping active edits
const noteDrafts = reactive<Record<number, string>>({});
const dirtyNoteIds = reactive(new Set<number>());
const inFlightNoteIds = reactive(new Set<number>());
const savedNoteId = ref<number | null>(null);
let savedNoteTimer: ReturnType<typeof setTimeout> | null = null;

// Lightbox state
const lightboxIndex = ref<number | null>(null);
const zoom = ref(1);

const activeImage = computed(() =>
  lightboxIndex.value !== null ? (props.images[lightboxIndex.value] ?? null) : null
);

watch(
  () => props.images,
  (list) => {
    const validIds = new Set<number>();
    for (const img of list) {
      validIds.add(img.id);
      if (!dirtyNoteIds.has(img.id)) {
        noteDrafts[img.id] = img.note;
      }
    }
    for (const key of Object.keys(noteDrafts)) {
      const id = Number(key);
      if (!validIds.has(id)) {
        delete noteDrafts[id];
        dirtyNoteIds.delete(id);
      }
    }
    if (lightboxIndex.value !== null && lightboxIndex.value >= list.length) {
      closeLightbox();
    }
  },
  { immediate: true }
);

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function formatMime(mime: string): string {
  return mime.replace(/^image\//i, '').toUpperCase();
}

function isEditableFocusTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
}

async function handlePasteFromClipboard() {
  if (busy.value) return;
  const targetNodeId = props.nodeId;
  busy.value = true;
  try {
    const added = await workspaceApi.value.captureParallelImagesFromClipboard(targetNodeId);
    if (added.length > 0) {
      emit('images-added', { nodeId: targetNodeId, images: added });
      emit('notify', {
        text: `已粘贴 ${added.length} 张并行图片到本章备用库`,
        kind: 'success',
      });
    }
  } catch (err) {
    emit('notify', {
      text: `粘贴图片失败：${formatError(err)}`,
      kind: 'error',
    });
  } finally {
    busy.value = false;
  }
}

async function importLocalPaths(paths: string[]) {
  const imagePaths = paths.filter((p) => IMAGE_FILE_RE.test(p));
  if (imagePaths.length === 0) {
    emit('notify', { text: '请拖入 PNG、JPEG、BMP、WebP 或 GIF 图片文件', kind: 'info' });
    return;
  }
  if (busy.value) return;
  const targetNodeId = props.nodeId;
  busy.value = true;
  try {
    const added = await workspaceApi.value.addParallelImagesFromFiles(targetNodeId, imagePaths);
    if (added.length > 0) {
      emit('images-added', { nodeId: targetNodeId, images: added });
      emit('notify', {
        text: `已导入 ${added.length} 张并行图片到本章备用库`,
        kind: 'success',
      });
    }
  } catch (err) {
    emit('notify', {
      text: `导入图片失败：${formatError(err)}`,
      kind: 'error',
    });
  } finally {
    busy.value = false;
  }
}

async function handleImportFiles() {
  if (busy.value) return;
  const targetNodeId = props.nodeId;
  try {
    const paths = await workspaceApi.value.pickParallelImageFiles();
    if (paths.length === 0) return;
    busy.value = true;
    const added = await workspaceApi.value.addParallelImagesFromFiles(targetNodeId, paths);
    if (added.length > 0) {
      emit('images-added', { nodeId: targetNodeId, images: added });
      emit('notify', {
        text: `已导入 ${added.length} 张并行图片到本章备用库`,
        kind: 'success',
      });
    }
  } catch (err) {
    emit('notify', {
      text: `导入图片失败：${formatError(err)}`,
      kind: 'error',
    });
  } finally {
    busy.value = false;
  }
}

function fileToBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : '';
      const comma = result.indexOf(',');
      if (comma === -1) {
        reject(new Error('无法读取图片内容'));
        return;
      }
      resolve(result.slice(comma + 1));
    };
    reader.onerror = () => reject(reader.error ?? new Error('读取图片文件失败'));
    reader.readAsDataURL(file);
  });
}

async function ingestBrowserImageFiles(files: File[]) {
  const imageFiles = files.filter((f) => f.type.startsWith('image/') || IMAGE_FILE_RE.test(f.name));
  if (imageFiles.length === 0) return false;
  const targetNodeId = props.nodeId;
  busy.value = true;
  const created: ParallelImageDto[] = [];
  try {
    for (const file of imageFiles) {
      const base64 = await fileToBase64(file);
      const item = await workspaceApi.value.addParallelImageBase64(targetNodeId, base64);
      created.push(item);
    }
    if (created.length > 0) {
      emit('images-added', { nodeId: targetNodeId, images: created });
      emit('notify', {
        text: `已添加 ${created.length} 张并行图片到本章备用库`,
        kind: 'success',
      });
    }
    return true;
  } catch (err) {
    if (created.length > 0) {
      emit('reload-requested', targetNodeId);
    }
    emit('notify', {
      text: `添加图片失败：${formatError(err)}`,
      kind: 'error',
    });
    return true;
  } finally {
    busy.value = false;
  }
}

async function onDropFiles(e: DragEvent) {
  dragOver.value = false;
  if (!props.active || busy.value) return;
  const files = Array.from(e.dataTransfer?.files ?? []);
  if (files.length === 0) return;
  const handled = await ingestBrowserImageFiles(files);
  if (!handled) {
    emit('notify', { text: '请拖入 PNG、JPEG、BMP、WebP 或 GIF 图片文件', kind: 'info' });
  }
}

async function onWindowPaste(e: ClipboardEvent) {
  if (!props.active || lightboxIndex.value !== null) return;
  if (isEditableFocusTarget(e.target) || isEditableFocusTarget(document.activeElement)) return;
  if (busy.value) return;
  e.preventDefault();
  const targetNodeId = props.nodeId;
  try {
    busy.value = true;
    const added = await workspaceApi.value.captureParallelImagesFromClipboard(targetNodeId);
    if (added.length > 0) {
      emit('images-added', { nodeId: targetNodeId, images: added });
      emit('notify', {
        text: `已粘贴 ${added.length} 张并行图片到本章备用库`,
        kind: 'success',
      });
      return;
    }
  } catch (nativeErr) {
    const files = Array.from(e.clipboardData?.files ?? []);
    if (files.length > 0) {
      busy.value = false;
      const handled = await ingestBrowserImageFiles(files);
      if (handled) return;
    }
    emit('notify', {
      text: `粘贴图片失败：${formatError(nativeErr)}`,
      kind: 'error',
    });
  } finally {
    busy.value = false;
  }
}

async function handleCopyImage(img: ParallelImageDto) {
  try {
    await workspaceApi.value.copyParallelImageToClipboard(img.id);
    copiedId.value = img.id;
    if (copiedTimer) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => {
      copiedId.value = null;
    }, 1800);
    emit('notify', {
      text: '已复制图片到剪贴板，可直接回 WPS / Word 按 Ctrl+V 粘贴',
      kind: 'success',
    });
  } catch (err) {
    emit('notify', {
      text: `复制图片失败：${formatError(err)}`,
      kind: 'error',
    });
  }
}

function onNoteInput(imageId: number) {
  dirtyNoteIds.add(imageId);
}

function resetNote(img: ParallelImageDto) {
  dirtyNoteIds.delete(img.id);
  noteDrafts[img.id] = img.note;
}

function saveNote(img: ParallelImageDto) {
  const nextNote = (noteDrafts[img.id] ?? '').trim();
  if (nextNote === img.note && !inFlightNoteIds.has(img.id)) {
    dirtyNoteIds.delete(img.id);
    noteDrafts[img.id] = img.note;
    return;
  }
  const targetNodeId = img.nodeId;
  inFlightNoteIds.add(img.id);
  emit('save-note', {
    nodeId: targetNodeId,
    imageId: img.id,
    note: nextNote,
    done: (ok) => {
      inFlightNoteIds.delete(img.id);
      if (ok) {
        if ((noteDrafts[img.id] ?? '').trim() === nextNote) {
          dirtyNoteIds.delete(img.id);
          noteDrafts[img.id] = nextNote;
        }
        savedNoteId.value = img.id;
        if (savedNoteTimer) clearTimeout(savedNoteTimer);
        savedNoteTimer = setTimeout(() => {
          savedNoteId.value = null;
        }, 1500);
      }
    },
  });
}

async function handleDeleteImage(img: ParallelImageDto) {
  const targetNodeId = img.nodeId;
  try {
    await workspaceApi.value.deleteParallelImage(img.id, targetNodeId);
    dirtyNoteIds.delete(img.id);
    emit('image-deleted', { nodeId: targetNodeId, imageId: img.id });
    emit('notify', { text: '已删除该并行备用图片', kind: 'info' });
  } catch (err) {
    emit('notify', {
      text: `删除图片失败：${formatError(err)}`,
      kind: 'error',
    });
  }
}

function openLightbox(idx: number) {
  lightboxIndex.value = idx;
  zoom.value = 1;
  window.addEventListener('keydown', onLightboxKeyDown);
}

function closeLightbox() {
  lightboxIndex.value = null;
  zoom.value = 1;
  window.removeEventListener('keydown', onLightboxKeyDown);
}

function stepImage(delta: number) {
  if (lightboxIndex.value === null || props.images.length === 0) return;
  lightboxIndex.value = (lightboxIndex.value + delta + props.images.length) % props.images.length;
  zoom.value = 1;
}

function adjustZoom(delta: number) {
  zoom.value = Math.min(4, Math.max(0.25, Math.round((zoom.value + delta) * 100) / 100));
}

function onLightboxWheel(e: WheelEvent) {
  e.preventDefault();
  adjustZoom(e.deltaY < 0 ? 0.2 : -0.2);
}

function onLightboxKeyDown(e: KeyboardEvent) {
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

onMounted(async () => {
  disposed = false;
  window.addEventListener('paste', onWindowPaste);
  try {
    const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
      if (disposed || !props.active || lightboxIndex.value !== null) {
        dragOver.value = false;
        return;
      }
      if (event.payload.type === 'enter' || event.payload.type === 'over') {
        dragOver.value = true;
      } else if (event.payload.type === 'leave') {
        dragOver.value = false;
      } else if (event.payload.type === 'drop') {
        dragOver.value = false;
        if (event.payload.paths.length > 0) {
          void importLocalPaths(event.payload.paths);
        }
      }
    });
    if (disposed) {
      unlisten();
    } else {
      unlistenTauriDragDrop = unlisten;
    }
  } catch {
    // Non-Tauri browser preview fallback relies on HTML5 drop handler.
  }
});

onBeforeUnmount(() => {
  disposed = true;
  window.removeEventListener('paste', onWindowPaste);
  window.removeEventListener('keydown', onLightboxKeyDown);
  unlistenTauriDragDrop?.();
  unlistenTauriDragDrop = null;
  if (copiedTimer) clearTimeout(copiedTimer);
  if (savedNoteTimer) clearTimeout(savedNoteTimer);
});
</script>

<template>
  <div
    class="space-y-3 rounded-xl transition-all"
    :class="dragOver ? 'ring-2 ring-violet-400 ring-offset-2 bg-violet-50/40' : ''"
    @dragover.prevent="dragOver = true"
    @dragleave.self="dragOver = false"
    @drop.prevent="onDropFiles"
  >
    <!-- Top Info & Action Bar -->
    <div class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-violet-200/80 bg-violet-50/60 px-3.5 py-2.5 text-xs">
      <div class="min-w-[200px] flex-1 space-y-0.5">
        <div class="flex items-center gap-1.5 font-semibold text-violet-950">
          <Images class="h-4 w-4 shrink-0 text-violet-600" />
          本章并行图片（技术储备库）
          <span class="rounded-full bg-violet-100 px-1.5 py-0.2 text-[10px] font-semibold text-violet-700">
            {{ images.length }} 张
          </span>
        </div>
        <p class="text-[11px] text-violet-800/85">
          支持直接按 <kbd class="rounded border border-violet-200 bg-white px-1 py-0.2 font-mono text-[10px] text-violet-800">Ctrl+V</kbd> 粘贴截图/WPS 图片或拖入本地图片，随时一键复制复用；<strong>不会</strong>随本章导出或说明书组装输出。
        </p>
      </div>
      <div class="flex shrink-0 flex-wrap items-center gap-2">
        <button
          type="button"
          class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg bg-violet-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-violet-700 disabled:opacity-50"
          :disabled="busy || loading"
          @click="handlePasteFromClipboard"
        >
          <Loader2 v-if="busy" class="h-3.5 w-3.5 animate-spin" />
          <ClipboardPaste v-else class="h-3.5 w-3.5" />
          从剪贴板粘贴图片
        </button>
        <button
          type="button"
          class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border border-violet-300 bg-white px-3 py-1.5 text-xs font-medium text-violet-800 hover:bg-violet-50 disabled:opacity-50"
          :disabled="busy || loading"
          @click="handleImportFiles"
        >
          <ImagePlus class="h-3.5 w-3.5" />
          导入本地图片
        </button>
      </div>
    </div>

    <!-- Loading State -->
    <div
      v-if="loading"
      class="flex flex-col items-center justify-center rounded-xl border border-slate-200 bg-white py-16 text-xs text-slate-400"
    >
      <Loader2 class="mb-2.5 h-6 w-6 animate-spin text-violet-500" />
      正在加载本章并行图片...
    </div>

    <!-- Error State -->
    <div
      v-else-if="error"
      class="rounded-xl border border-rose-200 bg-rose-50 p-6 text-center text-xs text-rose-700"
    >
      加载并行图片失败：{{ error }}
    </div>

    <!-- Empty State -->
    <div
      v-else-if="images.length === 0"
      class="flex flex-col items-center justify-center rounded-xl border-2 border-dashed border-slate-300 bg-white py-14 px-6 text-center text-xs text-slate-400"
    >
      <Images class="mb-2.5 h-10 w-10 text-violet-300" />
      <p class="font-semibold text-slate-700">当前章节暂无并行备用图片</p>
      <p class="mt-1.5 max-w-md leading-relaxed text-[11px] text-slate-500">
        可直接按 <kbd class="rounded border border-slate-200 bg-slate-100 px-1.5 py-0.5 font-mono text-slate-700">Ctrl+V</kbd> 粘贴截图 / WPS 复制的图片 / 资源管理器复制的图片文件，或将图片拖放到此处作为本章技术储备。
      </p>
      <div class="mt-4 flex flex-wrap items-center justify-center gap-2">
        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-lg bg-violet-600 px-4 py-2 text-xs font-medium text-white shadow-xs hover:bg-violet-700 disabled:opacity-50"
          :disabled="busy"
          @click="handlePasteFromClipboard"
        >
          <ClipboardPaste class="h-3.5 w-3.5" />
          粘贴剪贴板图片
        </button>
        <button
          type="button"
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-4 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
          :disabled="busy"
          @click="handleImportFiles"
        >
          <ImagePlus class="h-3.5 w-3.5" />
          选择本地图片
        </button>
      </div>
    </div>

    <!-- Parallel Image Cards Grid -->
    <div v-else class="grid grid-cols-[repeat(auto-fill,minmax(235px,1fr))] gap-3">
      <div
        v-for="(img, idx) in images"
        :key="img.id"
        class="group flex flex-col overflow-hidden rounded-xl border border-slate-200 bg-white shadow-2xs transition-all hover:border-violet-300 hover:shadow-md"
      >
        <!-- Thumbnail -->
        <button
          type="button"
          class="relative flex h-44 w-full items-center justify-center overflow-hidden bg-slate-50 p-3 focus:outline-none"
          title="点击放大查看"
          @click="openLightbox(idx)"
        >
          <img
            :src="img.dataUrl"
            :alt="img.note || `并行图片 #${idx + 1}`"
            loading="lazy"
            class="max-h-full max-w-full object-contain transition-transform duration-200 group-hover:scale-[1.03]"
          />
          <span class="absolute left-2 top-2 rounded bg-slate-900/75 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-white">
            #{{ idx + 1 }}
          </span>
          <span class="absolute right-2 top-2 hidden items-center gap-1 rounded bg-violet-600/90 px-1.5 py-0.5 text-[10px] font-medium text-white group-hover:inline-flex">
            <Maximize2 class="h-2.5 w-2.5" />
            放大
          </span>
        </button>

        <!-- Meta + Primary Copy CTA + Note -->
        <div class="flex flex-1 flex-col gap-2 border-t border-slate-100 p-3 text-xs">
          <div class="flex items-center justify-between gap-1.5 text-[10px] text-slate-400">
            <div class="flex items-center gap-1.5">
              <span class="rounded bg-violet-50 px-1.5 py-0.2 font-mono font-medium text-violet-700">
                {{ formatMime(img.mime) }}
              </span>
              <span class="font-mono">
                {{ img.width && img.height ? `${img.width} × ${img.height}` : '尺寸未知' }}
              </span>
            </div>
            <span class="font-mono">{{ formatBytes(img.bytesLen) }}</span>
          </div>

          <!-- Inline Editable Note -->
          <div class="relative">
            <div class="flex items-start gap-1.5 rounded-md border border-slate-200 bg-slate-50/70 px-2 py-1.5 focus-within:border-violet-400 focus-within:bg-white">
              <StickyNote class="mt-0.5 h-3.5 w-3.5 shrink-0 text-slate-400" />
              <textarea
                v-model="noteDrafts[img.id]"
                rows="2"
                placeholder="添加图片备注（如适用机型、配置版本）..."
                class="min-w-0 flex-1 resize-none bg-transparent text-[11px] leading-snug text-slate-700 placeholder-slate-400 focus:outline-none"
                @input="onNoteInput(img.id)"
                @blur="saveNote(img)"
                @keydown.ctrl.enter.prevent="($event.target as HTMLTextAreaElement).blur()"
                @keydown.esc.prevent="resetNote(img); ($event.target as HTMLTextAreaElement).blur()"
              />
            </div>
            <span
              v-if="savedNoteId === img.id"
              class="absolute right-1.5 bottom-1 rounded bg-emerald-50 px-1 text-[10px] font-medium text-emerald-600"
            >
              已保存
            </span>
          </div>

          <!-- Action Row -->
          <div class="mt-auto flex items-center gap-1.5 pt-0.5">
            <button
              type="button"
              class="inline-flex flex-1 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg px-2.5 py-1.5 text-xs font-medium transition-colors"
              :class="
                copiedId === img.id
                  ? 'bg-emerald-600 text-white'
                  : 'bg-blue-600 text-white hover:bg-blue-700'
              "
              @click="handleCopyImage(img)"
            >
              <Check v-if="copiedId === img.id" class="h-3.5 w-3.5 shrink-0" />
              <ClipboardCopy v-else class="h-3.5 w-3.5 shrink-0" />
              {{ copiedId === img.id ? '已复制图片' : '复制图片' }}
            </button>
            <button
              type="button"
              class="inline-flex shrink-0 items-center justify-center rounded-lg border border-slate-200 bg-white p-1.5 text-slate-400 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
              title="删除此并行图片"
              @click="handleDeleteImage(img)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Full-Screen Lightbox Modal -->
    <Teleport to="body">
      <div
        v-if="activeImage && lightboxIndex !== null"
        class="fixed inset-0 z-[70] flex flex-col bg-slate-950/90 text-white backdrop-blur-xs"
        @click.self="closeLightbox"
      >
        <div class="flex flex-wrap items-center justify-between gap-2 border-b border-white/10 bg-slate-900/80 px-4 py-2.5 text-xs">
          <div class="flex min-w-0 items-center gap-2">
            <span class="rounded bg-violet-600 px-2 py-0.5 font-mono text-[11px] font-semibold">
              {{ lightboxIndex + 1 }} / {{ images.length }}
            </span>
            <span class="truncate font-medium text-slate-200">{{ chapterTitle }} · 并行图片</span>
            <span class="rounded bg-white/10 px-1.5 py-0.5 font-mono text-[10px] text-slate-300">
              {{ formatMime(activeImage.mime) }}
              <template v-if="activeImage.width && activeImage.height">
                · {{ activeImage.width }} × {{ activeImage.height }}
              </template>
              · {{ formatBytes(activeImage.bytesLen) }}
            </span>
          </div>

          <div class="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs font-medium transition-colors"
              :class="
                copiedId === activeImage.id
                  ? 'bg-emerald-600 text-white'
                  : 'bg-blue-600 text-white hover:bg-blue-500'
              "
              @click="handleCopyImage(activeImage)"
            >
              <Check v-if="copiedId === activeImage.id" class="h-3.5 w-3.5" />
              <ClipboardCopy v-else class="h-3.5 w-3.5" />
              {{ copiedId === activeImage.id ? '已复制' : '复制图片' }}
            </button>
            <div class="mx-1 h-4 w-px bg-white/15" />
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

        <div
          class="relative flex min-h-0 flex-1 items-center justify-center overflow-auto p-6"
          @wheel="onLightboxWheel"
          @click.self="closeLightbox"
        >
          <button
            v-if="images.length > 1"
            type="button"
            class="fixed left-4 top-1/2 z-10 -translate-y-1/2 rounded-full bg-slate-900/75 p-2.5 text-white ring-1 ring-white/20 transition hover:bg-violet-600"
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
              :alt="activeImage.note || `并行图片 #${lightboxIndex + 1}`"
              class="max-h-[72vh] max-w-[82vw] object-contain select-none"
              draggable="false"
            />
          </div>

          <button
            v-if="images.length > 1"
            type="button"
            class="fixed right-4 top-1/2 z-10 -translate-y-1/2 rounded-full bg-slate-900/75 p-2.5 text-white ring-1 ring-white/20 transition hover:bg-violet-600"
            title="下一张 (→)"
            @click.stop="stepImage(1)"
          >
            <ChevronRight class="h-5 w-5" />
          </button>
        </div>

        <div class="border-t border-white/10 bg-slate-900/80 px-4 py-2 text-center text-xs text-slate-300">
          <div v-if="activeImage.note" class="mb-0.5 text-violet-200">备注：{{ activeImage.note }}</div>
          <div class="text-[11px] text-slate-400">滚轮缩放 · 键盘 ← / → 切换图片 · 0 重置比例 · Esc 关闭</div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
