<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { UnlistenFn } from '@tauri-apps/api/event';
import {
  AlertTriangle,
  Check,
  Image as ImageIcon,
  Pause,
  Play,
  RotateCcw,
  Sparkles,
  Table2,
  FileText,
  Volume2,
  VolumeX,
  X,
} from 'lucide-vue-next';
import { continuousCaptureApi, formatError, MASTER_TARGET } from '../services/tauri';
import type { CaptureContentKind, CaptureDraftItemDto, ContinuousCaptureStateDto } from '../types/api';

const state = ref<ContinuousCaptureStateDto | null>(null);
const busy = ref(false);
const errorText = ref<string | null>(null);
const soundEnabled = ref(true);
const highlightId = ref<string | null>(null);
const listRef = ref<HTMLElement | null>(null);

let unlistenUpdated: UnlistenFn | null = null;
let highlightTimer: ReturnType<typeof setTimeout> | null = null;
let lastItemCount = 0;
let lastItemId: string | null = null;

const items = computed(() => state.value?.items ?? []);
const isCapturing = computed(() => state.value?.status === 'capturing');
const isPaused = computed(() => state.value?.status === 'paused');

const statusLabel = computed(() => {
  if (isCapturing.value) return '正在采集';
  if (isPaused.value) return '已暂停';
  return '待开始';
});

function playChime() {
  if (!soundEnabled.value) return;
  try {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = 'sine';
    osc.frequency.setValueAtTime(880, ctx.currentTime);
    osc.frequency.exponentialRampToValueAtTime(1174.66, ctx.currentTime + 0.08);
    gain.gain.setValueAtTime(0.06, ctx.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + 0.14);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start();
    osc.stop(ctx.currentTime + 0.15);
    osc.onended = () => {
      void ctx.close();
    };
  } catch {
    // Ignore audio context errors in restricted environments
  }
}

function applyState(next: ContinuousCaptureStateDto) {
  const prevCount = lastItemCount;
  const prevLastId = lastItemId;
  state.value = next;
  const newest = next.items.length > 0 ? next.items[next.items.length - 1] : null;
  lastItemCount = next.items.length;
  lastItemId = newest?.id ?? null;

  if (newest && next.items.length > prevCount && newest.id !== prevLastId) {
    highlightId.value = newest.id;
    if (highlightTimer) clearTimeout(highlightTimer);
    highlightTimer = setTimeout(() => {
      highlightId.value = null;
    }, 1400);
    playChime();
    void nextTick(() => {
      if (listRef.value) {
        listRef.value.scrollTop = listRef.value.scrollHeight;
      }
    });
  }
}

function kindMeta(kind: CaptureContentKind): { label: string; cls: string } {
  switch (kind) {
    case 'rtf_table':
      return { label: '表格', cls: 'bg-amber-500/15 text-amber-300 border-amber-500/30' };
    case 'rtf_mixed':
      return { label: '图文', cls: 'bg-sky-500/15 text-sky-300 border-sky-500/30' };
    case 'rtf_image_only':
      return { label: '图段', cls: 'bg-violet-500/15 text-violet-300 border-violet-500/30' };
    case 'pure_image':
      return { label: '纯图', cls: 'bg-fuchsia-500/15 text-fuchsia-300 border-fuchsia-500/30' };
    default:
      return { label: '文本', cls: 'bg-slate-500/20 text-slate-300 border-slate-500/30' };
  }
}

function hasDuplicate(item: CaptureDraftItemDto): boolean {
  return Boolean(item.duplicateInSessionOfId || item.duplicateInLibrary.length > 0);
}

function duplicateTitle(item: CaptureDraftItemDto): string {
  const parts: string[] = [];
  if (item.duplicateInSessionOfId) parts.push('本次采集队列中已有相同内容');
  if (item.duplicateInLibrary.length > 0) {
    parts.push(`库中已有相同片段：${item.duplicateInLibrary.map((d) => d.title).join('、')}`);
  }
  return parts.join('；');
}

async function runAction(fn: () => Promise<ContinuousCaptureStateDto>) {
  if (busy.value) return;
  busy.value = true;
  errorText.value = null;
  try {
    const next = await fn();
    applyState(next);
  } catch (err) {
    errorText.value = formatError(err);
  } finally {
    busy.value = false;
  }
}

async function handleTogglePause() {
  if (isCapturing.value) {
    await runAction(() => continuousCaptureApi.pause());
  } else if (isPaused.value) {
    await runAction(() => continuousCaptureApi.resume());
  } else {
    const target = state.value?.target ?? MASTER_TARGET;
    await runAction(() => continuousCaptureApi.start(target, state.value?.captureImages ?? true, true));
  }
}

