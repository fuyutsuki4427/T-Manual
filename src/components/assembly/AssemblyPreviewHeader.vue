<script setup lang="ts">
import {
  BookOpen,
  Check,
  CheckCircle2,
  ExternalLink,
  Eye,
  GitBranch,
  Image as ImageIcon,
  Sparkles,
} from 'lucide-vue-next';
import type { LanguageDto, NodeSummary, TreeNode } from '../../types/api';
import { tagBadgeStyle } from '../../utils/tags';
import AssemblyLangSelectorCard from './AssemblyLangSelectorCard.vue';

defineProps<{
  languages?: LanguageDto[];
  effectiveLang: string;
  isNonDefaultLang: boolean;
  activeLangName: string;
  fallbackToDefaultLang: boolean;
  missingTargetLangCount: number;
  fallbackNodeCount: number;
  previewMode: 'single' | 'flow';
  singleSubView: 'html' | 'text' | 'images';
  flowSubView: 'html' | 'text';
  orderedCheckedCount: number;
  hasImageCache: boolean;
  focusedImageCount: number;
  focusedNode: NodeSummary | null;
  isFocusedChecked: boolean;
  focusedParallelSiblings: { parentId: number; options: TreeNode[] } | null;
  previewNodeId: number | null;
  checkedIds: Set<number>;
}>();

const emit = defineEmits<{
  (e: 'change-lang', lang: string): void;
  (e: 'update:fallbackToDefaultLang', value: boolean): void;
  (e: 'update:previewMode', mode: 'single' | 'flow'): void;
  (e: 'update:singleSubView', view: 'html' | 'text' | 'images'): void;
  (e: 'update:flowSubView', view: 'html' | 'text'): void;
  (e: 'toggle-focused-selection'): void;
  (e: 'jump-to-editor', nodeId: number): void;
  (e: 'select-preview-node', nodeId: number): void;
}>();
</script>

