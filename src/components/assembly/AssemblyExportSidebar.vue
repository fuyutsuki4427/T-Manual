<script setup lang="ts">
import { computed, reactive, watch } from 'vue';
import {
  AlertOctagon,
  AlertTriangle,
  ClipboardList,
  FileDown,
  ListPlus,
  Loader2,
  Save,
  SlidersHorizontal,
  StickyNote,
} from 'lucide-vue-next';
import type {
  AssemblyChapterPreviewDto,
  AssemblyVariableUsageDto,
  ManualAssemblyPreviewResult,
  PresetDto,
  VariableDefDto,
} from '../../types/api';
import WordPageLayoutCard from '../WordPageLayoutCard.vue';

const props = defineProps<{
  presets: PresetDto[];
  activePresetId: number | null;
  variables: VariableDefDto[];
  overrides: Record<string, string>;
  orderedCheckedCount: number;
  checkedTwoColumnCount: number;
  assemblyPreview: ManualAssemblyPreviewResult | null;
  conflictChapters: AssemblyChapterPreviewDto[];
  unresolvedChapters: AssemblyChapterPreviewDto[];
  highlightedVarId: number | null;
  allowUnresolvedExport: boolean;
  wordPageLayoutSummary: string;
  wordPageLayoutError: string | null;
  exportingManual: boolean;
  exportIssue: string;
}>();

const emit = defineEmits<{
  (e: 'change-preset', presetId: number | null): void;
  (e: 'open-preset-manager'): void;
  (e: 'update-override', variableId: number, value: string): void;
  (e: 'save-override-to-preset', variableId: number, value: string): void;
  (e: 'update-variable-description', payload: {
    variableId: number;
    description: string;
    done?: (ok: boolean) => void;
  }): void;
  (e: 'update:highlightedVarId', variableId: number | null): void;
  (e: 'update:allowUnresolvedExport', value: boolean): void;
  (e: 'jump-to-editor', nodeId: number): void;
  (e: 'export-word'): void;
  (e: 'send-to-queue'): void;
}>();

const activePreset = computed(
  () => props.presets.find((p) => p.id === props.activePresetId) ?? null
);

const groupedAssemblyVariables = computed(() => {
  const list = props.assemblyPreview?.variables ?? [];
  const map = new Map<string, AssemblyVariableUsageDto[]>();
  for (const v of list) {
    const cat = v.category || '通用';
    if (!map.has(cat)) map.set(cat, []);
    map.get(cat)!.push(v);
  }
  return Array.from(map.entries()).map(([category, items]) => ({ category, items }));
});

const varDescById = computed(() => {
  const map = new Map<number, string>();
  for (const v of props.variables) map.set(v.id, v.description);
  return map;
});

const noteDrafts = reactive<Record<number, string>>({});
const dirtyNoteVarIds = reactive(new Set<number>());
const inFlightNoteVarIds = reactive(new Set<number>());

watch(
  [() => props.variables, () => props.assemblyPreview?.variables],
  () => {
    const items = props.assemblyPreview?.variables ?? [];
    for (const item of items) {
      if (!dirtyNoteVarIds.has(item.variableId) && !inFlightNoteVarIds.has(item.variableId)) {
        noteDrafts[item.variableId] = varDescById.value.get(item.variableId) ?? item.description ?? '';
      }
    }
  },
  { immediate: true }
);

function onAssemblyVarNoteInput(variableId: number) {
  dirtyNoteVarIds.add(variableId);
}

function resetAssemblyVarNote(v: AssemblyVariableUsageDto) {
  dirtyNoteVarIds.delete(v.variableId);
  noteDrafts[v.variableId] = varDescById.value.get(v.variableId) ?? v.description ?? '';
}