async function handleToggleCaptureImages() {
  const nextVal = !(state.value?.captureImages ?? true);
  await runAction(() => continuousCaptureApi.setOptions(nextVal));
}

async function handleUndoLast() {
  if (items.value.length === 0) return;
  await runAction(() => continuousCaptureApi.undoLast());
}

async function handleFinishAndOrganize() {
  await runAction(() =>
    continuousCaptureApi.stop({
      closeFloating: true,
      focusMain: true,
      openWorkbench: true,
    })
  );
}

async function handleCloseFloating() {
  try {
    await continuousCaptureApi.toggleFloatingWindow(false);
  } catch {
    try {
      await getCurrentWindow().close();
    } catch {
      // ignore
    }
  }
}

onMounted(async () => {
  try {
    unlistenUpdated = await continuousCaptureApi.onUpdated((next) => {
      applyState(next);
    });
    const initial = await continuousCaptureApi.getState(MASTER_TARGET);
    lastItemCount = initial.items.length;
    lastItemId = initial.items.length > 0 ? initial.items[initial.items.length - 1].id : null;
    state.value = initial;
    void nextTick(() => {
      if (listRef.value) listRef.value.scrollTop = listRef.value.scrollHeight;
    });
  } catch (err) {
    errorText.value = formatError(err);
  }
});

onBeforeUnmount(() => {
  if (highlightTimer) clearTimeout(highlightTimer);
  if (unlistenUpdated) {
    unlistenUpdated();
    unlistenUpdated = null;
  }
});
</script>