<template>
  <div class="border-b border-slate-200 bg-white px-4 py-2.5 space-y-2.5">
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
      <!-- Primary Mode Tabs: Single Chapter Compare vs Full Assembled Flow -->
      <div class="flex max-w-full flex-wrap items-center gap-1 rounded-lg bg-slate-100 p-0.5 text-xs">
        <button
          type="button"
          class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
          :class="previewMode === 'single' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
          @click="emit('update:previewMode', 'single')"
        >
          <Eye class="h-3.5 w-3.5 shrink-0" />
          单章边看边选
        </button>
        <button
          type="button"
          class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-md px-3 py-1 font-medium transition-colors"
          :class="previewMode === 'flow' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600 hover:text-slate-900'"
          @click="emit('update:previewMode', 'flow')"
        >
          <BookOpen class="h-3.5 w-3.5 shrink-0" />
          整份组装流预览
          <span
            class="rounded-full px-1.5 py-0.1 text-[10px] font-semibold"
            :class="
              orderedCheckedCount > 0
                ? 'bg-blue-100 text-blue-700'
                : 'bg-slate-200 text-slate-500'
            "
          >
            {{ orderedCheckedCount }}
          </span>
        </button>
      </div>

      <!-- Sub-View Switcher -->
      <div class="flex flex-wrap items-center gap-1 rounded-lg border border-slate-200 bg-slate-50 p-0.5 text-[11px]">
        <button
          type="button"
          class="inline-flex items-center gap-1 whitespace-nowrap rounded px-2.5 py-1 font-medium transition-colors"
          :class="
            (previewMode === 'single' ? singleSubView : flowSubView) === 'html'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-500 hover:text-slate-800'
          "
          @click="previewMode === 'single' ? emit('update:singleSubView', 'html') : emit('update:flowSubView', 'html')"
        >
          <Eye class="h-3 w-3 shrink-0" />
          图文视觉
        </button>
        <button
          type="button"
          class="inline-flex items-center gap-1 whitespace-nowrap rounded px-2.5 py-1 font-medium transition-colors"
          :class="
            (previewMode === 'single' ? singleSubView : flowSubView) === 'text'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-500 hover:text-slate-800'
          "
          @click="previewMode === 'single' ? emit('update:singleSubView', 'text') : emit('update:flowSubView', 'text')"
        >
          <Sparkles class="h-3 w-3 shrink-0 text-emerald-600" />
          变量替换对照
        </button>
        <button
          v-if="previewMode === 'single'"
          type="button"
          class="inline-flex items-center gap-1 whitespace-nowrap rounded px-2.5 py-1 font-medium transition-colors"
          :class="
            singleSubView === 'images'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-500 hover:text-slate-800'
          "
          @click="emit('update:singleSubView', 'images')"
        >
          <ImageIcon class="h-3 w-3 shrink-0 text-blue-600" />
          本章图片
          <span
            v-if="hasImageCache"
            class="rounded-full bg-blue-100 px-1.5 py-0.1 text-[10px] font-semibold text-blue-700"
          >
            {{ focusedImageCount }}
          </span>
        </button>
      </div>
    </div>

    <!-- Single-Chapter Header Context + Parallel Quick-Compare Switcher -->
    <div
      v-if="previewMode === 'single' && focusedNode"
      class="space-y-2 border-t border-slate-100 pt-2"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
          <span
            v-if="focusedNode.kind === 'parallel'"
            class="inline-flex shrink-0 items-center gap-1 rounded-full bg-violet-100 px-2 py-0.5 text-[11px] font-medium text-violet-700"
          >
            <GitBranch class="h-3 w-3" />
            并行备选
          </span>
          <h3 class="truncate text-sm font-semibold text-slate-900">{{ focusedNode.title }}</h3>
          <span
            v-if="focusedNode.conditionNote"
            class="rounded-full bg-indigo-50 px-2 py-0.5 text-[11px] text-indigo-700"
          >
            {{ focusedNode.conditionNote }}
          </span>
          <span
            v-for="tag in focusedNode.tags"
            :key="tag"
            class="rounded px-1.5 py-0.5 text-[10px] font-medium ring-1"
            :class="tagBadgeStyle(tag, false)"
          >
            {{ tag }}
          </span>
        </div>

        <div class="flex shrink-0 flex-wrap items-center gap-1.5">
          <button
            v-if="focusedNode.hasFragment"
            type="button"
            class="inline-flex items-center gap-1 whitespace-nowrap rounded-md px-2.5 py-1 text-xs font-medium transition-colors"
            :class="
              isFocusedChecked
                ? 'bg-emerald-600 text-white hover:bg-emerald-700'
                : 'bg-blue-600 text-white hover:bg-blue-700'
            "
            @click="emit('toggle-focused-selection')"
          >
            <CheckCircle2 v-if="isFocusedChecked" class="h-3.5 w-3.5 shrink-0" />
            <Check v-else class="h-3.5 w-3.5 shrink-0" />
            {{ isFocusedChecked ? '已纳入组装' : '勾选纳入组装' }}
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-600 hover:bg-slate-50"
            title="返回模板编辑器查看或修改此章节的变量绑定"
            @click="emit('jump-to-editor', focusedNode.id)"
          >
            <ExternalLink class="h-3 w-3 shrink-0" />
            去编辑
          </button>
        </div>
      </div>

      <!-- Parallel Siblings Quick Switch Bar -->
      <div
        v-if="focusedParallelSiblings"
        class="flex flex-wrap items-center gap-1.5 rounded-lg border border-violet-200/80 bg-violet-50/60 px-2.5 py-1.5 text-[11px]"
      >
        <span class="inline-flex shrink-0 items-center gap-1 font-medium text-violet-800">
          <GitBranch class="h-3 w-3" />
          同组并行快速切换对比：
        </span>
        <button
          v-for="opt in focusedParallelSiblings.options"
          :key="opt.id"
          type="button"
          class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors"
          :class="
            previewNodeId === opt.id
              ? 'border-violet-600 bg-violet-600 text-white shadow-2xs'
              : checkedIds.has(opt.id)
                ? 'border-violet-300 bg-violet-100 text-violet-900 hover:bg-violet-200/70'
                : 'border-violet-200 bg-white text-slate-700 hover:border-violet-400'
          "
          @click="emit('select-preview-node', opt.id)"
        >
          <CheckCircle2 v-if="checkedIds.has(opt.id)" class="h-3 w-3 shrink-0" />
          <span class="max-w-[160px] truncate">{{ opt.title }}</span>
        </button>
      </div>
    </div>
  </div>
</template>
