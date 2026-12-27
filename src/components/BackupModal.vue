<script setup lang="ts">
import {
  Archive,
  Database,
  Download,
  Minimize2,
  ShieldCheck,
  Upload,
  X,
} from 'lucide-vue-next';
import type { AppInfo } from '../types/api';

defineProps<{
  open: boolean;
  appInfo: AppInfo | null;
  busy: boolean;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'export-zip'): void;
  (e: 'import-zip'): void;
  (e: 'compact-db'): void;
}>();

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4"
    @click.self="!busy && emit('close')"
  >
    <div class="w-full max-w-lg rounded-2xl bg-white p-5 shadow-2xl ring-1 ring-slate-200 space-y-4">
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-2">
          <Archive class="h-5 w-5 text-blue-600" />
          <h3 class="text-base font-semibold text-slate-900">离线数据包备份与恢复</h3>
        </div>
        <button type="button" :disabled="busy" class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600" @click="emit('close')">
          <X class="h-4 w-4" />
        </button>
      </div>

      <div v-if="appInfo" class="rounded-xl border border-slate-200 bg-slate-50 p-3.5 text-xs space-y-1.5">
        <div class="flex items-center gap-1.5 font-semibold text-slate-700">
          <Database class="h-4 w-4 text-slate-500" />
          当前本地数据库状态
        </div>
        <div class="text-slate-600 break-all">
          数据目录：<span class="font-mono text-slate-800">{{ appInfo.dataDir }}</span>
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2 pt-0.5 text-slate-600">
          <div>
            数据库体积：<span class="font-mono font-semibold text-slate-900">{{ formatBytes(appInfo.dbBytesLen) }}</span>
            <span
              v-if="appInfo.reclaimableBytesLen > 0"
              class="ml-2 inline-flex items-center rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-medium text-amber-800"
            >
              可回收 {{ formatBytes(appInfo.reclaimableBytesLen) }}
            </span>
          </div>
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-100 disabled:opacity-50"
            :disabled="busy"
            @click="emit('compact-db')"
          >
            <Minimize2 class="h-3.5 w-3.5 text-blue-600" />
            整理压缩数据库
          </button>
        </div>
        <div class="grid grid-cols-4 gap-2 pt-1.5 text-center">
          <div class="rounded bg-white p-2 ring-1 ring-slate-200/70">
            <div class="text-base font-bold text-slate-900">{{ appInfo.totalNodes }}</div>
            <div class="text-[10px] text-slate-400">章节节点</div>
          </div>
          <div class="rounded bg-white p-2 ring-1 ring-slate-200/70">
            <div class="text-base font-bold text-emerald-700">{{ appInfo.totalFragments }}</div>
            <div class="text-[10px] text-slate-400">RTF 片段</div>
          </div>
          <div class="rounded bg-white p-2 ring-1 ring-slate-200/70">
            <div class="text-base font-bold text-blue-700">{{ appInfo.totalVariables }}</div>
            <div class="text-[10px] text-slate-400">变量定义</div>
          </div>
          <div class="rounded bg-white p-2 ring-1 ring-slate-200/70">
            <div class="text-base font-bold text-indigo-700">{{ appInfo.totalPresets }}</div>
            <div class="text-[10px] text-slate-400">机型方案</div>
          </div>
        </div>
      </div>

      <div class="flex items-start gap-2 rounded-lg border border-emerald-200 bg-emerald-50/70 p-3 text-xs text-emerald-900">
        <ShieldCheck class="mt-0.5 h-4 w-4 shrink-0 text-emerald-600" />
        <div class="leading-relaxed">
          ZIP 仅包含主模板库。要一并保留暂存素材、预组草稿和已打开的预组项目，请退出软件后备份整个 <code>data</code> 目录。恢复前会校验原稿并为当前主库另存 <code>.bak</code>。
        </div>
      </div>

      <p v-if="busy" role="status" class="text-sm text-blue-800">正在处理主库，请稍候…</p>
      <div class="grid grid-cols-2 gap-3 pt-1">
        <button
          type="button"
          class="inline-flex items-center justify-center gap-2 rounded-lg bg-blue-600 px-4 py-2.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
          :disabled="busy"
          @click="emit('export-zip')"
        >
          <Download class="h-4 w-4" />
          导出离线备份包 (.zip)
        </button>
        <button
          type="button"
          class="inline-flex items-center justify-center gap-2 rounded-lg border border-slate-300 bg-white px-4 py-2.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
          :disabled="busy"
          @click="emit('import-zip')"
        >
          <Upload class="h-4 w-4" />
          导入恢复备份包 (.zip)
        </button>
      </div>
    </div>
  </div>
</template>
