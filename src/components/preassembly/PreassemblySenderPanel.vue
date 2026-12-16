<script setup lang="ts">
import { computed, ref } from 'vue';
import {
  AlertTriangle,
  ArrowRight,
  Check,
  FileBox,
  GitBranch,
  Loader2,
  MessageSquarePlus,
  MessageSquareText,
  PackagePlus,
  Pin,
  Plus,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  X,
} from 'lucide-vue-next';
import type {
  DraftPreassemblyNoteInput,
  NodeSummary,
  PresetDto,
  VariableDefDto,
} from '../../types/api';

const props = defineProps<{
  title: string;
  globalNote: string;
  chapterNotes: Record<number, string>;
  gapNotes: DraftPreassemblyNoteInput[];
  orderedSelectedNodes: NodeSummary[];
  focusedNode: NodeSummary | null;
  unselectedParallelGroupCount: number;
  selectedParallelCount: number;
  presets: PresetDto[];
  activePresetId: number | null;
  variables: VariableDefDto[];
  overrides: Record<string, string>;
  draftSavedAt: string | null;
  exporting: boolean;
}>();

const emit = defineEmits<{
  (e: 'update:title', value: string): void;
  (e: 'update:globalNote', value: string): void;
  (e: 'update-chapter-note', payload: { nodeId: number; body: string }): void;
  (e: 'add-gap-note', payload: {
    parentId: number | null;
    afterNodeId: number | null;
    beforeNodeId: number | null;
    anchorPreference: 'before' | 'after';
    body: string;
  }): void;
  (e: 'update-gap-note', payload: { id: string; body: string }): void;
  (e: 'delete-gap-note', id: string): void;
  (e: 'focus-node', nodeId: number): void;
  (e: 'change-preset', presetId: number | null): void;
  (e: 'update-override', variableId: number, value: string): void;
  (e: 'open-preset-manager'): void;
  (e: 'reset-default-selection'): void;
  (e: 'clear-draft'): void;
  (e: 'export-package'): void;
}>();

type SenderTab = 'notes' | 'gaps' | 'variables';
const activeTab = ref<SenderTab>('notes');

// Inline gap note composer state
const composingSlotKey = ref<string | null>(null);
const composingBody = ref('');
const showExportConfirm = ref(false);

const chapterNotesList = computed(() => {
  const nodeMap = new Map(props.orderedSelectedNodes.map((n) => [n.id, n]));
  const items: Array<{ nodeId: number; title: string; body: string; selected: boolean }> = [];
  for (const [key, body] of Object.entries(props.chapterNotes)) {
    const trimmed = body.trim();
    if (!trimmed) continue;
    const nodeId = Number(key);
    const node = nodeMap.get(nodeId);
    items.push({
      nodeId,
      title: node?.title ?? `章节 #${nodeId}`,
      body: trimmed,
      selected: Boolean(node),
    });
  }
  return items;
});

const totalNotesCount = computed(() => {
  let count = props.globalNote.trim() ? 1 : 0;
  count += chapterNotesList.value.length;
  count += props.gapNotes.filter((n) => n.body.trim().length > 0).length;
  return count;
});

const focusedChapterNoteValue = computed(() => {
  if (!props.focusedNode) return '';
  return props.chapterNotes[props.focusedNode.id] ?? '';
});

interface GapSlot {
  key: string;
  label: string;
  parentId: number | null;
  afterNodeId: number | null;
  beforeNodeId: number | null;
  anchorPreference: 'before' | 'after';
}

const gapSlots = computed<GapSlot[]>(() => {
  const list = props.orderedSelectedNodes;
  if (list.length === 0) return [];
  const slots: GapSlot[] = [];
  // Before first chapter
  slots.push({
    key: `before-${list[0].id}`,
    label: `开篇之前（${list[0].title} 前）`,
    parentId: list[0].parentId,
    afterNodeId: null,
    beforeNodeId: list[0].id,
    anchorPreference: 'before',
  });
  for (let i = 0; i < list.length - 1; i++) {
    const a = list[i];
    const b = list[i + 1];
    slots.push({
      key: `between-${a.id}-${b.id}`,
      label: `「${a.title}」与「${b.title}」之间`,
      parentId: b.parentId,
      afterNodeId: a.id,
      beforeNodeId: b.id,
      anchorPreference: 'before',
    });
  }
  // After last chapter
  const last = list[list.length - 1];
  slots.push({
    key: `after-${last.id}`,
    label: `末尾之后（${last.title} 后）`,
    parentId: last.parentId,
    afterNodeId: last.id,
    beforeNodeId: null,
    anchorPreference: 'after',
  });
  return slots;
});