<template>
  <div class="flex h-screen w-screen flex-col overflow-hidden bg-slate-900 text-slate-100 select-none border border-slate-700/80">
    <!-- Draggable Title Bar -->
    <div
      data-tauri-drag-region
      class="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-slate-800 bg-slate-950/90 px-3 cursor-move"
    >
      <div data-tauri-drag-region class="flex min-w-0 items-center gap-2">
        <span class="relative flex h-2.5 w-2.5 shrink-0">
          <span
            v-if="isCapturing"
            class="absolute inline-flex h-full w-full animate-ping rounded-full bg-emerald-400 opacity-75"
          />
          <span
            class="relative inline-flex h-2.5 w-2.5 rounded-full"
            :class="isCapturing ? 'bg-emerald-500' : isPaused ? 'bg-amber-400' : 'bg-slate-500'"
          />
        </span>
        <span data-tauri-drag-region class="text-xs font-semibold tracking-wide text-slate-100">
          {{ statusLabel }}
        </span>
        <span
          data-tauri-drag-region
          class="rounded-full bg-slate-800 px-2 py-0.5 text-[11px] font-bold tabular-nums text-blue-300 ring-1 ring-slate-700"
        >
          {{ items.length }} 条
        </span>
      </div>

      <div class="flex shrink-0 items-center gap-1">
        <button
          type="button"
          class="rounded px-1.5 py-0.5 text-[10px] font-medium border transition-colors"
          :class="
            state?.captureImages ?? true
              ? 'border-fuchsia-500/40 bg-fuchsia-500/15 text-fuchsia-200 hover:bg-fuchsia-500/25'
              : 'border-slate-700 bg-slate-800 text-slate-400 hover:text-slate-200'
          "
          title="开启后，在 WPS 中复制纯图片也会收入暂存区，可挂为并行备选图"
          @click="handleToggleCaptureImages"
        >
          纯图:{{ (state?.captureImages ?? true) ? '开' : '关' }}
        </button>

        <button
          type="button"
          class="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-100"
          :title="soundEnabled ? '关闭采集提示音' : '开启采集提示音'"
          @click="soundEnabled = !soundEnabled"
        >
          <Volume2 v-if="soundEnabled" class="h-3.5 w-3.5" />
          <VolumeX v-else class="h-3.5 w-3.5" />
        </button>

        <button
          type="button"
          class="rounded p-1 text-slate-400 hover:bg-slate-800 hover:text-rose-300"
          title="关闭悬浮窗（已采集内容保留在暂存区）"
          @click="handleCloseFloating"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    <!-- Status / Notice Banner -->
    <div
      v-if="state?.autoPausedReason"
      class="flex items-start gap-1.5 border-b border-amber-500/30 bg-amber-500/15 px-3 py-1.5 text-[11px] text-amber-200"
    >
      <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />
      <span class="leading-snug">{{ state.autoPausedReason }}</span>
    </div>
    <div
      v-else-if="errorText"
      class="flex items-start gap-1.5 border-b border-rose-500/30 bg-rose-500/15 px-3 py-1.5 text-[11px] text-rose-200"
    >
      <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-400" />
      <span class="leading-snug">{{ errorText }}</span>
    </div>
    <div
      v-else-if="state?.lastCaptureNotice"
      class="truncate border-b border-slate-800 bg-slate-900/90 px-3 py-1 text-[11px] text-slate-400"
      :title="state.lastCaptureNotice"
    >
      {{ state.lastCaptureNotice }}
    </div>

    <!-- Live Captured Feed -->
    <div ref="listRef" class="flex-1 overflow-y-auto px-2 py-2 space-y-1">
      <div
        v-if="items.length === 0"
        class="flex h-full flex-col items-center justify-center gap-2 px-4 text-center text-slate-400"
      >
        <Sparkles class="h-6 w-6 text-blue-400/80" />
        <p class="text-xs font-medium text-slate-200">回到 WPS 直接选中并按 Ctrl+C</p>
        <p class="text-[11px] leading-relaxed text-slate-400">
          每次复制的 RTF 片段（含表格、公式、组合图）与纯图片都会自动收集到这里，纯文本会自动忽略。
        </p>
      </div>

      <div
        v-for="(item, idx) in items"
        :key="item.id"
        class="flex items-center gap-2 rounded-md border px-2 py-1.5 text-xs transition-all"
        :class="
          highlightId === item.id
            ? 'border-emerald-400/70 bg-emerald-500/20 shadow-xs'
            : 'border-slate-800 bg-slate-800/60 hover:border-slate-700'
        "
      >
        <span class="w-5 shrink-0 font-mono text-[10px] text-slate-400">
          {{ String(idx + 1).padStart(2, '0') }}
        </span>

        <span
          class="inline-flex shrink-0 items-center gap-0.5 rounded border px-1 py-0.2 text-[10px] font-medium"
          :class="kindMeta(item.contentKind).cls"
        >
          <Table2 v-if="item.contentKind === 'rtf_table'" class="h-2.5 w-2.5" />
          <ImageIcon v-else-if="item.contentKind === 'pure_image' || item.contentKind === 'rtf_image_only'" class="h-2.5 w-2.5" />
          <FileText v-else class="h-2.5 w-2.5" />
          {{ kindMeta(item.contentKind).label }}
        </span>

        <span class="min-w-0 flex-1 truncate text-[12px] text-slate-100" :title="item.title">
          {{ item.title }}
        </span>

        <span
          v-if="hasDuplicate(item)"
          class="shrink-0 rounded bg-amber-500/20 px-1 py-0.2 text-[10px] font-semibold text-amber-300 ring-1 ring-amber-500/40"
          :title="duplicateTitle(item)"
        >
          重
        </span>

        <Check class="h-3.5 w-3.5 shrink-0 text-emerald-400" />
      </div>
    </div>

    <!-- Bottom Controls -->
    <div class="flex shrink-0 items-center gap-1.5 border-t border-slate-800 bg-slate-950/90 px-2.5 py-2">
      <button
        type="button"
        class="inline-flex flex-1 items-center justify-center gap-1 rounded-md border px-2 py-1.5 text-xs font-medium transition-colors disabled:opacity-50"
        :class="
          isCapturing
            ? 'border-amber-500/40 bg-amber-500/15 text-amber-200 hover:bg-amber-500/25'
            : 'border-emerald-500/40 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/25'
        "
        :disabled="busy"
        @click="handleTogglePause"
      >
        <Pause v-if="isCapturing" class="h-3.5 w-3.5" />
        <Play v-else class="h-3.5 w-3.5" />
        {{ isCapturing ? '暂停' : '继续' }}
      </button>

      <button
        type="button"
        class="inline-flex items-center justify-center gap-1 rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700 disabled:opacity-40"
        :disabled="busy || items.length === 0"
        title="撤销最近采集的一条"
        @click="handleUndoLast"
      >
        <RotateCcw class="h-3.5 w-3.5" />
        撤销
      </button>

      <button
        type="button"
        class="inline-flex flex-1 items-center justify-center gap-1 rounded-md bg-blue-600 px-2.5 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-blue-500 disabled:opacity-50"
        :disabled="busy"
        @click="handleFinishAndOrganize"
      >
        完成整理
      </button>
    </div>
  </div>
</template>
