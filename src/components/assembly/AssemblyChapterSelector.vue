<script setup lang="ts">
import { ref } from 'vue';
import {
  CheckCheck,
  Compass,
  GitBranch,
  History,
  Layers,
  PackagePlus,
  Search,
  Tag,
  Trash2,
  X,
} from 'lucide-vue-next';
import type { LanguageDto, TreeNode } from '../../types/api';
import { tagBadgeStyle } from '../../utils/tags';
import AssemblyTreeBranch from '../AssemblyTreeBranch.vue';
import AssemblyLangSelectorCard from './AssemblyLangSelectorCard.vue';

defineProps<{
  isPreassemblyMode: boolean;
  languages?: LanguageDto[];
  effectiveLang: string;
  isNonDefaultLang: boolean;
  activeLangName: string;
  fallbackToDefaultLang: boolean;
  missingTargetLangCount: number;
  fallbackNodeCount: number;
  selectedCount: number;
  checkedSize: number;
  validSavedCount: number;
  searchQuery: string;
  treeFilter: 'all' | 'selected' | 'parallel';
  parallelGroupCount: number;
  unselectedParallelGroupCount: number;
  allTagStats: { name: string; count: number }[];
  selectedFilterTag: string | null;
  visibleTree: TreeNode[];
  checkedIds: Set<number>;
  expandedIds: Set<number>;
  multiSelectParents: Set<number>;
  previewNodeId: number | null;
  highlightedNodeIds: Set<number> | null;
  chapterNoteCounts?: Record<number, number>;
}>();

const emit = defineEmits<{
  (e: 'leave-preassembly'): void;
  (e: 'enter-preassembly'): void;
  (e: 'change-lang', lang: string): void;
  (e: 'update:fallbackToDefaultLang', value: boolean): void;
  (e: 'restore-last-selection'): void;
  (e: 'select-all-normal'): void;
  (e: 'clear-all'): void;
  (e: 'update:searchQuery', value: string): void;
  (e: 'update:treeFilter', value: 'all' | 'selected' | 'parallel'): void;
  (e: 'update:selectedFilterTag', tag: string | null): void;
  (e: 'select-by-tag', tag: string): void;
  (e: 'jump-unselected-parallel'): void;
  (e: 'toggle-normal', node: TreeNode): void;
  (e: 'toggle-parallel', payload: { parentId: number; node: TreeNode }): void;
  (e: 'toggle-parallel-multi', parentId: number): void;
  (e: 'toggle-expand', nodeId: number): void;
  (e: 'focus-preview', node: TreeNode): void;
}>();

const treeScrollRef = ref<HTMLElement | null>(null);

defineExpose({
  getTreeScrollElement: () => treeScrollRef.value,
});
</script>