function notesForSlot(slot: GapSlot): DraftPreassemblyNoteInput[] {
  return props.gapNotes.filter((n) => {
    const afterMatch = (n.afterNodeId ?? null) === slot.afterNodeId;
    const beforeMatch = (n.beforeNodeId ?? null) === slot.beforeNodeId;
    if (afterMatch && beforeMatch) return true;
    // Fallback if one side changed when PM unchecked a chapter
    if (slot.beforeNodeId !== null && n.beforeNodeId === slot.beforeNodeId && n.anchorPreference !== 'after') {
      return !props.orderedSelectedNodes.some((x) => x.id === n.afterNodeId);
    }
    if (slot.afterNodeId !== null && n.afterNodeId === slot.afterNodeId && n.anchorPreference === 'after') {
      return !props.orderedSelectedNodes.some((x) => x.id === n.beforeNodeId);
    }
    return false;
  });
}

const unplacedGapNotes = computed(() => {
  const placedIds = new Set<string>();
  for (const slot of gapSlots.value) {
    for (const n of notesForSlot(slot)) {
      if (n.id) placedIds.add(n.id);
    }
  }
  return props.gapNotes.filter((n) => !n.id || !placedIds.has(n.id));
});

function startComposeGap(slot: GapSlot) {
  composingSlotKey.value = slot.key;
  composingBody.value = '';
}

function submitComposeGap(slot: GapSlot) {
  const body = composingBody.value.trim();
  if (!body) return;
  emit('add-gap-note', {
    parentId: slot.parentId,
    afterNodeId: slot.afterNodeId,
    beforeNodeId: slot.beforeNodeId,
    anchorPreference: slot.anchorPreference,
    body,
  });
  composingSlotKey.value = null;
  composingBody.value = '';
}

const activePreset = computed(() =>
  props.presets.find((p) => p.id === props.activePresetId) ?? null
);

function effectiveVariableValue(v: VariableDefDto): string {
  const key = String(v.id);
  if (key in props.overrides) return props.overrides[key];
  if (activePreset.value && key in activePreset.value.values) {
    return activePreset.value.values[key];
  }
  return v.defaultValue;
}

const emptyVariableCount = computed(() =>
  props.variables.filter((v) => !effectiveVariableValue(v).trim()).length
);

function formatSavedTime(iso: string | null): string {
  if (!iso) return '未保存草稿';
  try {
    const d = new Date(iso);
    return `草稿已自动保存 ${d.toLocaleTimeString('zh-CN', { hour12: false })}`;
  } catch {
    return '草稿已保存';
  }
}

function openExportDialog() {
  if (props.orderedSelectedNodes.length === 0 || props.exporting) return;
  showExportConfirm.value = true;
}

function confirmExport() {
  showExportConfirm.value = false;
  emit('export-package');
}
</script>