function commitAssemblyVarNote(v: AssemblyVariableUsageDto) {
  const next = (noteDrafts[v.variableId] ?? '').trim();
  const prev = (varDescById.value.get(v.variableId) ?? v.description ?? '').trim();
  if (next === prev && !inFlightNoteVarIds.has(v.variableId)) {
    dirtyNoteVarIds.delete(v.variableId);
    noteDrafts[v.variableId] = prev;
    return;
  }
  const variableId = v.variableId;
  inFlightNoteVarIds.add(variableId);
  emit('update-variable-description', {
    variableId,
    description: next,
    done: (ok) => {
      inFlightNoteVarIds.delete(variableId);
      if (ok && (noteDrafts[variableId] ?? '').trim() === next) {
        dirtyNoteVarIds.delete(variableId);
        noteDrafts[variableId] = next;
      }
    },
  });
}

function getEffectiveValue(v: AssemblyVariableUsageDto): string {
  const key = String(v.variableId);
  if (key in props.overrides) return props.overrides[key];
  if (activePreset.value && key in activePreset.value.values) {
    return activePreset.value.values[key];
  }
  return v.defaultValue;
}

function isOverridden(variableId: number): boolean {
  return String(variableId) in props.overrides;
}
</script>

<template>
  <!-- Preset Header -->
  <div class="border-b border-slate-200 p-3.5 space-y-2">
    <div class="flex items-center justify-between gap-2">
      <span class="min-w-0 truncate text-xs font-semibold uppercase tracking-wider text-slate-600">
        全书机型与变量汇总
      </span>
      <button
        type="button"
        class="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded px-2 py-0.5 text-xs font-medium text-blue-600 hover:bg-blue-50"
        @click="emit('open-preset-manager')"
      >
        <SlidersHorizontal class="h-3.5 w-3.5 shrink-0" />
        管理机型
      </button>
    </div>

    <select
      :value="activePresetId ?? ''"
      class="w-full min-w-0 truncate rounded-md border border-slate-300 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-800 focus:border-blue-500 focus:bg-white focus:outline-none"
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
  </div>

  <!-- Variables & Health Check Body -->
  <div class="flex-1 overflow-x-hidden overflow-y-auto p-3.5 space-y-3">
    <WordPageLayoutCard
      :two-column-chapter-count="checkedTwoColumnCount"
      :total-chapter-count="orderedCheckedCount"
    />

    <div
      v-if="orderedCheckedCount === 0"
      class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-5 text-center text-xs text-slate-400"
    >
      <ClipboardList class="mx-auto mb-2 h-8 w-8 text-slate-300" />
      <p class="font-medium text-slate-600">暂未选择组装章节</p>
      <p class="mt-1 leading-relaxed text-[11px]">
        勾选章节后，这里会自动汇总整份说明书涉及的全部变量，支持一次核对、批量修改并实时联动预览。
      </p>
    </div>

    <template v-else>
      <div class="grid grid-cols-3 gap-1.5 rounded-lg border border-slate-200 bg-slate-50 p-2 text-center">
        <div class="rounded bg-white px-1.5 py-1.5 shadow-2xs">
          <div class="text-sm font-bold text-slate-900">{{ assemblyPreview?.totalChapters ?? orderedCheckedCount }}</div>
          <div class="text-[10px] text-slate-400">已选章节</div>
        </div>
        <div class="rounded bg-white px-1.5 py-1.5 shadow-2xs">
          <div class="text-sm font-bold text-blue-700">{{ assemblyPreview?.variables.length ?? 0 }}</div>
          <div class="text-[10px] text-slate-400">涉及变量</div>
        </div>
        <div class="rounded bg-white px-1.5 py-1.5 shadow-2xs">
          <div class="text-sm font-bold text-emerald-700">{{ assemblyPreview?.totalReplacedCount ?? 0 }}</div>
          <div class="text-[10px] text-slate-400">预计替换</div>
        </div>
      </div>

      <div
        v-if="conflictChapters.length > 0"
        class="rounded-lg border border-rose-200 bg-rose-50 p-2.5 text-xs text-rose-800 space-y-1.5"
      >
        <div class="flex items-center gap-1.5 font-semibold">
          <AlertOctagon class="h-4 w-4 shrink-0 text-rose-600" />
          {{ conflictChapters.length }} 个章节存在重叠冲突（已阻止导出）
        </div>
        <div
          v-for="ch in conflictChapters"
          :key="ch.nodeId"
          class="flex items-center justify-between gap-2 text-[11px]"
        >
          <span class="truncate">• {{ ch.title }}（{{ ch.conflicts.length }}处）</span>
          <button
            type="button"
            class="shrink-0 whitespace-nowrap rounded bg-white px-1.5 py-0.5 text-[10px] font-medium text-rose-700 ring-1 ring-rose-200 hover:bg-rose-100"
            @click="emit('jump-to-editor', ch.nodeId)"
          >
            去修复
          </button>
        </div>
      </div>

      <div
        v-if="unresolvedChapters.length > 0"
        class="rounded-lg border border-amber-200 bg-amber-50 p-2.5 text-xs text-amber-900 space-y-1.5"
      >
        <div class="flex items-center gap-1.5 font-semibold">
          <AlertTriangle class="h-4 w-4 shrink-0 text-amber-600" />
          {{ unresolvedChapters.length }} 个章节有空参数或未匹配绑定
        </div>
        <div
          v-for="ch in unresolvedChapters"
          :key="ch.nodeId"
          class="flex items-center justify-between gap-2 text-[11px]"
        >
          <span class="truncate">• {{ ch.title }}（{{ ch.unresolvedBindings.length }}处）</span>
          <button
            type="button"
            class="shrink-0 whitespace-nowrap rounded bg-white px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200 hover:bg-amber-100"
            @click="emit('jump-to-editor', ch.nodeId)"
          >
            去修复
          </button>
        </div>
        <label class="mt-1 flex cursor-pointer items-center gap-1.5 border-t border-amber-200/70 pt-1.5 text-[11px] font-medium text-amber-950">
          <input
            :checked="allowUnresolvedExport"
            type="checkbox"
            class="rounded border-amber-400 text-amber-600"
            @change="emit('update:allowUnresolvedExport', ($event.target as HTMLInputElement).checked)"
          />
          保留上述未解决项的原文，继续组装导出
        </label>
      </div>

      <div
        v-if="assemblyPreview && assemblyPreview.variables.length === 0"
        class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-4 text-center text-xs text-slate-500"
      >
        所选章节暂未绑定变量，导出时将按原文高保真无缝合并。
      </div>

      <div v-else-if="groupedAssemblyVariables.length > 0" class="space-y-3">
        <div class="flex items-center justify-between text-[11px] text-slate-400">
          <span>点击变量卡片统计标签可在左侧高亮关联章节</span>
          <button
            v-if="highlightedVarId !== null"
            type="button"
            class="shrink-0 text-blue-600 hover:underline"
            @click="emit('update:highlightedVarId', null)"
          >
            取消高亮
          </button>
        </div>

        <div v-for="group in groupedAssemblyVariables" :key="group.category" class="space-y-2">
          <div class="text-[11px] font-semibold text-slate-500">
            {{ group.category }}（{{ group.items.length }}）
          </div>
          <div
            v-for="v in group.items"
            :key="v.variableId"
            class="rounded-lg border p-2.5 transition-all"
            :class="
              highlightedVarId === v.variableId
                ? 'border-amber-400 bg-amber-50/40 ring-1 ring-amber-200'
                : v.unresolvedCount > 0
                  ? 'border-amber-200 bg-amber-50/20'
                  : 'border-slate-200 bg-white'
            "
          >
            <div class="flex items-start justify-between gap-2">
              <div class="min-w-0 flex-1">
                <div class="truncate text-xs font-semibold text-slate-900">{{ v.label }}</div>
                <div class="truncate font-mono text-[10px] text-slate-400">{{ v.key }}</div>
              </div>
              <button
                type="button"
                class="shrink-0 whitespace-nowrap rounded-full px-1.5 py-0.5 text-[10px] font-medium transition-colors"
                :class="
                  highlightedVarId === v.variableId
                    ? 'bg-amber-500 text-white'
                    : 'bg-blue-50 text-blue-700 hover:bg-blue-100'
                "
                title="点击在左侧目录高亮使用此变量的章节"
                @click="emit('update:highlightedVarId', highlightedVarId === v.variableId ? null : v.variableId)"
              >
                {{ v.chapterCount }}章 · {{ v.occurrenceCount }}处
              </button>
            </div>

            <div class="mt-1.5 flex items-center gap-1.5 rounded-md border border-slate-200/90 bg-slate-50/70 px-2 py-1 focus-within:border-blue-400 focus-within:bg-white">
              <StickyNote class="h-3 w-3 shrink-0 text-slate-400" />
              <input
                v-model="noteDrafts[v.variableId]"
                type="text"
                placeholder="添加变量备注说明..."
                class="min-w-0 flex-1 bg-transparent text-[11px] text-slate-700 placeholder-slate-400 focus:outline-none"
                @input="onAssemblyVarNoteInput(v.variableId)"
                @blur="commitAssemblyVarNote(v)"
                @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
                @keydown.esc.prevent="resetAssemblyVarNote(v); ($event.target as HTMLInputElement).blur()"
              />
            </div>

            <div class="mt-2 flex items-center gap-1.5">
              <input
                type="text"
                :value="getEffectiveValue(v)"
                placeholder="输入整份说明书统一替换值..."
                class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs text-slate-900 focus:border-blue-500 focus:outline-none"
                @input="emit('update-override', v.variableId, ($event.target as HTMLInputElement).value)"
              />
              <button
                v-if="isOverridden(v.variableId) && activePresetId !== null"
                type="button"
                class="shrink-0 rounded-md border border-blue-200 bg-blue-50 p-1.5 text-blue-700 hover:bg-blue-100"
                title="将此修改保存到当前机型方案"
                @click="emit('save-override-to-preset', v.variableId, getEffectiveValue(v))"
              >
                <Save class="h-3.5 w-3.5" />
              </button>
            </div>

            <div v-if="v.unresolvedCount > 0" class="mt-1 text-[10px] text-amber-700">
              含 {{ v.unresolvedCount }} 处未匹配/失效绑定
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>

  <!-- Sticky Export Footer -->
  <div class="border-t border-slate-200 bg-slate-50 p-3.5 space-y-2">
    <div class="flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 text-[11px] text-slate-500">
      <span class="truncate" :title="wordPageLayoutSummary">
        {{ wordPageLayoutSummary }}
        <template v-if="checkedTwoColumnCount > 0">
          · <strong class="text-indigo-700">{{ checkedTwoColumnCount }}章两栏</strong>
        </template>
      </span>
      <span class="shrink-0 whitespace-nowrap font-mono text-emerald-700">WPS/Word 融合</span>
    </div>

    <p v-if="exportIssue" role="status" class="text-xs text-amber-800">{{ exportIssue }}</p>
    <button
      type="button"
      class="inline-flex w-full items-center justify-center gap-2 whitespace-nowrap rounded-lg bg-emerald-600 px-3 py-2.5 text-[13px] font-medium text-white shadow-sm hover:bg-emerald-700 disabled:opacity-40"
      :disabled="
        orderedCheckedCount === 0 ||
        Boolean(exportIssue) ||
        conflictChapters.length > 0 ||
        (unresolvedChapters.length > 0 && !allowUnresolvedExport) ||
        Boolean(wordPageLayoutError) ||
        exportingManual
      "
      @click="emit('export-word')"
    >
      <Loader2 v-if="exportingManual" class="h-4 w-4 shrink-0 animate-spin" />
      <FileDown v-else class="h-4 w-4 shrink-0" />
      <span class="truncate">
        {{
          exportingManual
            ? `正在合并导出 ${orderedCheckedCount} 章...`
            : `一键组装导出 Word (${orderedCheckedCount}章)`
        }}
      </span>
    </button>

    <button
      type="button"
      class="inline-flex w-full items-center justify-center gap-1.5 whitespace-nowrap rounded-md border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 disabled:opacity-40"
      :disabled="orderedCheckedCount === 0"
      @click="emit('send-to-queue')"
    >
      <ListPlus class="h-3.5 w-3.5 shrink-0" />
      导入到按序复制队列
    </button>
  </div>
</template>