<template>
  <!-- Top Controls -->
  <div class="border-b border-slate-200 p-3 space-y-2.5">
    <!-- Mode Switcher: Regular Assembly vs PM Pre-Assembly -->
    <div class="grid grid-cols-2 gap-1 rounded-lg bg-slate-100 p-1 text-xs font-semibold">
      <button
        type="button"
        class="inline-flex items-center justify-center gap-1 rounded-md py-1.5 transition-colors"
        :class="
          !isPreassemblyMode
            ? 'bg-white text-blue-700 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'
        "
        @click="emit('leave-preassembly')"
      >
        <Layers class="h-3.5 w-3.5 shrink-0" />
        常规组装
      </button>
      <button
        type="button"
        class="inline-flex items-center justify-center gap-1 rounded-md py-1.5 transition-colors"
        :class="
          isPreassemblyMode
            ? 'bg-indigo-600 text-white shadow-2xs'
            : 'text-slate-600 hover:text-indigo-700'
        "
        @click="emit('enter-preassembly')"
      >
        <PackagePlus class="h-3.5 w-3.5 shrink-0" />
        发起预组
      </button>
    </div>

    <AssemblyLangSelectorCard
      :languages="languages"
      :effective-lang="effectiveLang"
      :is-non-default-lang="isNonDefaultLang"
      :active-lang-name="activeLangName"
      :fallback-to-default-lang="fallbackToDefaultLang"
      :missing-target-lang-count="missingTargetLangCount"
      :fallback-node-count="fallbackNodeCount"
      @change-lang="emit('change-lang', $event)"
      @update:fallback-to-default-lang="emit('update:fallbackToDefaultLang', $event)"
    />

    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-1.5">
        <Layers class="h-4 w-4 shrink-0" :class="isPreassemblyMode ? 'text-indigo-600' : 'text-blue-600'" />
        <h2 class="truncate text-xs font-semibold uppercase tracking-wider text-slate-700">
          {{ isPreassemblyMode ? '预组章节选择' : '组装章节选择' }}
        </h2>
        <span
          class="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-semibold"
          :class="isPreassemblyMode ? 'bg-indigo-100 text-indigo-700' : 'bg-blue-100 text-blue-700'"
        >
          已选 {{ selectedCount }}
        </span>
      </div>
    </div>

    <!-- Primary Quick Actions -->
    <div class="flex flex-wrap items-center gap-1.5">
      <button
        v-if="!isPreassemblyMode"
        type="button"
        class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-2 py-1 text-[11px] font-medium transition-colors"
        :class="
          validSavedCount > 0
            ? 'border-blue-300 bg-blue-50 text-blue-700 hover:bg-blue-100'
            : 'cursor-not-allowed border-slate-200 bg-slate-50 text-slate-400'
        "
        :disabled="validSavedCount === 0"
        :title="
          validSavedCount > 0
            ? `恢复上一次组装勾选的 ${validSavedCount} 个章节及并行多选设置`
            : '暂无可恢复的上次勾选记录'
        "
        @click="emit('restore-last-selection')"
      >
        <History class="h-3 w-3 shrink-0" />
        恢复上次勾选
        <span v-if="validSavedCount > 0" class="rounded bg-blue-600 px-1 py-0.1 text-[10px] text-white">
          {{ validSavedCount }}
        </span>
      </button>

      <button
        type="button"
        class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-50"
        title="一键勾选全部常规章节（并行备选组保留由你手动选择）"
        @click="emit('select-all-normal')"
      >
        <CheckCheck class="h-3 w-3 shrink-0 text-emerald-600" />
        全选常规章
      </button>

      <button
        type="button"
        class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2 py-1 text-[11px] text-slate-500 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600 disabled:opacity-40"
        :disabled="checkedSize === 0"
        @click="emit('clear-all')"
      >
        <Trash2 class="h-3 w-3 shrink-0" />
        清空
      </button>
    </div>

    <!-- Search -->
    <div class="relative">
      <Search class="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
      <input
        :value="searchQuery"
        type="text"
        placeholder="搜索章节标题、标签、正文..."
        class="w-full rounded-md border border-slate-200 bg-slate-50 py-1.5 pl-8 pr-7 text-xs text-slate-800 placeholder-slate-400 focus:border-blue-500 focus:bg-white focus:outline-none"
        @input="emit('update:searchQuery', ($event.target as HTMLInputElement).value)"
      />
      <button
        v-if="searchQuery"
        type="button"
        class="absolute right-2 top-2 text-slate-400 hover:text-slate-600"
        @click="emit('update:searchQuery', '')"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>

    <!-- Filter Pills -->
    <div class="flex flex-wrap items-center gap-1 text-[11px]">
      <button
        type="button"
        class="rounded px-2 py-0.5 transition-colors"
        :class="treeFilter === 'all' ? 'bg-slate-800 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
        @click="emit('update:treeFilter', 'all')"
      >
        全部
      </button>
      <button
        type="button"
        class="rounded px-2 py-0.5 transition-colors"
        :class="treeFilter === 'selected' ? 'bg-blue-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
        @click="emit('update:treeFilter', 'selected')"
      >
        已选 ({{ selectedCount }})
      </button>
      <button
        type="button"
        class="rounded px-2 py-0.5 transition-colors"
        :class="treeFilter === 'parallel' ? 'bg-violet-600 text-white' : 'bg-slate-100 text-slate-600 hover:bg-slate-200'"
        @click="emit('update:treeFilter', 'parallel')"
      >
        并行组 ({{ parallelGroupCount }})
      </button>
    </div>

    <!-- Tag Quick-Filter & Quick-Check -->
    <div v-if="allTagStats.length > 0" class="border-t border-slate-100 pt-2 space-y-1.5">
      <div class="flex flex-wrap items-center justify-between gap-1 text-[11px]">
        <span class="inline-flex items-center gap-1 text-slate-500">
          <Tag class="h-3 w-3 text-slate-400" />
          按标签筛选 / 快选
        </span>
        <div class="flex items-center gap-2">
          <button
            v-if="selectedFilterTag"
            type="button"
            class="font-medium text-blue-600 hover:text-blue-800"
            @click="emit('select-by-tag', selectedFilterTag)"
          >
            + 勾选匹配章
          </button>
          <button
            v-if="selectedFilterTag"
            type="button"
            class="text-slate-400 hover:text-slate-700"
            @click="emit('update:selectedFilterTag', null)"
          >
            清除
          </button>
        </div>
      </div>
      <div class="flex max-h-16 flex-wrap gap-1 overflow-y-auto pr-0.5">
        <button
          v-for="item in allTagStats"
          :key="item.name"
          type="button"
          class="inline-flex max-w-full items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium ring-1 transition-colors"
          :class="tagBadgeStyle(item.name, selectedFilterTag === item.name)"
          @click="emit('update:selectedFilterTag', selectedFilterTag === item.name ? null : item.name)"
        >
          <span class="truncate">{{ item.name }}</span>
          <span class="opacity-75">{{ item.count }}</span>
        </button>
      </div>
    </div>

    <!-- Parallel Group Progress Banner -->
    <div
      v-if="parallelGroupCount > 0"
      class="flex flex-wrap items-center justify-between gap-1.5 rounded-lg border px-2.5 py-1.5 text-[11px]"
      :class="
        unselectedParallelGroupCount > 0
          ? 'border-violet-200 bg-violet-50/80 text-violet-900'
          : 'border-emerald-200 bg-emerald-50/70 text-emerald-800'
      "
    >
      <span class="inline-flex items-center gap-1 font-medium">
        <GitBranch class="h-3.5 w-3.5 shrink-0" />
        <template v-if="unselectedParallelGroupCount > 0">
          还有 {{ unselectedParallelGroupCount }} / {{ parallelGroupCount }} 组并行章未选
        </template>
        <template v-else>
          全部 {{ parallelGroupCount }} 组并行备选已完成选择
        </template>
      </span>
      <button
        v-if="unselectedParallelGroupCount > 0"
        type="button"
        class="inline-flex shrink-0 items-center gap-0.5 rounded bg-violet-600 px-2 py-0.5 text-[10px] font-medium text-white hover:bg-violet-700"
        @click="emit('jump-unselected-parallel')"
      >
        <Compass class="h-3 w-3" />
        定位未选组
      </button>
    </div>
  </div>

  <!-- Tree Selector Body -->
  <div ref="treeScrollRef" class="flex-1 overflow-x-hidden overflow-y-auto p-2">
    <div v-if="visibleTree.length === 0" class="py-14 text-center text-xs text-slate-400">
      暂无匹配的章节
    </div>
    <AssemblyTreeBranch
      v-else
      :items="visibleTree"
      :parent-id="null"
      :depth="0"
      :checked-ids="checkedIds"
      :expanded-ids="expandedIds"
      :multi-select-parents="multiSelectParents"
      :preview-node-id="previewNodeId"
      :highlighted-node-ids="highlightedNodeIds"
      :allow-empty-selection="isPreassemblyMode"
      :chapter-note-counts="isPreassemblyMode ? chapterNoteCounts : undefined"
      @toggle-normal="emit('toggle-normal', $event)"
      @toggle-parallel="emit('toggle-parallel', $event)"
      @toggle-parallel-multi="emit('toggle-parallel-multi', $event)"
      @toggle-expand="emit('toggle-expand', $event)"
      @focus-preview="emit('focus-preview', $event)"
    />
  </div>

  <!-- Footer Hint -->
  <div class="border-t border-slate-100 px-3 py-2 text-[11px] text-slate-400">
    点击任意章节可在中间实时预览；勾选左侧圆圈/方框纳入组装
  </div>
</template>