<template>
  <div class="flex h-full min-h-0 flex-col bg-white">
    <!-- Header -->
    <div class="border-b border-slate-200 bg-gradient-to-b from-indigo-50/70 to-white p-3.5 space-y-2.5">
      <div class="flex items-center justify-between gap-2">
        <div class="flex min-w-0 items-center gap-1.5">
          <PackagePlus class="h-4 w-4 shrink-0 text-indigo-600" />
          <span class="truncate text-xs font-bold tracking-wide text-indigo-950">
            发起说明书预组 (.tmpre)
          </span>
        </div>
        <button
          type="button"
          class="inline-flex shrink-0 items-center gap-1 rounded border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 hover:bg-slate-50"
          title="恢复默认：全选普通章节，不选并行章节"
          @click="emit('reset-default-selection')"
        >
          <RotateCcw class="h-3 w-3" />
          默认选章
        </button>
      </div>

      <!-- Project Title -->
      <div>
        <label class="mb-1 block text-[11px] font-medium text-slate-600">预组项目名称</label>
        <input
          type="text"
          :value="title"
          placeholder="例如：XX机型操作与维护说明书"
          class="w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:ring-1 focus:ring-indigo-200 focus:outline-none"
          @input="emit('update:title', ($event.target as HTMLInputElement).value)"
        />
      </div>

      <!-- Sub Tabs -->
      <div class="grid grid-cols-3 gap-1 rounded-lg bg-slate-100 p-1 text-[11px] font-medium">
        <button
          type="button"
          class="rounded-md py-1 transition-colors"
          :class="
            activeTab === 'notes'
              ? 'bg-white text-indigo-700 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'
          "
          @click="activeTab = 'notes'"
        >
          全局/单章
          <span
            v-if="(globalNote.trim() ? 1 : 0) + chapterNotesList.length > 0"
            class="ml-0.5 rounded-full bg-indigo-100 px-1 text-[10px] text-indigo-700"
          >
            {{ (globalNote.trim() ? 1 : 0) + chapterNotesList.length }}
          </span>
        </button>
        <button
          type="button"
          class="rounded-md py-1 transition-colors"
          :class="
            activeTab === 'gaps'
              ? 'bg-white text-indigo-700 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'
          "
          @click="activeTab = 'gaps'"
        >
          章间备注
          <span
            v-if="gapNotes.length > 0"
            class="ml-0.5 rounded-full bg-amber-100 px-1 text-[10px] text-amber-800"
          >
            {{ gapNotes.length }}
          </span>
        </button>
        <button
          type="button"
          class="rounded-md py-1 transition-colors"
          :class="
            activeTab === 'variables'
              ? 'bg-white text-indigo-700 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'
          "
          @click="activeTab = 'variables'"
        >
          变量预设
        </button>
      </div>
    </div>

    <!-- Body -->
    <div class="flex-1 overflow-x-hidden overflow-y-auto p-3.5 space-y-3.5">
      <!-- TAB 1: Global + Per-Chapter Notes -->
      <template v-if="activeTab === 'notes'">
        <!-- Global Note Card -->
        <div class="rounded-lg border border-indigo-200/80 bg-indigo-50/40 p-2.5 space-y-1.5">
          <div class="flex items-center justify-between gap-2">
            <span class="inline-flex items-center gap-1 text-xs font-semibold text-indigo-900">
              <Pin class="h-3.5 w-3.5 text-indigo-600" />
              全局备注说明
            </span>
            <span class="text-[10px] text-indigo-600/80">接收方顶部常驻提醒</span>
          </div>
          <textarea
            :value="globalNote"
            rows="3"
            placeholder="填写整本说明书的编制要求、适用机型、特殊标准或交付节点..."
            class="w-full resize-y rounded-md border border-indigo-200 bg-white px-2.5 py-1.5 text-xs leading-relaxed text-slate-800 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
            @input="emit('update:globalNote', ($event.target as HTMLTextAreaElement).value)"
          />
        </div>

        <!-- Focused Chapter Note Editor -->
        <div class="rounded-lg border border-slate-200 bg-white p-2.5 space-y-2 shadow-2xs">
          <div class="flex items-center justify-between gap-2">
            <span class="inline-flex items-center gap-1 text-xs font-semibold text-slate-800">
              <MessageSquareText class="h-3.5 w-3.5 text-amber-600" />
              当前章节单独备注
            </span>
            <span
              v-if="focusedNode"
              class="max-w-[150px] truncate rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-700"
              :title="focusedNode.title"
            >
              {{ focusedNode.title }}
            </span>
          </div>

          <div v-if="!focusedNode" class="rounded-md bg-slate-50 p-3 text-center text-[11px] text-slate-400">
            在左侧点击任意章节，即可在此填写该章的专属备注说明
          </div>

          <template v-else>
            <textarea
              :value="focusedChapterNoteValue"
              rows="3"
              :placeholder="`给「${focusedNode.title}」填写专属修改要求、配图提醒或参数核对项...`"
              class="w-full resize-y rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs leading-relaxed text-slate-800 placeholder:text-slate-400 focus:border-amber-500 focus:outline-none"
              @input="
                emit('update-chapter-note', {
                  nodeId: focusedNode.id,
                  body: ($event.target as HTMLTextAreaElement).value,
                })
              "
            />
            <div class="flex items-center justify-between text-[10px] text-slate-400">
              <span>仅用于协助编写，不会进入最终 Word 正文</span>
              <button
                v-if="focusedChapterNoteValue.trim()"
                type="button"
                class="text-rose-500 hover:underline"
                @click="emit('update-chapter-note', { nodeId: focusedNode.id, body: '' })"
              >
                清空本章备注
              </button>
            </div>
          </template>
        </div>

        <!-- Summary List of All Chapters with Notes -->
        <div class="space-y-1.5">
          <div class="flex items-center justify-between text-[11px] font-semibold text-slate-600">
            <span>已填写单章备注（{{ chapterNotesList.length }}）</span>
          </div>
          <div
            v-if="chapterNotesList.length === 0"
            class="rounded-lg border border-dashed border-slate-200 px-3 py-4 text-center text-[11px] text-slate-400"
          >
            尚未添加任何单章备注
          </div>
          <div v-else class="space-y-1.5">
            <div
              v-for="item in chapterNotesList"
              :key="item.nodeId"
              class="group rounded-lg border px-2.5 py-2 text-xs transition-colors cursor-pointer"
              :class="
                focusedNode?.id === item.nodeId
                  ? 'border-amber-300 bg-amber-50/70'
                  : 'border-slate-200 bg-slate-50/60 hover:border-amber-200 hover:bg-amber-50/40'
              "
              @click="emit('focus-node', item.nodeId)"
            >
              <div class="flex items-center justify-between gap-1.5">
                <span class="truncate font-medium text-slate-800">{{ item.title }}</span>
                <div class="flex shrink-0 items-center gap-1">
                  <span
                    v-if="!item.selected"
                    class="rounded bg-rose-100 px-1 py-0.2 text-[10px] text-rose-700"
                  >
                    未勾选
                  </span>
                  <button
                    type="button"
                    class="rounded p-0.5 text-slate-400 opacity-0 transition-opacity hover:bg-rose-100 hover:text-rose-600 group-hover:opacity-100"
                    title="删除此章备注"
                    @click.stop="emit('update-chapter-note', { nodeId: item.nodeId, body: '' })"
                  >
                    <Trash2 class="h-3 w-3" />
                  </button>
                </div>
              </div>
              <p class="mt-1 line-clamp-2 whitespace-pre-wrap text-[11px] text-slate-600">
                {{ item.body }}
              </p>
            </div>
          </div>
        </div>
      </template>

      <!-- TAB 2: Inter-Chapter Gap Notes -->
      <template v-else-if="activeTab === 'gaps'">
        <div class="rounded-lg border border-amber-200/80 bg-amber-50/50 px-2.5 py-2 text-[11px] leading-relaxed text-amber-900">
          在任意相邻章节之间插入备注（例如「此处需新增电气接线章」），接收人在新工作台可直接一键将其转为正式章节。
        </div>

        <div
          v-if="orderedSelectedNodes.length === 0"
          class="rounded-lg border border-dashed border-slate-200 p-5 text-center text-xs text-slate-400"
        >
          请先在左侧勾选章节，再在章与章之间添加备注
        </div>

        <div v-else class="space-y-1.5">
          <template v-for="(slot, idx) in gapSlots" :key="slot.key">
            <!-- Chapter Node Pill before this gap (except for index 0 which is before first chapter) -->
            <div
              v-if="idx > 0"
              class="flex items-center gap-1.5 rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-700 cursor-pointer hover:border-blue-300 hover:bg-blue-50/40"
              @click="emit('focus-node', orderedSelectedNodes[idx - 1].id)"
            >
              <span class="font-mono text-[10px] text-slate-400">{{ idx }}</span>
              <span class="min-w-0 flex-1 truncate font-medium">
                {{ orderedSelectedNodes[idx - 1].title }}
              </span>
              <span
                v-if="orderedSelectedNodes[idx - 1].kind === 'parallel'"
                class="rounded bg-violet-100 px-1 text-[10px] text-violet-700"
              >
                并行
              </span>
            </div>

            <!-- Existing gap notes in this slot -->
            <div
              v-for="gn in notesForSlot(slot)"
              :key="gn.id ?? `${slot.key}-${gn.body}`"
              class="ml-3 rounded-lg border border-amber-300 bg-amber-50/80 p-2 space-y-1.5"
            >
              <div class="flex items-center justify-between gap-1 text-[10px] font-semibold text-amber-800">
                <span class="inline-flex items-center gap-1 truncate">
                  <MessageSquarePlus class="h-3 w-3 shrink-0" />
                  章间备注 · {{ slot.label }}
                </span>
                <button
                  type="button"
                  class="rounded p-0.5 text-amber-700 hover:bg-rose-100 hover:text-rose-600"
                  title="删除章间备注"
                  @click="gn.id && emit('delete-gap-note', gn.id)"
                >
                  <Trash2 class="h-3 w-3" />
                </button>
              </div>
              <textarea
                :value="gn.body"
                rows="2"
                class="w-full resize-y rounded border border-amber-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-amber-500 focus:outline-none"
                @input="
                  gn.id &&
                    emit('update-gap-note', {
                      id: gn.id,
                      body: ($event.target as HTMLTextAreaElement).value,
                    })
                "
              />
            </div>

            <!-- Inline composer or compact insert trigger -->
            <div v-if="composingSlotKey === slot.key" class="ml-3 rounded-lg border border-indigo-300 bg-indigo-50/50 p-2 space-y-1.5">
              <div class="text-[10px] font-semibold text-indigo-800">
                插入到：{{ slot.label }}
              </div>
              <textarea
                v-model="composingBody"
                rows="2"
                autofocus
                placeholder="例如：此处需补充 XX 模块维护步骤及接线图..."
                class="w-full resize-y rounded border border-indigo-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-indigo-500 focus:outline-none"
                @keydown.ctrl.enter.prevent="submitComposeGap(slot)"
              />
              <div class="flex items-center justify-end gap-1.5">
                <button
                  type="button"
                  class="rounded px-2 py-0.5 text-[11px] text-slate-500 hover:bg-slate-200/70"
                  @click="composingSlotKey = null"
                >
                  取消
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded bg-indigo-600 px-2.5 py-0.5 text-[11px] font-medium text-white hover:bg-indigo-700 disabled:opacity-40"
                  :disabled="!composingBody.trim()"
                  @click="submitComposeGap(slot)"
                >
                  <Check class="h-3 w-3" />
                  添加
                </button>
              </div>
            </div>
            <div v-else class="flex items-center justify-center py-0.5">
              <button
                type="button"
                class="group inline-flex items-center gap-1 rounded-full border border-dashed border-slate-300 bg-white px-2.5 py-0.5 text-[10px] font-medium text-slate-500 transition-colors hover:border-amber-400 hover:bg-amber-50 hover:text-amber-800"
                @click="startComposeGap(slot)"
              >
                <Plus class="h-2.5 w-2.5" />
                {{ idx === 0 ? '在首章前加备注' : idx === gapSlots.length - 1 ? '在末章后加备注' : '在此章间加备注' }}
              </button>
            </div>

            <!-- Last chapter pill -->
            <div
              v-if="idx === gapSlots.length - 2"
              class="flex items-center gap-1.5 rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-700 cursor-pointer hover:border-blue-300 hover:bg-blue-50/40"
              @click="emit('focus-node', orderedSelectedNodes[orderedSelectedNodes.length - 1].id)"
            >
              <span class="font-mono text-[10px] text-slate-400">{{ orderedSelectedNodes.length }}</span>
              <span class="min-w-0 flex-1 truncate font-medium">
                {{ orderedSelectedNodes[orderedSelectedNodes.length - 1].title }}
              </span>
              <span
                v-if="orderedSelectedNodes[orderedSelectedNodes.length - 1].kind === 'parallel'"
                class="rounded bg-violet-100 px-1 text-[10px] text-violet-700"
              >
                并行
              </span>
            </div>
          </template>

          <!-- Unplaced gap notes (e.g. if PM unchecked both neighboring chapters) -->
          <div
            v-if="unplacedGapNotes.length > 0"
            class="mt-3 rounded-lg border border-rose-200 bg-rose-50/60 p-2.5 space-y-2"
          >
            <div class="text-[11px] font-semibold text-rose-800">
              待重新定位的章间备注（关联章节已取消勾选）
            </div>
            <div
              v-for="gn in unplacedGapNotes"
              :key="gn.id ?? gn.body"
              class="flex items-start justify-between gap-2 rounded bg-white p-2 text-xs text-slate-700"
            >
              <span class="whitespace-pre-wrap">{{ gn.body }}</span>
              <button
                type="button"
                class="shrink-0 text-rose-500 hover:text-rose-700"
                @click="gn.id && emit('delete-gap-note', gn.id)"
              >
                <Trash2 class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </div>
      </template>

      <!-- TAB 3: Variables & Preset Setup -->
      <template v-else>
        <div class="space-y-2.5">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-semibold text-slate-700">默认机型预设</span>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium text-blue-600 hover:bg-blue-50"
              @click="emit('open-preset-manager')"
            >
              <SlidersHorizontal class="h-3 w-3" />
              管理预设
            </button>
          </div>
          <select
            :value="activePresetId ?? ''"
            class="w-full rounded-md border border-slate-300 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-800 focus:border-indigo-500 focus:bg-white focus:outline-none"
            @change="
              emit(
                'change-preset',
                ($event.target as HTMLSelectElement).value === ''
                  ? null
                  : Number(($event.target as HTMLSelectElement).value)
              )
            "
          >
            <option value="">默认基础值（未选机型方案）</option>
            <option v-for="p in presets" :key="p.id" :value="p.id">
              机型方案：{{ p.name }}{{ p.description ? ` (${p.description})` : '' }}
            </option>
          </select>

          <p class="rounded-md bg-slate-50 px-2.5 py-1.5 text-[11px] text-slate-500">
            打包时将完整传递全部 <strong>{{ variables.length }}</strong> 个变量定义、全部
            <strong>{{ presets.length }}</strong> 套预设、所有全局绑定规则与解耦状态，并附带当前预设及下方覆盖值。
          </p>

          <div v-if="variables.length === 0" class="py-6 text-center text-xs text-slate-400">
            模板库暂无变量定义
          </div>
          <div v-else class="space-y-2">
            <div
              v-for="v in variables"
              :key="v.id"
              class="rounded-lg border border-slate-200 bg-white p-2 space-y-1"
            >
              <div class="flex items-center justify-between gap-2">
                <span class="truncate text-xs font-medium text-slate-800">{{ v.label }}</span>
                <span class="shrink-0 font-mono text-[10px] text-slate-400">{{ v.key }}</span>
              </div>
              <input
                type="text"
                :value="effectiveVariableValue(v)"
                placeholder="输入该项目参数值（留空可由接收方填写）"
                class="w-full rounded border border-slate-200 bg-slate-50 px-2 py-1 text-xs text-slate-800 focus:border-indigo-500 focus:bg-white focus:outline-none"
                @input="emit('update-override', v.id, ($event.target as HTMLInputElement).value)"
              />
            </div>
          </div>
        </div>
      </template>
    </div>

    <!-- Footer Export Bar -->
    <div class="border-t border-slate-200 bg-slate-50/90 p-3 space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-1 text-[11px] text-slate-500">
        <span>
          已选 <strong class="text-slate-800">{{ orderedSelectedNodes.length }}</strong> 章 ·
          备注 <strong class="text-amber-700">{{ totalNotesCount }}</strong> 条
        </span>
        <span class="text-[10px] text-slate-400">{{ formatSavedTime(draftSavedAt) }}</span>
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          class="inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-2 text-xs font-semibold text-white shadow-xs transition-colors hover:bg-indigo-700 disabled:cursor-not-allowed disabled:bg-slate-300"
          :disabled="orderedSelectedNodes.length === 0 || exporting"
          @click="openExportDialog"
        >
          <Loader2 v-if="exporting" class="h-3.5 w-3.5 animate-spin" />
          <FileBox v-else class="h-3.5 w-3.5" />
          {{ exporting ? '正在生成预组包...' : '生成预组文件 (.tmpre)' }}
        </button>
        <button
          type="button"
          class="rounded-lg border border-slate-200 bg-white px-2.5 py-2 text-xs text-slate-500 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
          title="清空当前预组草稿与备注"
          @click="emit('clear-draft')"
        >
          <Trash2 class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    <!-- Lightweight Pre-Export Confirmation Modal -->
    <div
      v-if="showExportConfirm"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-[1px]"
      @click.self="showExportConfirm = false"
    >
      <div class="w-full max-w-md rounded-xl border border-slate-200 bg-white shadow-xl overflow-hidden">
        <div class="flex items-center justify-between border-b border-slate-100 bg-indigo-50/70 px-4 py-3">
          <div class="flex items-center gap-2">
            <Sparkles class="h-4 w-4 text-indigo-600" />
            <h3 class="text-sm font-bold text-slate-900">确认生成说明书预组文件</h3>
          </div>
          <button
            type="button"
            class="rounded p-1 text-slate-400 hover:bg-white hover:text-slate-600"
            @click="showExportConfirm = false"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <div class="p-4 space-y-3 text-xs">
          <div class="rounded-lg border border-slate-200 bg-slate-50 p-3 space-y-1.5">
            <div class="flex justify-between">
              <span class="text-slate-500">项目名称</span>
              <span class="font-semibold text-slate-900">{{ title.trim() || '未命名预组说明书' }}</span>
            </div>
            <div class="flex justify-between">
              <span class="text-slate-500">已选章节</span>
              <span class="font-semibold text-slate-900">
                {{ orderedSelectedNodes.length }} 章（含并行 {{ selectedParallelCount }} 章）
              </span>
            </div>
            <div class="flex justify-between">
              <span class="text-slate-500">备注说明</span>
              <span class="font-semibold text-amber-700">
                全局 {{ globalNote.trim() ? 1 : 0 }} · 单章 {{ chapterNotesList.length }} · 章间 {{ gapNotes.length }}
              </span>
            </div>
            <div class="flex justify-between">
              <span class="text-slate-500">变量与预设</span>
              <span class="font-semibold text-blue-700">
                全量 {{ variables.length }} 变量 / {{ presets.length }} 预设（完整传递标签与解耦）
              </span>
            </div>
          </div>

          <div
            v-if="unselectedParallelGroupCount > 0 || emptyVariableCount > 0"
            class="rounded-lg border border-amber-200 bg-amber-50/70 p-2.5 space-y-1 text-[11px] text-amber-900"
          >
            <div v-if="unselectedParallelGroupCount > 0" class="flex items-center gap-1.5">
              <GitBranch class="h-3.5 w-3.5 shrink-0 text-violet-600" />
              <span>有 {{ unselectedParallelGroupCount }} 组并行备选章未勾选（未勾选并行章不会打入包内）</span>
            </div>
            <div v-if="emptyVariableCount > 0" class="flex items-center gap-1.5">
              <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600" />
              <span>有 {{ emptyVariableCount }} 个变量尚未赋值（可由接收方在工作台继续填写）</span>
            </div>
          </div>
        </div>

        <div class="flex items-center justify-end gap-2 border-t border-slate-100 bg-slate-50 px-4 py-3">
          <button
            type="button"
            class="rounded-md border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100"
            @click="showExportConfirm = false"
          >
            返回检查
          </button>
          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded-md bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-700"
            @click="confirmExport"
          >
            选择路径并生成 .tmpre
            <ArrowRight class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
