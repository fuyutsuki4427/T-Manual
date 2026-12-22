<script setup lang="ts">
import { computed } from 'vue';
import {
  ChevronDown,
  ChevronRight,
  Folder,
  FolderOpen,
  FolderPlus,
  ListTree,
  Settings2,
} from 'lucide-vue-next';
import type { PlatformDto } from '../../types/api';
import { getPlatformTheme } from '../../utils/platforms';

const props = defineProps<{
  platform: PlatformDto;
  expanded: boolean;
  totalCount: number;
  visibleCount: number;
  hasActiveFilters: boolean;
  isFocused?: boolean;
  isDragActive?: boolean;
  isDropInside?: boolean;
  isDropEnd?: boolean;
  showCountRatio?: boolean;
}>();

const emit = defineEmits<{
  (e: 'toggle-expand', platformId: number): void;
  (e: 'create-chapter', platformId: number): void;
  (e: 'import-toc', platformId: number): void;
  (e: 'edit-platform', platformId: number): void;
}>();

const theme = computed(() => getPlatformTheme(props.platform.color));

const headerTooltip = computed(() => {
  const parts = [props.platform.name];
  if (props.platform.code) parts.push(`[${props.platform.code}]`);
  if (props.platform.description) parts.push(`· ${props.platform.description}`);
  return parts.join(' ');
});
</script>

<template>
  <section
    class="overflow-hidden rounded-xl border bg-white transition-all duration-150"
    :class="
      isDropInside
        ? theme.dropRing
        : isFocused
          ? theme.cardBorderActive
          : theme.cardBorder
    "
    :data-platform-card-id="platform.id"
  >
    <!-- Mega-Folder Header -->
    <div
      class="group relative flex cursor-pointer select-none items-center gap-2 px-2.5 py-2 transition-colors"
      :class="[
        theme.headerBg,
        theme.headerHover,
        expanded ? 'border-b border-slate-200/70' : '',
      ]"
      :data-platform-drop-id="platform.id"
      :title="headerTooltip"
      @click="emit('toggle-expand', platform.id)"
    >
      <!-- Left Accent Bar -->
      <span class="absolute inset-y-0 left-0 w-1" :class="theme.accentBar" />

      <!-- Expand Chevron -->
      <span class="ml-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded text-slate-400 transition-colors group-hover:text-slate-700">
        <ChevronDown v-if="expanded" class="h-3.5 w-3.5" />
        <ChevronRight v-else class="h-3.5 w-3.5" />
      </span>

      <!-- Folder Icon Tile -->
      <div
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg transition-transform duration-150 group-hover:scale-[1.03]"
        :class="theme.iconTile"
      >
        <FolderOpen v-if="expanded" class="h-3.5 w-3.5" />
        <Folder v-else class="h-3.5 w-3.5" />
      </div>

      <!-- Title & Metadata -->
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-1.5">
          <span class="truncate text-[12.5px] font-bold leading-tight" :class="theme.titleText">
            {{ platform.name }}
          </span>
          <span
            v-if="platform.code"
            class="shrink-0 rounded px-1 py-0 text-[9px] font-bold leading-4 ring-1"
            :class="theme.codeBadge"
          >
            {{ platform.code }}
          </span>
          <span
            v-if="platform.isDefault"
            class="shrink-0 rounded bg-white/80 px-1 py-0 text-[9px] font-semibold leading-4 text-emerald-700 ring-1 ring-emerald-200/90"
          >
            默认
          </span>
        </div>
        <p
          v-if="platform.description"
          class="mt-0.5 truncate text-[10px] leading-tight text-slate-500"
        >
          {{ platform.description }}
        </p>
      </div>

      <!-- Right: Count Pill (normal) + Hover Quick Actions -->
      <div class="flex shrink-0 items-center gap-1">
        <div
          class="hidden items-center gap-0.5 rounded-md bg-white/90 p-0.5 shadow-2xs ring-1 ring-slate-200/80 group-hover:flex"
          @click.stop
        >
          <button
            type="button"
            class="rounded p-1 text-slate-500 transition-colors hover:bg-blue-50 hover:text-blue-700"
            :title="`在「${platform.name}」下新建根章节`"
            @click="emit('create-chapter', platform.id)"
          >
            <FolderPlus class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            class="rounded p-1 text-slate-500 transition-colors hover:bg-blue-50 hover:text-blue-700"
            :title="`导入目录到「${platform.name}」`"
            @click="emit('import-toc', platform.id)"
          >
            <ListTree class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            class="rounded p-1 text-slate-500 transition-colors hover:bg-slate-100 hover:text-slate-800"
            :title="`编辑平台「${platform.name}」`"
            @click="emit('edit-platform', platform.id)"
          >
            <Settings2 class="h-3.5 w-3.5" />
          </button>
        </div>

        <span
          class="rounded-full px-1.5 py-0.5 text-[10px] font-semibold tabular-nums ring-1 group-hover:hidden"
          :class="theme.countBadge"
        >
          <template v-if="showCountRatio && hasActiveFilters">
            {{ visibleCount }}/{{ totalCount }}
          </template>
          <template v-else>
            {{ totalCount }} 章
          </template>
        </span>
      </div>
    </div>

    <!-- Drop-inside Banner -->
    <div
      v-if="isDropInside"
      class="flex items-center justify-center border-b border-blue-200 bg-blue-50/90 px-2.5 py-1 text-[11px] font-semibold text-blue-700"
    >
      松手移入「{{ platform.name }}」根目录
    </div>

    <!-- Expanded Body -->
    <div v-if="expanded" class="bg-white p-1.5 space-y-0.5">
      <template v-if="visibleCount > 0">
        <slot />
      </template>

      <!-- Empty Platform Prompt -->
      <div
        v-else-if="totalCount === 0"
        class="flex flex-col items-center justify-center rounded-lg border border-dashed border-slate-200 bg-slate-50/60 px-3 py-4 text-center"
        :data-platform-end-id="platform.id"
      >
        <p class="text-[11px] text-slate-500">该平台暂无章节模板</p>
        <p class="mt-0.5 text-[10px] text-slate-400">可新建章节、导入目录，或从其他平台长按拖入</p>
        <div class="mt-2.5 flex flex-wrap items-center justify-center gap-1.5">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md bg-blue-600 px-2.5 py-1 text-[11px] font-medium text-white transition-colors hover:bg-blue-700"
            @click="emit('create-chapter', platform.id)"
          >
            <FolderPlus class="h-3 w-3" />
            新建章
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-600 transition-colors hover:bg-slate-50 hover:text-blue-700"
            @click="emit('import-toc', platform.id)"
          >
            <ListTree class="h-3 w-3" />
            导入目录
          </button>
        </div>
      </div>

      <!-- Filtered Empty Hint -->
      <div
        v-else
        class="rounded-lg bg-slate-50/70 px-2.5 py-3 text-center text-[11px] text-slate-400"
      >
        当前筛选条件下无匹配章节
      </div>

      <!-- Platform Root-End Drop Zone when dragging -->
      <div
        v-if="isDragActive && visibleCount > 0"
        :data-platform-end-id="platform.id"
        class="mt-1.5 rounded-md border border-dashed px-2 py-1.5 text-center text-[11px] transition-colors"
        :class="
          isDropEnd
            ? 'border-blue-500 bg-blue-50 font-semibold text-blue-700'
            : 'border-slate-200 text-slate-400'
        "
      >
        {{ isDropEnd ? `松手移至「${platform.name}」根目录末尾` : `拖到此处移至「${platform.name}」根目录末尾` }}
      </div>
    </div>
  </section>
</template>
