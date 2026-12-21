<script setup lang="ts">
import {
  Archive,
  ArrowLeft,
  ClipboardPlus,
  Globe,
  Layers,
  ListOrdered,
  SlidersHorizontal,
} from 'lucide-vue-next';
import type { LanguageDto } from '../types/api';

defineProps<{
  workspaceId?: string;
  projectTitle?: string;
  hasProjectState: boolean;
  saveError: string | null;
  saving: boolean;
  packaging: boolean;
  exporting: boolean;
  wordCount: number;
  activeView: 'editor' | 'assembly' | 'library';
  isCaptureRunning: boolean;
  captureStagedCount: number;
  languages: LanguageDto[];
  activeLang: string;
  activePresetName: string;
  copyQueueCount: number;
}>();

const emit = defineEmits<{
  (e: 'leave-project'): void;
  (e: 'retry-save'): void;
  (e: 'export-package'): void;
  (e: 'export-project-word'): void;
  (e: 'switch-view', view: 'editor' | 'assembly' | 'library'): void;
  (e: 'open-capture'): void;
  (e: 'select-lang', code: string): void;
  (e: 'open-language-modal'): void;
  (e: 'open-preset-modal'): void;
  (e: 'toggle-queue'): void;
  (e: 'open-backup-modal'): void;
}>();
</script>

