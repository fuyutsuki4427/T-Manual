<script setup lang="ts">
import { computed } from 'vue';
import {
  AlertTriangle,
  CheckSquare,
  ChevronDown,
  ChevronRight,
  Copy,
  FileText,
  Folder,
  FolderOpen,
  GitBranch,
  Globe,
  Pencil,
  Plus,
  Square,
  Tag,
  Trash2,
  Unlink,
} from 'lucide-vue-next';
import type { LanguageDto, TreeNode } from '../types/api';
import { tagBadgeStyle } from '../utils/tags';

const props = defineProps<{
  node: TreeNode;
  depth: number;
  selectedNodeId: number | null;
  expandedIds: Set<number>;
  selectMode: boolean;
  checkedIds: Set<number>;
  activeTags: Set<string>;
  showNodeTags: boolean;
  pressingNodeId: number | null;
  draggedNodeId: number | null;
  dropTargetNodeId: number | null;
  dropTargetPosition: 'before' | 'inside' | 'after' | null;
  languages?: LanguageDto[];
  activeLang?: string;
}>();

const emit = defineEmits<{
  (e: 'select', id: number): void;
  (e: 'toggle-expand', id: number): void;
  (e: 'toggle-check', id: number): void;
  (e: 'open-add-menu', payload: { node: TreeNode; anchorRect: DOMRect }): void;
  (e: 'manage-tags', node: TreeNode): void;
  (e: 'edit-node', node: TreeNode): void;
  (e: 'duplicate-node', node: TreeNode): void;
  (e: 'delete-node', node: TreeNode): void;
  (e: 'row-pointer-down', payload: { node: TreeNode; event: PointerEvent }): void;
}>();

const isExpanded = computed(() => props.expandedIds.has(props.node.id));
const isSelected = computed(() => props.selectedNodeId === props.node.id);
const isChecked = computed(() => props.checkedIds.has(props.node.id));
const isParallel = computed(() => props.node.kind === 'parallel');
const hasChildren = computed(() => props.node.children.length > 0);
const langLabelMap = computed(() => {
  const map = new Map<string, string>();
  for (const l of props.languages ?? []) {
    map.set(l.code, l.shortLabel || l.code.toUpperCase());
  }
  return map;
});
const activeLangLabel = computed(() =>
  langLabelMap.value.get(props.activeLang ?? 'zh') ?? (props.activeLang ?? 'zh').toUpperCase(),
);
const availableLangs = computed(() => props.node.availableLangs ?? []);
const missingActiveLang = computed(
  () => availableLangs.value.length > 0 && !props.node.hasFragment,
);
const extraLangBadgeCount = computed(() => Math.max(0, availableLangs.value.length - 3));
const visibleLangBadges = computed(() =>
  availableLangs.value.slice(0, 3).map((code) => ({
    code,
    label: langLabelMap.value.get(code) ?? code.toUpperCase(),
    active: code === (props.activeLang ?? 'zh'),
  })),
);
const parallelChildCount = computed(
  () => props.node.children.filter((c) => c.kind === 'parallel').length
);
const isPressing = computed(
  () => props.pressingNodeId === props.node.id && props.draggedNodeId !== props.node.id
);
const isDragged = computed(() => props.draggedNodeId === props.node.id);
const activeDropPos = computed(() =>
  props.dropTargetNodeId === props.node.id ? props.dropTargetPosition : null
);
const primaryTag = computed(() => {
  if (props.node.tags.length === 0) return null;
  const matched = props.node.tags.find((t) => props.activeTags.has(t));
  return matched ?? props.node.tags[0];
});
const extraTagCount = computed(() => Math.max(0, props.node.tags.length - 1));
const allTagsTooltip = computed(() =>
  props.node.tags.length > 0 ? `标签：${props.node.tags.join('、')}` : ''
);

function onRowPointerDown(e: PointerEvent) {
  if (e.button !== 0) return;
  const target = e.target as HTMLElement | null;
  if (target?.closest('button, input')) return;
  emit('row-pointer-down', { node: props.node, event: e });
}

function onOpenAddMenu(e: MouseEvent) {
  const target = e.currentTarget as HTMLElement | null;
  if (!target) return;
  emit('open-add-menu', {
    node: props.node,
    anchorRect: target.getBoundingClientRect(),
  });
}
</script>

