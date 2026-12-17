<script setup lang="ts">
import { computed } from 'vue';
import {
  AlertTriangle,
  CheckCircle2,
  CheckSquare,
  ChevronDown,
  ChevronRight,
  Circle,
  Eye,
  FileText,
  Folder,
  FolderOpen,
  GitBranch,
  MessageSquareText,
  MinusSquare,
  Square,
} from 'lucide-vue-next';
import type { TreeNode } from '../types/api';
import { tagBadgeStyle } from '../utils/tags';

defineOptions({ name: 'AssemblyTreeBranch' });

const props = defineProps<{
  items: TreeNode[];
  parentId: number | null;
  depth: number;
  checkedIds: Set<number>;
  expandedIds: Set<number>;
  multiSelectParents: Set<number>;
  previewNodeId: number | null;
  highlightedNodeIds?: Set<number> | null;
  allowEmptySelection?: boolean;
  chapterNoteCounts?: Record<number, number>;
}>();

const emit = defineEmits<{
  (e: 'toggle-normal', node: TreeNode): void;
  (e: 'toggle-parallel', payload: { node: TreeNode; parentId: number }): void;
  (e: 'toggle-parallel-multi', parentId: number): void;
  (e: 'toggle-expand', nodeId: number): void;
  (e: 'focus-preview', node: TreeNode): void;
}>();

type DisplaySegment =
  | { type: 'normal'; node: TreeNode }
  | { type: 'parallel-group'; parentId: number; nodes: TreeNode[] };

// Group sibling parallel child nodes into clean visual choice blocks while preserving exact tree order
const segments = computed<DisplaySegment[]>(() => {
  const out: DisplaySegment[] = [];
  let parallelBuf: TreeNode[] = [];

  const flushParallel = () => {
    if (parallelBuf.length > 0 && props.parentId !== null) {
      out.push({
        type: 'parallel-group',
        parentId: props.parentId,
        nodes: parallelBuf,
      });
      parallelBuf = [];
    }
  };

  for (const item of props.items) {
    if (item.kind === 'parallel' && props.parentId !== null) {
      parallelBuf.push(item);
    } else {
      flushParallel();
      out.push({ type: 'normal', node: item });
    }
  }
  flushParallel();
  return out;
});

function collectNormalSelectableIds(node: TreeNode, out: number[] = []): number[] {
  if (props.allowEmptySelection || node.hasFragment) out.push(node.id);
  for (const child of node.children) {
    if (child.kind !== 'parallel') {
      collectNormalSelectableIds(child, out);
    }
  }
  return out;
}

function normalCheckState(node: TreeNode): 'checked' | 'partial' | 'unchecked' | 'disabled' {
  const ids = collectNormalSelectableIds(node);
  if (ids.length === 0) return 'disabled';
  let checkedCount = 0;
  for (const id of ids) {
    if (props.checkedIds.has(id)) checkedCount++;
  }
  if (checkedCount === 0) return 'unchecked';
  if (checkedCount === ids.length) return 'checked';
  return 'partial';
}

function isParallelOptionSelected(node: TreeNode): boolean {
  if ((props.allowEmptySelection || node.hasFragment) && props.checkedIds.has(node.id)) return true;
  // Also consider a parallel container selected if any of its non-parallel selectable descendants are checked
  const ids = collectNormalSelectableIds(node);
  return ids.length > 0 && ids.some((id) => props.checkedIds.has(id));
}

function parallelGroupSelectedCount(nodes: TreeNode[]): number {
  let count = 0;
  for (const n of nodes) {
    if (isParallelOptionSelected(n)) count++;
  }
  return count;
}

function isMultiSelect(parentId: number): boolean {
  return props.multiSelectParents.has(parentId);
}

function hasAnySelectableFragment(node: TreeNode): boolean {
  if (props.allowEmptySelection || node.hasFragment) return true;
  return node.children.some((c) => hasAnySelectableFragment(c));
}
</script>

