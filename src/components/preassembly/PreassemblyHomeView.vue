<script setup lang="ts">
import {
  AlertCircle,
  CheckCircle2,
  Clock,
  FileArchive,
  FilePlus2,
  FolderOpen,
  MessageSquareText,
  PackageCheck,
  RefreshCw,
  Trash2,
  X,
} from 'lucide-vue-next';
import type {
  PreassemblyPackageInspection,
  PreassemblyWorkspaceSummary,
} from '../../types/api';

const props = defineProps<{
  workspaces: PreassemblyWorkspaceSummary[];
  loading: boolean;
  importing: boolean;
  pendingInspection: PreassemblyPackageInspection | null;
}>();

const emit = defineEmits<{
  (e: 'open-file'): void;
  (e: 'start-new-preassembly'): void;
  (e: 'refresh'): void;
  (e: 'open-workspace', workspaceId: string): void;
  (e: 'delete-workspace', summary: PreassemblyWorkspaceSummary): void;
  (e: 'confirm-import-copy'): void;
  (e: 'cancel-inspection'): void;
}>();

function formatTime(iso: string): string {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 16).replace('T', ' ');
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function fileBasename(path: string | null): string {
  if (!path) return '未关联外部 .tmpre 文件';
  return path.split(/[\\/]/).pop() || path;
}