<template>
  <header class="flex h-12 shrink-0 items-center justify-between gap-3 border-b border-slate-200 bg-white px-4 shadow-2xs">
    <div class="flex min-w-0 items-center gap-2.5">
      <div class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-blue-600 text-xs font-bold text-white shadow-xs">
        TM
      </div>
      <div class="flex min-w-0 items-baseline gap-2">
        <span class="shrink-0 text-sm font-bold tracking-tight text-slate-900">T-Manual</span>
        <span class="truncate text-xs text-slate-500" :title="projectTitle">
          {{ workspaceId ? projectTitle ?? '预组项目' : '说明书离线模板库' }}
        </span>
      </div>
    </div>

    <div class="flex shrink-0 items-center gap-2">
      <template v-if="workspaceId">
        <button class="rounded-md border border-slate-200 px-3 py-1.5 text-xs hover:bg-slate-50" @click="emit('leave-project')">
          返回预组项目
        </button>
        <button v-if="saveError" class="text-xs text-rose-700" :title="saveError" @click="emit('retry-save')">
          保存失败，重试
        </button>
        <span v-else-if="hasProjectState" class="text-xs text-emerald-700">
          {{ saving ? '正在保存' : '本地自动保存' }}
        </span>
        <button
          class="rounded-md border border-indigo-200 bg-indigo-50 px-3 py-1.5 text-xs text-indigo-700 disabled:opacity-50"
          :disabled="!hasProjectState || packaging"
          @click="emit('export-package')"
        >
          {{ packaging ? '正在打包' : '另存预组包' }}
        </button>
        <button
          class="rounded-md bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-50"
          :disabled="!wordCount || exporting"
          @click="emit('export-project-word')"
        >
          导出 Word · {{ wordCount }} 章
        </button>
      </template>

      <button
        v-else
        class="rounded-md border border-indigo-200 bg-indigo-50 px-3 py-1.5 text-xs font-semibold text-indigo-700 hover:bg-indigo-100"
        @click="emit('switch-view', activeView === 'library' ? 'editor' : 'library')"
      >
        {{ activeView === 'library' ? '返回模板编辑' : '预组项目' }}
      </button>

      <button
        v-if="!workspaceId"
        type="button"
        class="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md border px-3 py-1.5 text-xs font-semibold transition-colors"
        :class="
          activeView === 'assembly'
            ? 'border-violet-600 bg-violet-600 text-white shadow-xs hover:bg-violet-700'
            : 'border-violet-300 bg-violet-50 text-violet-700 hover:bg-violet-100'
        "
        @click="emit('switch-view', activeView === 'assembly' ? 'editor' : 'assembly')"
      >
        <ArrowLeft v-if="activeView === 'assembly'" class="h-3.5 w-3.5 shrink-0" />
        <Layers v-else class="h-3.5 w-3.5 shrink-0" />
        {{ activeView === 'assembly' ? '返回模板编辑' : '说明书组装' }}
      </button>

      <button
        type="button"
        class="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md border px-3 py-1.5 text-xs font-semibold transition-colors"
        :class="
          isCaptureRunning
            ? 'border-emerald-500 bg-emerald-50 text-emerald-700 hover:bg-emerald-100'
            : captureStagedCount > 0
              ? 'border-sky-300 bg-sky-50 text-sky-700 hover:bg-sky-100'
              : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'
        "
        title="开启连续采集悬浮窗或在批量整理台集中入库"
        @click="emit('open-capture')"
      >
        <span
          v-if="isCaptureRunning"
          class="h-2 w-2 shrink-0 rounded-full bg-emerald-500 animate-pulse"
        />
        <ClipboardPlus v-else class="h-3.5 w-3.5 shrink-0 text-sky-600" />
        {{ isCaptureRunning ? '连续采集中' : '连续采集' }}
        <span
          v-if="captureStagedCount > 0"
          class="rounded-full px-1.5 py-0.2 text-[10px] font-bold text-white"
          :class="isCaptureRunning ? 'bg-emerald-600' : 'bg-sky-600'"
        >
          {{ captureStagedCount }}
        </span>
      </button>

      <!-- Global Active Language Switcher -->
      <div
        v-if="languages.length > 0"
        class="inline-flex shrink-0 items-center overflow-hidden rounded-md border border-slate-200 bg-slate-50 text-xs"
        title="切换当前工作区语种"
      >
        <span class="inline-flex items-center gap-1 border-r border-slate-200 px-2 py-1.5 text-slate-500">
          <Globe class="h-3.5 w-3.5 text-blue-600" />
        </span>
        <select
          :value="activeLang"
          class="bg-transparent py-1.5 pl-2 pr-1.5 text-xs font-semibold text-slate-800 focus:outline-none"
          @change="emit('select-lang', ($event.target as HTMLSelectElement).value)"
        >
          <option v-for="l in languages" :key="l.code" :value="l.code">
            {{ l.name }} ({{ l.code }})
          </option>
        </select>
        <button
          type="button"
          class="border-l border-slate-200 px-2 py-1.5 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-blue-700"
          title="管理或新增自定义语种"
          @click="emit('open-language-modal')"
        >
          管理
        </button>
      </div>

      <button
        type="button"
        class="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
        :title="`机型方案：${activePresetName}`"
        @click="emit('open-preset-modal')"
      >
        <SlidersHorizontal class="h-3.5 w-3.5 shrink-0 text-blue-600" />
        <span class="max-w-[180px] truncate">机型方案：{{ activePresetName }}</span>
      </button>

      <button
        type="button"
        class="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md border px-3 py-1.5 text-xs font-medium transition-colors"
        :class="
          copyQueueCount > 0
            ? 'border-blue-300 bg-blue-50 text-blue-700 hover:bg-blue-100'
            : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'
        "
        @click="emit('toggle-queue')"
      >
        <ListOrdered class="h-3.5 w-3.5 shrink-0" />
        按序复制队列
        <span
          v-if="copyQueueCount > 0"
          class="rounded-full bg-blue-600 px-1.5 py-0.2 text-[10px] font-semibold text-white"
        >
          {{ copyQueueCount }}
        </span>
      </button>

      <button
        v-if="!workspaceId"
        type="button"
        class="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        @click="emit('open-backup-modal')"
      >
        <Archive class="h-3.5 w-3.5 shrink-0 text-slate-500" />
        备份 / 恢复
      </button>
    </div>
  </header>
</template>