<template>
  <div class="space-y-0.5">
    <template v-for="(seg, segIdx) in segments" :key="seg.type === 'normal' ? `n-${seg.node.id}` : `pg-${seg.parentId}-${segIdx}`">
      <!-- Normal Chapter Row -->
      <div v-if="seg.type === 'normal'">
        <div
          class="group flex items-center gap-1.5 rounded-md px-2 py-1.5 text-sm transition-colors cursor-pointer"
          :class="[
            previewNodeId === seg.node.id
              ? 'bg-blue-50 text-blue-950 ring-1 ring-blue-300'
              : highlightedNodeIds?.has(seg.node.id)
                ? 'bg-amber-50/70 text-slate-900 ring-1 ring-amber-200'
                : 'text-slate-700 hover:bg-slate-100/80',
          ]"
          :style="{ paddingLeft: `${Math.min(depth, 5) * 14 + 8}px` }"
          @click="emit('focus-preview', seg.node)"
        >
          <!-- Expand / Collapse -->
          <button
            type="button"
            class="flex h-4 w-4 shrink-0 items-center justify-center rounded text-slate-400 hover:bg-slate-200/80"
            :class="{ invisible: seg.node.children.length === 0 }"
            @click.stop="emit('toggle-expand', seg.node.id)"
          >
            <ChevronDown v-if="expandedIds.has(seg.node.id)" class="h-3.5 w-3.5" />
            <ChevronRight v-else class="h-3.5 w-3.5" />
          </button>

          <!-- Checkbox -->
          <button
            type="button"
            class="shrink-0 transition-colors"
            :class="
              normalCheckState(seg.node) === 'disabled'
                ? 'cursor-not-allowed text-slate-300'
                : normalCheckState(seg.node) !== 'unchecked'
                  ? 'text-blue-600 hover:text-blue-700'
                  : 'text-slate-400 hover:text-blue-600'
            "
            :disabled="normalCheckState(seg.node) === 'disabled'"
            :title="
              normalCheckState(seg.node) === 'disabled'
                ? '该章节及常规子章暂无已录入片段'
                : normalCheckState(seg.node) === 'checked'
                  ? '取消勾选此章节'
                  : '勾选纳入组装'
            "
            @click.stop="emit('toggle-normal', seg.node)"
          >
            <CheckSquare v-if="normalCheckState(seg.node) === 'checked'" class="h-4 w-4" />
            <MinusSquare v-else-if="normalCheckState(seg.node) === 'partial'" class="h-4 w-4" />
            <Square v-else class="h-4 w-4" />
          </button>

          <!-- Icon -->
          <span class="shrink-0">
            <FileText
              v-if="seg.node.hasFragment"
              class="h-3.5 w-3.5"
              :class="checkedIds.has(seg.node.id) ? 'text-blue-600' : 'text-emerald-600'"
            />
            <FolderOpen
              v-else-if="seg.node.children.length > 0 && expandedIds.has(seg.node.id)"
              class="h-3.5 w-3.5 text-slate-400"
            />
            <Folder v-else class="h-3.5 w-3.5 text-slate-400" />
          </span>

          <!-- Title & Meta -->
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-1.5">
              <span
                class="truncate text-[13px]"
                :class="
                  checkedIds.has(seg.node.id) || normalCheckState(seg.node) === 'checked'
                    ? 'font-medium text-slate-900'
                    : ''
                "
              >
                {{ seg.node.title }}
              </span>
              <span
                v-if="seg.node.layoutColumns === 2"
                class="shrink-0 rounded bg-indigo-50 px-1 py-0.2 text-[10px] font-semibold text-indigo-700 ring-1 ring-indigo-200/80"
                title="该章节已预设 Word 两栏排版"
              >
                两栏
              </span>
              <span
                v-if="seg.node.hasFragment && seg.node.globalDecoupled"
                class="shrink-0 rounded bg-orange-100 px-1 py-0.2 text-[10px] font-medium text-orange-800"
                title="已整体解耦全文变量"
              >
                已解耦
              </span>
              <span
                v-else-if="seg.node.hasFragment && seg.node.globalAffectedCount > 0"
                class="shrink-0 rounded bg-teal-50 px-1 py-0.2 text-[10px] font-medium text-teal-700"
                :title="`受全文变量影响 ${seg.node.globalAffectedCount} 处`"
              >
                全{{ seg.node.globalAffectedCount }}处
              </span>
              <span
                v-if="seg.node.staleBindingCount > 0"
                class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-100 px-1 py-0.2 text-[10px] font-medium text-amber-800"
                :title="`${seg.node.staleBindingCount} 个变量绑定已失效`"
              >
                <AlertTriangle class="h-2.5 w-2.5" />
                {{ seg.node.staleBindingCount }}
              </span>
              <span
                v-else-if="seg.node.localBindingCount > 0"
                class="shrink-0 rounded bg-blue-100/80 px-1.5 py-0.2 text-[10px] font-medium text-blue-700"
              >
                {{ seg.node.localBindingCount }}锚
              </span>
              <span
                v-if="(chapterNoteCounts?.[seg.node.id] ?? 0) > 0"
                class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-100 px-1.5 py-0.2 text-[10px] font-semibold text-amber-800"
                :title="`已添加 ${chapterNoteCounts?.[seg.node.id]} 条本章预组备注`"
              >
                <MessageSquareText class="h-2.5 w-2.5" />
                {{ chapterNoteCounts?.[seg.node.id] }}
              </span>
            </div>
            <div v-if="seg.node.conditionNote || seg.node.tags.length > 0" class="mt-0.5 flex flex-wrap items-center gap-1">
              <span v-if="seg.node.conditionNote" class="truncate text-[10px] text-slate-400">
                {{ seg.node.conditionNote }}
              </span>
              <span
                v-for="tag in seg.node.tags"
                :key="tag"
                class="inline-flex max-w-[96px] items-center rounded px-1 py-0.2 text-[10px] font-medium ring-1"
                :class="tagBadgeStyle(tag, false)"
              >
                <span class="truncate">{{ tag }}</span>
              </span>
            </div>
          </div>

          <!-- Preview active indicator -->
          <span
            v-if="previewNodeId === seg.node.id"
            class="inline-flex shrink-0 items-center gap-0.5 rounded bg-blue-600 px-1.5 py-0.5 text-[10px] font-medium text-white"
          >
            <Eye class="h-2.5 w-2.5" />
            预览
          </span>
        </div>

        <!-- Recursive Children -->
        <div v-if="seg.node.children.length > 0 && expandedIds.has(seg.node.id)">
          <AssemblyTreeBranch
            :items="seg.node.children"
            :parent-id="seg.node.id"
            :depth="depth + 1"
            :checked-ids="checkedIds"
            :expanded-ids="expandedIds"
            :multi-select-parents="multiSelectParents"
            :preview-node-id="previewNodeId"
            :highlighted-node-ids="highlightedNodeIds"
            :allow-empty-selection="allowEmptySelection"
            :chapter-note-counts="chapterNoteCounts"
            @toggle-normal="emit('toggle-normal', $event)"
            @toggle-parallel="emit('toggle-parallel', $event)"
            @toggle-parallel-multi="emit('toggle-parallel-multi', $event)"
            @toggle-expand="emit('toggle-expand', $event)"
            @focus-preview="emit('focus-preview', $event)"
          />
        </div>
      </div>

      <!-- Parallel Child Group Box -->
      <div
        v-else
        :data-parallel-group-id="seg.parentId"
        class="my-1.5 rounded-lg border border-violet-200/90 bg-violet-50/40 p-1.5"
        :style="{ marginLeft: `${Math.min(depth, 5) * 14 + 6}px` }"
      >
        <!-- Group Header with Single/Multi Toggle -->
        <div class="mb-1 flex flex-wrap items-center justify-between gap-1.5 px-1.5 py-0.5">
          <div class="flex min-w-0 items-center gap-1.5 text-[11px] font-medium text-violet-800">
            <GitBranch class="h-3.5 w-3.5 shrink-0 text-violet-600" />
            <span class="truncate">
              并行备选（{{ seg.nodes.length }}项）
            </span>
            <span
              class="shrink-0 rounded-full px-1.5 py-0.2 text-[10px] font-semibold"
              :class="
                parallelGroupSelectedCount(seg.nodes) > 0
                  ? 'bg-violet-600 text-white'
                  : 'bg-amber-100 text-amber-800 ring-1 ring-amber-200'
              "
            >
              {{
                parallelGroupSelectedCount(seg.nodes) > 0
                  ? `已选 ${parallelGroupSelectedCount(seg.nodes)}`
                  : '未选'
              }}
            </span>
          </div>

          <label
            class="inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap text-[11px] text-violet-700 select-none"
            title="默认同组单选，打开开关后可同时勾选多个并行章节"
            @click.stop
          >
            <span>多选</span>
            <button
              type="button"
              role="switch"
              :aria-checked="isMultiSelect(seg.parentId)"
              class="relative inline-flex h-4 w-7 shrink-0 items-center rounded-full transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-violet-500"
              :class="isMultiSelect(seg.parentId) ? 'bg-violet-600' : 'bg-violet-200'"
              @click="emit('toggle-parallel-multi', seg.parentId)"
            >
              <span
                class="inline-block h-3 w-3 transform rounded-full bg-white shadow-xs transition-transform"
                :class="isMultiSelect(seg.parentId) ? 'translate-x-3.5' : 'translate-x-0.5'"
              />
            </button>
          </label>
        </div>

        <!-- Parallel Option Items -->
        <div class="space-y-1">
          <div v-for="pNode in seg.nodes" :key="pNode.id">
            <div
              class="flex items-center gap-1.5 rounded-md border px-2 py-1.5 text-sm transition-all cursor-pointer"
              :class="[
                previewNodeId === pNode.id
                  ? 'border-blue-400 bg-white text-blue-950 shadow-2xs ring-1 ring-blue-200'
                  : isParallelOptionSelected(pNode)
                    ? 'border-violet-300 bg-violet-100/75 text-violet-950'
                    : highlightedNodeIds?.has(pNode.id)
                      ? 'border-amber-300 bg-amber-50/70 text-slate-900'
                      : 'border-transparent bg-white/80 text-slate-700 hover:border-violet-200 hover:bg-white',
              ]"
              @click="emit('focus-preview', pNode)"
            >
              <!-- Expand if parallel branch has its own children -->
              <button
                v-if="pNode.children.length > 0"
                type="button"
                class="flex h-4 w-4 shrink-0 items-center justify-center rounded text-violet-400 hover:bg-violet-100"
                @click.stop="emit('toggle-expand', pNode.id)"
              >
                <ChevronDown v-if="expandedIds.has(pNode.id)" class="h-3.5 w-3.5" />
                <ChevronRight v-else class="h-3.5 w-3.5" />
              </button>

              <!-- Radio (default) or Checkbox (when multi-select switch is on) -->
              <button
                type="button"
                class="shrink-0 transition-colors"
                :class="
                  !hasAnySelectableFragment(pNode)
                    ? 'cursor-not-allowed text-slate-300'
                    : isParallelOptionSelected(pNode)
                      ? 'text-violet-600 hover:text-violet-700'
                      : 'text-violet-400 hover:text-violet-600'
                "
                :disabled="!hasAnySelectableFragment(pNode)"
                :title="
                  !hasAnySelectableFragment(pNode)
                    ? '该并行章节暂无已录入片段'
                    : isMultiSelect(seg.parentId)
                      ? isParallelOptionSelected(pNode)
                        ? '取消勾选此并行章节'
                        : '勾选此并行章节'
                      : isParallelOptionSelected(pNode)
                        ? '再次点击可取消选择'
                        : '单选此并行章节（将自动取消同组其他项）'
                "
                @click.stop="emit('toggle-parallel', { node: pNode, parentId: seg.parentId })"
              >
                <template v-if="isMultiSelect(seg.parentId)">
                  <CheckSquare v-if="isParallelOptionSelected(pNode)" class="h-4 w-4" />
                  <Square v-else class="h-4 w-4" />
                </template>
                <template v-else>
                  <CheckCircle2 v-if="isParallelOptionSelected(pNode)" class="h-4 w-4" />
                  <Circle v-else class="h-4 w-4" />
                </template>
              </button>

              <!-- Title & Meta -->
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5">
                  <span
                    class="truncate text-[13px]"
                    :class="isParallelOptionSelected(pNode) ? 'font-semibold text-violet-950' : ''"
                  >
                    {{ pNode.title }}
                  </span>
                  <span
                    v-if="pNode.layoutColumns === 2"
                    class="shrink-0 rounded bg-indigo-50 px-1 py-0.2 text-[10px] font-semibold text-indigo-700 ring-1 ring-indigo-200/80"
                    title="该章节已预设 Word 两栏排版"
                  >
                    两栏
                  </span>
                  <span
                    v-if="pNode.hasFragment && pNode.globalDecoupled"
                    class="shrink-0 rounded bg-orange-100 px-1 py-0.2 text-[10px] font-medium text-orange-800"
                    title="已整体解耦全文变量"
                  >
                    已解耦
                  </span>
                  <span
                    v-else-if="pNode.hasFragment && pNode.globalAffectedCount > 0"
                    class="shrink-0 rounded bg-teal-50 px-1 py-0.2 text-[10px] font-medium text-teal-700"
                    :title="`受全文变量影响 ${pNode.globalAffectedCount} 处`"
                  >
                    全{{ pNode.globalAffectedCount }}处
                  </span>
                  <span
                    v-if="pNode.staleBindingCount > 0"
                    class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-100 px-1 py-0.2 text-[10px] font-medium text-amber-800"
                    :title="`${pNode.staleBindingCount} 个变量绑定已失效`"
                  >
                    <AlertTriangle class="h-2.5 w-2.5" />
                    {{ pNode.staleBindingCount }}
                  </span>
                  <span
                    v-else-if="pNode.localBindingCount > 0"
                    class="shrink-0 rounded bg-violet-100 px-1.5 py-0.2 text-[10px] font-medium text-violet-700"
                  >
                    {{ pNode.localBindingCount }}锚
                  </span>
                  <span
                    v-if="(chapterNoteCounts?.[pNode.id] ?? 0) > 0"
                    class="inline-flex shrink-0 items-center gap-0.5 rounded bg-amber-100 px-1.5 py-0.2 text-[10px] font-semibold text-amber-800"
                    :title="`已添加 ${chapterNoteCounts?.[pNode.id]} 条本章预组备注`"
                  >
                    <MessageSquareText class="h-2.5 w-2.5" />
                    {{ chapterNoteCounts?.[pNode.id] }}
                  </span>
                </div>
                <div v-if="pNode.conditionNote || pNode.tags.length > 0" class="mt-0.5 flex flex-wrap items-center gap-1">
                  <span v-if="pNode.conditionNote" class="truncate text-[10px] text-slate-400">
                    {{ pNode.conditionNote }}
                  </span>
                  <span
                    v-for="tag in pNode.tags"
                    :key="tag"
                    class="inline-flex max-w-[96px] items-center rounded px-1 py-0.2 text-[10px] font-medium ring-1"
                    :class="tagBadgeStyle(tag, false)"
                  >
                    <span class="truncate">{{ tag }}</span>
                  </span>
                </div>
              </div>

              <!-- Preview active indicator -->
              <span
                v-if="previewNodeId === pNode.id"
                class="inline-flex shrink-0 items-center gap-0.5 rounded bg-blue-600 px-1.5 py-0.5 text-[10px] font-medium text-white"
              >
                <Eye class="h-2.5 w-2.5" />
                预览
              </span>
            </div>

            <!-- Children under a parallel branch -->
            <div v-if="pNode.children.length > 0 && expandedIds.has(pNode.id)" class="mt-0.5">
              <AssemblyTreeBranch
                :items="pNode.children"
                :parent-id="pNode.id"
                :depth="1"
                :checked-ids="checkedIds"
                :expanded-ids="expandedIds"
                :multi-select-parents="multiSelectParents"
                :preview-node-id="previewNodeId"
                :highlighted-node-ids="highlightedNodeIds"
                :allow-empty-selection="allowEmptySelection"
                :chapter-note-counts="chapterNoteCounts"
                @toggle-normal="emit('toggle-normal', $event)"
                @toggle-parallel="emit('toggle-parallel', $event)"
                @toggle-parallel-multi="emit('toggle-parallel-multi', $event)"
                @toggle-expand="emit('toggle-expand', $event)"
                @focus-preview="emit('focus-preview', $event)"
              />
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>