<template>
  <div>
    <div
      :data-tree-row-id="node.id"
      class="group relative flex items-center gap-1.5 rounded-md px-2 py-1 text-[13px] transition-colors select-none"
      :class="[
        draggedNodeId !== null ? 'cursor-grabbing' : 'cursor-pointer',
        isDragged
          ? 'opacity-45 bg-blue-50/50 text-blue-800 ring-1 ring-dashed ring-blue-400'
          : activeDropPos === 'inside'
            ? 'bg-blue-50/90 text-blue-900 ring-2 ring-blue-500'
            : isPressing
              ? 'bg-blue-50/70 text-blue-900 ring-1 ring-blue-300'
              : isParallel
                ? isSelected
                  ? 'border-l-2 border-violet-600 bg-violet-100/80 text-violet-950 font-medium ring-1 ring-violet-300'
                  : 'border-l-2 border-violet-400/80 bg-violet-50/45 text-slate-800 hover:bg-violet-50/90'
                : isSelected
                  ? 'bg-blue-50 text-blue-900 font-medium ring-1 ring-blue-200'
                  : 'text-slate-700 hover:bg-slate-100',
      ]"
      :style="{ paddingLeft: `${Math.min(depth, 6) * 14 + 8}px` }"
      @pointerdown="onRowPointerDown"
      @click="emit('select', node.id)"
    >
      <!-- Drop indicator lines -->
      <div
        v-if="activeDropPos === 'before'"
        class="pointer-events-none absolute left-2 right-2 -top-0.5 z-10 flex items-center"
      >
        <span class="h-2 w-2 -ml-1 rounded-full bg-blue-600 shadow-xs" />
        <span class="h-0.5 flex-1 rounded bg-blue-600" />
      </div>
      <div
        v-if="activeDropPos === 'after'"
        class="pointer-events-none absolute left-2 right-2 -bottom-0.5 z-10 flex items-center"
      >
        <span class="h-2 w-2 -ml-1 rounded-full bg-blue-600 shadow-xs" />
        <span class="h-0.5 flex-1 rounded bg-blue-600" />
      </div>

      <!-- Expand / Collapse -->
      <button
        type="button"
        class="flex h-4 w-4 shrink-0 items-center justify-center rounded hover:bg-slate-200/80 text-slate-400"
        :class="{ 'invisible': !hasChildren }"
        @click.stop="emit('toggle-expand', node.id)"
      >
        <ChevronDown v-if="isExpanded" class="h-3.5 w-3.5" />
        <ChevronRight v-else class="h-3.5 w-3.5" />
      </button>

      <!-- Multi-select checkbox (for Copy Queue) -->
      <button
        v-if="selectMode"
        type="button"
        class="shrink-0 text-slate-500 hover:text-blue-600 disabled:opacity-30"
        :disabled="!node.hasFragment"
        :title="node.hasFragment ? '勾选加入按序复制队列' : '该节点暂无片段'"
        @click.stop="emit('toggle-check', node.id)"
      >
        <CheckSquare v-if="isChecked" class="h-4 w-4 text-blue-600" />
        <Square v-else class="h-4 w-4" />
      </button>

      <!-- Icon -->
      <span class="relative shrink-0">
        <template v-if="isParallel">
          <GitBranch
            class="h-4 w-4"
            :class="node.hasFragment ? 'text-violet-600' : 'text-violet-400'"
          />
          <span
            v-if="node.hasFragment"
            class="absolute -bottom-0.5 -right-0.5 h-2 w-2 rounded-full bg-emerald-500 ring-1 ring-white"
            title="已录入说明书片段"
          />
        </template>
        <FileText
          v-else-if="node.hasFragment"
          class="h-4 w-4"
          :class="isSelected ? 'text-blue-600' : 'text-emerald-600'"
        />
        <FolderOpen
          v-else-if="hasChildren && isExpanded"
          class="h-4 w-4 text-slate-400"
        />
        <Folder v-else class="h-4 w-4 text-slate-400" />
      </span>

      <!-- Title & Meta -->
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-1">
          <span
            v-if="isParallel"
            class="shrink-0 rounded bg-violet-100 px-1 py-0.2 text-[10px] font-semibold text-violet-700 ring-1 ring-violet-200/80"
            title="同级备选并行子章节"
          >
            并行
          </span>
          <span class="min-w-0 flex-1 truncate" :title="node.title">{{ node.title }}</span>
          <span
            v-if="node.layoutColumns === 2"
            class="shrink-0 rounded bg-indigo-50 px-1 py-0 text-[9px] leading-4 font-semibold text-indigo-700 ring-1 ring-indigo-200/80"
            title="该章节已预设 Word 两栏排版"
          >
            两栏
          </span>
          <span
            v-if="missingActiveLang"
            class="shrink-0 rounded bg-amber-50 px-1 py-0 text-[9px] leading-4 font-semibold text-amber-700 ring-1 ring-amber-200"
            :title="`该章节暂无「${activeLangLabel}」内容（已有：${availableLangs.map((c) => langLabelMap.get(c) ?? c).join(' / ')}）`"
          >
            缺{{ activeLangLabel }}
          </span>
          <span
            v-else-if="availableLangs.length > 1 || (availableLangs.length === 1 && availableLangs[0] !== 'zh')"
            class="inline-flex shrink-0 items-center gap-0.5"
            :title="`已录入语种：${availableLangs.map((c) => langLabelMap.get(c) ?? c).join(' / ')}`"
          >
            <span
              v-for="badge in visibleLangBadges"
              :key="badge.code"
              class="rounded-sm px-1 py-0 text-[9px] leading-4 font-semibold"
              :class="badge.active ? 'bg-blue-100 text-blue-700' : 'bg-slate-100 text-slate-500'"
            >
              {{ badge.label }}
            </span>
            <span
              v-if="extraLangBadgeCount > 0"
              class="rounded-sm bg-slate-100 px-1 py-0 text-[9px] leading-4 font-medium text-slate-500"
            >
              +{{ extraLangBadgeCount }}
            </span>
          </span>
          <span
            v-if="showNodeTags && primaryTag"
            class="inline-flex shrink-0 items-center gap-0.5"
            :title="allTagsTooltip"
          >
            <span
              class="inline-flex max-w-[54px] items-center rounded-sm px-1 py-0 text-[10px] leading-4 font-medium ring-1"
              :class="tagBadgeStyle(primaryTag, activeTags.has(primaryTag))"
            >
              <span class="truncate">{{ primaryTag }}</span>
            </span>
            <span
              v-if="extraTagCount > 0"
              class="rounded-sm bg-slate-100 px-1 py-0 text-[9px] leading-4 font-medium text-slate-500 ring-1 ring-slate-200/80"
            >
              +{{ extraTagCount }}
            </span>
          </span>
          <span
            v-if="parallelChildCount > 0"
            class="shrink-0 rounded bg-violet-50 px-1 py-0.2 text-[10px] font-medium text-violet-700 ring-1 ring-violet-200/70"
            :title="`包含 ${parallelChildCount} 个并行备选子章节`"
          >
            {{ parallelChildCount }}并行
          </span>
          <span
            v-if="node.hasFragment && node.globalDecoupled"
            class="inline-flex shrink-0 items-center gap-0.5 rounded bg-orange-100 px-1 py-0.2 text-[10px] font-medium text-orange-800 ring-1 ring-orange-200/80"
            :title="
              node.globalPotentialCount > 0
                ? `已整体解耦全文变量（受全局影响 0 处，已屏蔽 ${node.globalPotentialCount} 处全文匹配）`
                : '已整体解耦全文变量（不参与全文内同名替换）'
            "
          >
            <Unlink class="h-2.5 w-2.5 shrink-0" />
            已解耦
          </span>
          <span
            v-else-if="node.hasFragment && node.decoupledGlobalBindingCount > 0"
            class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-50 px-1 py-0.2 text-[10px] font-medium text-amber-700 ring-1 ring-amber-200/80"
            :title="`本片段已单独解耦 ${node.decoupledGlobalBindingCount} 个全文变量`"
          >
            <Unlink class="h-2.5 w-2.5 shrink-0" />
            解耦{{ node.decoupledGlobalBindingCount }}
          </span>
          <span
            v-if="node.hasFragment && !node.globalDecoupled && node.globalAffectedCount > 0"
            class="inline-flex shrink-0 items-center gap-0.5 rounded bg-teal-50 px-1 py-0.2 text-[10px] font-medium text-teal-700 ring-1 ring-teal-200/80"
            :title="`受全文内变量影响 ${node.globalAffectedCount} 处（涉及 ${node.globalBindingCount} 个全文变量）`"
          >
            <Globe class="h-2.5 w-2.5 shrink-0" />
            全{{ node.globalAffectedCount }}处
          </span>
          <span
            v-if="node.staleBindingCount > 0"
            class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-100 px-1 py-0.2 text-[10px] font-medium text-amber-800"
            :title="`${node.staleBindingCount} 个变量绑定已失效，需重新确认`"
          >
            <AlertTriangle class="h-2.5 w-2.5" />
            {{ node.staleBindingCount }}
          </span>
          <span
            v-else-if="node.localBindingCount > 0"
            class="shrink-0 rounded bg-blue-100/80 px-1 py-0.2 text-[10px] font-medium text-blue-700"
            :title="`本片段精准锚点绑定 ${node.localBindingCount} 个`"
          >
            {{ node.localBindingCount }}锚
          </span>
        </div>
        <div
          v-if="node.conditionNote"
          class="truncate text-[10px] leading-tight font-normal text-slate-400"
          :title="node.conditionNote"
        >
          {{ node.conditionNote }}
        </div>
      </div>

      <!-- Hover actions (anchored inside right edge so narrow widths/deep nesting never clip buttons) -->
      <div
        v-if="draggedNodeId === null"
        class="absolute right-1 top-1 z-10 hidden items-center gap-0.5 rounded-md bg-white/95 px-1 py-0.5 shadow-md ring-1 ring-slate-200/90 backdrop-blur-xs group-hover:flex"
        @click.stop
      >
        <button
          type="button"
          class="rounded p-1 text-slate-500 hover:bg-blue-50 hover:text-blue-600"
          title="新建下一级章节"
          @click="onOpenAddMenu"
        >
          <Plus class="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-slate-500 hover:bg-violet-50 hover:text-violet-600"
          title="添加 / 管理标签"
          @click="emit('manage-tags', node)"
        >
          <Tag class="h-3 w-3" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800"
          title="编辑标题与条件备注"
          @click="emit('edit-node', node)"
        >
          <Pencil class="h-3 w-3" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-800"
          title="复制此节点"
          @click="emit('duplicate-node', node)"
        >
          <Copy class="h-3 w-3" />
        </button>
        <button
          type="button"
          class="rounded p-1 text-slate-500 hover:bg-rose-50 hover:text-rose-600"
          title="删除节点"
          @click="emit('delete-node', node)"
        >
          <Trash2 class="h-3 w-3" />
        </button>
      </div>
    </div>

    <!-- Recursive Children -->
    <div v-if="hasChildren && isExpanded">
      <TreeNodeItem
        v-for="child in node.children"
        :key="child.id"
        :node="child"
        :depth="depth + 1"
        :selected-node-id="selectedNodeId"
        :expanded-ids="expandedIds"
        :select-mode="selectMode"
        :checked-ids="checkedIds"
        :active-tags="activeTags"
        :show-node-tags="showNodeTags"
        :pressing-node-id="pressingNodeId"
        :dragged-node-id="draggedNodeId"
        :drop-target-node-id="dropTargetNodeId"
        :drop-target-position="dropTargetPosition"
        :languages="languages"
        :active-lang="activeLang"
        @select="emit('select', $event)"
        @toggle-expand="emit('toggle-expand', $event)"
        @toggle-check="emit('toggle-check', $event)"
        @open-add-menu="emit('open-add-menu', $event)"
        @manage-tags="emit('manage-tags', $event)"
        @edit-node="emit('edit-node', $event)"
        @duplicate-node="emit('duplicate-node', $event)"
        @delete-node="emit('delete-node', $event)"
        @row-pointer-down="emit('row-pointer-down', $event)"
      />
    </div>
  </div>
</template>