function progressPercent(ws: PreassemblyWorkspaceSummary): number {
  if (ws.totalNodeCount <= 0) return 0;
  return Math.min(100, Math.round((ws.doneNodeCount / ws.totalNodeCount) * 100));
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col overflow-y-auto bg-slate-50">
    <!-- Hero Bar -->
    <div class="border-b border-slate-200 bg-white px-6 py-5">
      <div class="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4">
        <div>
          <div class="flex items-center gap-2">
            <span class="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-emerald-600 text-white shadow-xs">
              <FileArchive class="h-4 w-4" />
            </span>
            <h1 class="text-lg font-bold tracking-tight text-slate-900">说明书预组工作台</h1>
          </div>
          <p class="mt-1.5 text-xs text-slate-500">
            打开 <code class="rounded bg-slate-100 px-1 py-0.5 font-mono text-slate-700">.tmpre</code> 预组包后，修改自动保存在本机项目中。交接时请另存预组包。
          </p>
        </div>

        <div class="flex flex-wrap items-center gap-2.5">
          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white shadow-xs transition-colors hover:bg-emerald-700 disabled:opacity-50"
            :disabled="importing"
            @click="emit('open-file')"
          >
            <FolderOpen class="h-4 w-4" />
            {{ importing ? '正在校验导入...' : '接收 / 打开 .tmpre 文件' }}
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-lg border border-violet-300 bg-violet-50 px-3.5 py-2 text-xs font-semibold text-violet-700 transition-colors hover:bg-violet-100"
            @click="emit('start-new-preassembly')"
          >
            <FilePlus2 class="h-4 w-4" />
            发起新预组
          </button>

          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-50"
            :disabled="loading"
            title="刷新本机预组任务列表"
            @click="emit('refresh')"
          >
            <RefreshCw class="h-3.5 w-3.5" :class="loading ? 'animate-spin' : ''" />
            刷新
          </button>
        </div>
      </div>
    </div>

    <!-- Workspace Task List -->
    <div class="mx-auto w-full max-w-6xl flex-1 px-6 py-6">
      <div class="mb-4 flex items-center justify-between">
        <div class="flex items-center gap-2">
          <h2 class="text-sm font-semibold text-slate-800">本机预组任务</h2>
          <span class="rounded-full bg-slate-200/80 px-2 py-0.5 text-[11px] font-semibold text-slate-600">
            {{ props.workspaces.length }}
          </span>
        </div>
        <span class="text-[11px] text-slate-400">
          每个预组包独立存放于本机隔离库，编辑实时自动保存
        </span>
      </div>

      <div
        v-if="!props.loading && props.workspaces.length === 0"
        class="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-300 bg-white px-6 py-16 text-center"
      >
        <div class="flex h-12 w-12 items-center justify-center rounded-full bg-emerald-50 text-emerald-600">
          <FileArchive class="h-6 w-6" />
        </div>
        <h3 class="mt-4 text-sm font-semibold text-slate-800">暂无本机预组工作区</h3>
        <p class="mt-1.5 max-w-md text-xs text-slate-500">
          点击右上角「接收 / 打开 .tmpre 文件」导入收到的预组说明书，或者点击「发起新预组」从主素材库挑选章节并添加三级备注打包发送。
        </p>
        <div class="mt-5 flex items-center gap-2.5">
          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-700"
            @click="emit('open-file')"
          >
            <FolderOpen class="h-4 w-4" />
            立即打开 .tmpre
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-lg border border-violet-300 bg-violet-50 px-4 py-2 text-xs font-semibold text-violet-700 hover:bg-violet-100"
            @click="emit('start-new-preassembly')"
          >
            <FilePlus2 class="h-4 w-4" />
            去发起新预组
          </button>
        </div>
      </div>

      <div v-else class="grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3">
        <div
          v-for="ws in props.workspaces"
          :key="ws.workspaceId"
          class="group flex cursor-pointer flex-col rounded-xl border border-slate-200 bg-white p-4 shadow-2xs transition-all hover:border-emerald-300 hover:shadow-sm"
          @click="emit('open-workspace', ws.workspaceId)"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-1.5">
                <span class="truncate text-sm font-bold text-slate-900 group-hover:text-emerald-700">
                  {{ ws.title || '未命名预组说明书' }}
                </span>
                <span class="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-slate-600">
                  v{{ ws.revision }}
                </span>
              </div>
              <p class="mt-1 truncate text-[11px] text-slate-400" :title="ws.sourceFilePath || ''">
                {{ fileBasename(ws.sourceFilePath) }}
              </p>
            </div>

            <button
              type="button"
              class="rounded-md p-1 text-slate-400 opacity-0 transition-opacity hover:bg-rose-50 hover:text-rose-600 group-hover:opacity-100"
              title="删除本机隔离工作区"
              @click.stop="emit('delete-workspace', ws)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>

          <!-- Progress -->
          <div class="mt-3.5">
            <div class="mb-1 flex items-center justify-between text-[11px]">
              <span class="font-medium text-slate-600">
                完成进度：{{ ws.doneNodeCount }} / {{ ws.totalNodeCount }} 章
                <span class="text-slate-400">（含正文 {{ ws.fragmentNodeCount }}）</span>
              </span>
              <span class="font-semibold text-emerald-700">{{ progressPercent(ws) }}%</span>
            </div>
            <div class="h-1.5 w-full overflow-hidden rounded-full bg-slate-100">
              <div
                class="h-full rounded-full bg-emerald-500 transition-all"
                :style="{ width: `${progressPercent(ws)}%` }"
              />
            </div>
          </div>

          <!-- Badges -->
          <div class="mt-3 flex flex-wrap items-center gap-1.5">
            <span
              v-if="ws.hasUnpackagedChanges"
              class="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-700 ring-1 ring-amber-200"
            >
              <AlertCircle class="h-3 w-3" />
              本地有未打包修改
            </span>
            <span
              v-else
              class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 ring-1 ring-emerald-200"
            >
              <PackageCheck class="h-3 w-3" />
              已与 .tmpre 同步
            </span>

            <span
              v-if="ws.pendingNoteCount > 0"
              class="inline-flex items-center gap-1 rounded-full bg-sky-50 px-2 py-0.5 text-[10px] font-semibold text-sky-700 ring-1 ring-sky-200"
            >
              <MessageSquareText class="h-3 w-3" />
              待处理备注 {{ ws.pendingNoteCount }}/{{ ws.totalNoteCount }}
            </span>
            <span
              v-else-if="ws.totalNoteCount > 0"
              class="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-500"
            >
              <CheckCircle2 class="h-3 w-3 text-emerald-600" />
              备注已全部处理 ({{ ws.totalNoteCount }})
            </span>
          </div>

          <div class="mt-3.5 flex items-center justify-between border-t border-slate-100 pt-2.5 text-[11px] text-slate-400">
            <span class="inline-flex items-center gap-1">
              <Clock class="h-3 w-3" />
              {{ formatTime(ws.updatedAt) }}
            </span>
            <span class="font-semibold text-emerald-600 group-hover:underline">进入编辑 →</span>
          </div>
        </div>
      </div>
    </div>

    <!-- Duplicate / Existing Package Import Modal -->
    <div
      v-if="props.pendingInspection"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4 backdrop-blur-[1px]"
    >
      <div class="w-full max-w-lg rounded-xl border border-slate-200 bg-white shadow-xl">
        <div class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
          <div class="flex items-center gap-2">
            <AlertCircle class="h-4 w-4 text-amber-500" />
            <h3 class="text-sm font-bold text-slate-900">检测到本机已有同源预组工作区</h3>
          </div>
          <button
            type="button"
            class="rounded-md p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
            @click="emit('cancel-inspection')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <div class="space-y-3 px-5 py-4 text-xs text-slate-600">
          <div class="rounded-lg border border-slate-200 bg-slate-50 p-3">
            <div class="flex items-center justify-between gap-2">
              <span class="font-bold text-slate-900">{{ props.pendingInspection.title }}</span>
              <span class="rounded bg-white px-1.5 py-0.5 font-mono text-[10px] font-semibold text-slate-600 ring-1 ring-slate-200">
                v{{ props.pendingInspection.revision }}
              </span>
            </div>
            <p class="mt-1 text-[11px] text-slate-500">
              共 {{ props.pendingInspection.nodeCount }} 章（含正文 {{ props.pendingInspection.fragmentCount }} · 并行 {{ props.pendingInspection.parallelNodeCount }}）· {{ props.pendingInspection.noteCount }} 条备注 · {{ props.pendingInspection.variableCount }} 个变量 · {{ props.pendingInspection.presetCount }} 个方案
            </p>
          </div>

          <div
            v-if="props.pendingInspection.existingByPackage"
            class="rounded-lg border border-amber-200 bg-amber-50/70 p-3"
          >
            <div class="font-semibold text-amber-900">
              同一预组包（Package）已在本机导入过：
            </div>
            <div class="mt-1 flex items-center justify-between text-[11px] text-amber-800">
              <span>
                「{{ props.pendingInspection.existingByPackage.title }}」· 已完成 {{ props.pendingInspection.existingByPackage.doneNodeCount }}/{{ props.pendingInspection.existingByPackage.totalNodeCount }} 章
              </span>
              <span v-if="props.pendingInspection.existingByPackage.hasUnpackagedChanges" class="font-semibold text-rose-700">
                有本地未打包修改
              </span>
            </div>
          </div>

          <div
            v-else-if="props.pendingInspection.existingByProject.length > 0"
            class="rounded-lg border border-sky-200 bg-sky-50/70 p-3"
          >
            <div class="font-semibold text-sky-900">
              同一项目（Project）在本机已有 {{ props.pendingInspection.existingByProject.length }} 个历史版本工作区：
            </div>
            <div class="mt-1.5 max-h-28 space-y-1 overflow-y-auto">
              <div
                v-for="item in props.pendingInspection.existingByProject"
                :key="item.workspaceId"
                class="flex items-center justify-between rounded bg-white/80 px-2 py-1 text-[11px]"
              >
                <span class="truncate font-medium text-slate-700">
                  {{ item.title }} (v{{ item.revision }}) · {{ item.doneNodeCount }}/{{ item.totalNodeCount }} 章
                </span>
                <button
                  type="button"
                  class="shrink-0 font-semibold text-emerald-700 hover:underline"
                  @click="emit('open-workspace', item.workspaceId)"
                >
                  打开此工作区
                </button>
              </div>
            </div>
          </div>

          <p class="text-[11px] text-slate-500">
            为了防止覆盖你已做的本机编辑，你可以直接继续打开已有工作区，或作为独立新副本重新导入该文件。
          </p>
        </div>

        <div class="flex items-center justify-end gap-2 border-t border-slate-200 px-5 py-3">
          <button
            type="button"
            class="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-50"
            @click="emit('cancel-inspection')"
          >
            取消
          </button>
          <button
            type="button"
            class="rounded-lg border border-emerald-300 bg-emerald-50 px-3 py-1.5 text-xs font-semibold text-emerald-700 hover:bg-emerald-100 disabled:opacity-50"
            :disabled="importing"
            @click="emit('confirm-import-copy')"
          >
            作为独立新副本导入
          </button>
          <button
            v-if="props.pendingInspection.existingByPackage"
            type="button"
            class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-700"
            @click="emit('open-workspace', props.pendingInspection.existingByPackage.workspaceId)"
          >
            打开已有本机工作区
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
