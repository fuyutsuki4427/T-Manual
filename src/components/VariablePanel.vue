<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import {
  AlertOctagon,
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronRight,
  ClipboardCopy,
  Crosshair,
  ExternalLink,
  FileDown,
  Globe,
  Info,
  Link2,
  ListPlus,
  Loader2,
  Pencil,
  RefreshCw,
  Save,
  SlidersHorizontal,
  StickyNote,
  Trash2,
  Unlink,
  X,
} from 'lucide-vue-next';
import type {
  BindingMode,
  BindingScope,
  FragmentDetail,
  PresetDto,
  RenderPreviewResult,
  UpdateBindingInput,
  UpsertVariableInput,
  VariableBindingDto,
  VariableDefDto,
} from '../types/api';

const props = defineProps<{
  fragment: FragmentDetail | null;
  variables: VariableDefDto[];
  presets: PresetDto[];
  activePresetId: number | null;
  overrides: Record<string, string>;
  activeBindingId: number | null;
  renderPreview: RenderPreviewResult | null;
  copying: boolean;
  exporting: boolean;
  quickOpening: boolean;
}>();

const emit = defineEmits<{
  (e: 'change-preset', presetId: number | null): void;
  (e: 'open-preset-manager'): void;
  (e: 'update-override', variableId: number, value: string): void;
  (e: 'save-override-to-preset', variableId: number, value: string): void;
  (e: 'save-override-to-default', variableId: number, value: string): void;
  (e: 'update-variable-description', payload: {
    variableId: number;
    description: string;
    done?: (ok: boolean) => void;
  }): void;
  (e: 'save-binding-edit', payload: {
    bindingId: number;
    variableUpdate: UpsertVariableInput | null;
    bindingUpdate: UpdateBindingInput | null;
    done?: (ok: boolean) => void;
  }): void;
  (e: 'start-reanchor-binding', payload: {
    bindingId: number;
    variableId?: number;
    scope?: BindingScope;
  }): void;
  (e: 'toggle-fragment-decoupled', decoupled: boolean): void;
  (e: 'toggle-binding-excluded', payload: { bindingId: number; excluded: boolean }): void;
  (e: 'locate-binding', binding: VariableBindingDto): void;
  (e: 'rebind-stale', bindingId: number): void;
  (e: 'delete-binding', binding: VariableBindingDto): void;
  (e: 'copy-rendered', allowUnresolved: boolean): void;
  (e: 'export-word'): void;
  (e: 'quick-open-word'): void;
  (e: 'enqueue-current'): void;
}>();

const activePreset = computed(
  () => props.presets.find((p) => p.id === props.activePresetId) ?? null
);

const varMap = computed(() => {
  const m = new Map<number, VariableDefDto>();
  for (const v of props.variables) m.set(v.id, v);
  return m;
});

function getEffectiveValue(variableId: number): string {
  const key = String(variableId);
  if (key in props.overrides) return props.overrides[key];
  if (activePreset.value && key in activePreset.value.values) {
    return activePreset.value.values[key];
  }
  return varMap.value.get(variableId)?.defaultValue ?? '';
}

function isOverridden(variableId: number): boolean {
  return String(variableId) in props.overrides;
}

const hasConflicts = computed(() => (props.renderPreview?.conflicts.length ?? 0) > 0);
const hasUnresolved = computed(() => (props.renderPreview?.unresolvedBindings.length ?? 0) > 0);
const outputDisabled = computed(() => props.copying || props.exporting || props.quickOpening ||
  !props.renderPreview || !props.fragment?.rtfMeta.editable || hasConflicts.value);

// Collapsible warnings (collapsed by default so formatting-run tips never hijack the panel)
const warningsExpanded = ref(false);
const decoupledSectionExpanded = ref(false);

watch(
  [() => props.fragment?.id, () => props.fragment?.contentHash],
  () => {
    warningsExpanded.value = false;
    decoupledSectionExpanded.value = false;
    editModalOpen.value = false;
  }
);

const parsedWarnings = computed(() => {
  const raw = props.renderPreview?.warnings ?? [];
  const formatRuns: string[] = [];
  const others: string[] = [];
  const fmtRegex = /^Binding\s+(\d+)\s+spans formatting runs in\s+(.+?)\s+at group depth\s+\d+\./i;
  for (const w of raw) {
    const match = w.match(fmtRegex);
    if (match) {
      formatRuns.push(`绑定 #${match[1]}（${match[2]}）：跨多段样式，继承首字符格式`);
    } else if (/spans formatting runs/i.test(w)) {
      formatRuns.push(w);
    } else {
      others.push(w);
    }
  }
  return { total: raw.length, formatRuns, others };
});

const activeBindings = computed(() => {
  const frag = props.fragment;
  if (!frag) return [];
  return frag.bindings.filter(
    (b) => b.mode === 'exact_occurrence' || (!frag.globalDecoupled && !b.excludedInFragment)
  );
});

const decoupledGlobalBindings = computed(() => {
  const frag = props.fragment;
  if (!frag) return [];
  return frag.bindings.filter(
    (b) => b.mode === 'global_text' && (frag.globalDecoupled || b.excludedInFragment)
  );
});

// Inline variable note drafts
const noteDrafts = reactive<Record<number, string>>({});
const dirtyNoteVarIds = reactive(new Set<number>());
const inFlightNoteVarIds = reactive(new Set<number>());
const savedNoteVarId = ref<number | null>(null);
let savedNoteTimer: ReturnType<typeof setTimeout> | null = null;

function storedVariableDescription(b: VariableBindingDto): string {
  return varMap.value.get(b.variableId)?.description ?? b.variableDescription ?? '';
}

watch(
  [() => props.fragment?.bindings, () => props.variables],
  () => {
    const bindings = props.fragment?.bindings ?? [];
    const activeIds = new Set<number>();
    for (const b of bindings) {
      activeIds.add(b.variableId);
      if (!dirtyNoteVarIds.has(b.variableId) && !inFlightNoteVarIds.has(b.variableId)) {
        noteDrafts[b.variableId] = storedVariableDescription(b);
      }
    }
    for (const key of Object.keys(noteDrafts)) {
      const id = Number(key);
      if (!activeIds.has(id) && !dirtyNoteVarIds.has(id) && !inFlightNoteVarIds.has(id)) {
        delete noteDrafts[id];
      }
    }
  },
  { immediate: true }
);

function onVariableNoteInput(variableId: number) {
  dirtyNoteVarIds.add(variableId);
}

function commitVariableDescription(b: VariableBindingDto) {
  const nextDesc = (noteDrafts[b.variableId] ?? '').trim();
  const prevDesc = storedVariableDescription(b).trim();
  if (nextDesc === prevDesc && !inFlightNoteVarIds.has(b.variableId)) {
    dirtyNoteVarIds.delete(b.variableId);
    noteDrafts[b.variableId] = prevDesc;
    return;
  }
  const variableId = b.variableId;
  inFlightNoteVarIds.add(variableId);
  emit('update-variable-description', {
    variableId,
    description: nextDesc,
    done: (ok) => {
      inFlightNoteVarIds.delete(variableId);
      if (ok) {
        if ((noteDrafts[variableId] ?? '').trim() === nextDesc) {
          dirtyNoteVarIds.delete(variableId);
          noteDrafts[variableId] = nextDesc;
        }
        savedNoteVarId.value = variableId;
        if (savedNoteTimer) clearTimeout(savedNoteTimer);
        savedNoteTimer = setTimeout(() => {
          savedNoteVarId.value = null;
        }, 1500);
      }
    },
  });
}

function resetVariableDescription(b: VariableBindingDto) {
  dirtyNoteVarIds.delete(b.variableId);
  noteDrafts[b.variableId] = storedVariableDescription(b);
}

function modeLabel(b: VariableBindingDto): string {
  if (b.mode === 'exact_occurrence') return '精准锚点';
  if (b.scope === 'shape_only') return '全文·仅标注';
  if (b.scope === 'body_only') return '全文·仅正文';
  return '全文内';
}

// Edit Variable & Binding Modal
const editModalOpen = ref(false);
const editSaving = ref(false);
const editingOriginal = ref<VariableBindingDto | null>(null);
const editForm = reactive({
  bindingId: 0,
  variableId: 0,
  mode: 'global_text' as BindingMode,
  sourceText: '',
  scope: 'all' as BindingScope,
  // Variable definition fields (for currently selected variableId)
  varKey: '',
  varLabel: '',
  varDefault: '',
  varCategory: '机型参数',
  varDescription: '',
});

function loadVarFieldsIntoEditForm(variableId: number) {
  const v = varMap.value.get(variableId);
  if (v) {
    editForm.varKey = v.key;
    editForm.varLabel = v.label;
    editForm.varDefault = v.defaultValue;
    editForm.varCategory = v.category;
    editForm.varDescription = v.description;
  } else if (editingOriginal.value && editingOriginal.value.variableId === variableId) {
    editForm.varKey = editingOriginal.value.variableKey;
    editForm.varLabel = editingOriginal.value.variableLabel;
    editForm.varDefault = '';
    editForm.varCategory = '通用';
    editForm.varDescription = editingOriginal.value.variableDescription;
  }
}

function openEditModal(b: VariableBindingDto) {
  editingOriginal.value = b;
  editForm.bindingId = b.id;
  editForm.variableId = b.variableId;
  editForm.mode = b.mode;
  editForm.sourceText = b.sourceText;
  editForm.scope = b.scope;
  loadVarFieldsIntoEditForm(b.variableId);
  editSaving.value = false;
  editModalOpen.value = true;
}

function onEditVariableSelectChange(nextVariableId: number) {
  editForm.variableId = nextVariableId;
  loadVarFieldsIntoEditForm(nextVariableId);
}

const editNeedsManualAnchor = computed(() => {
  const orig = editingOriginal.value;
  if (!orig) return false;
  return (
    orig.mode === 'global_text' &&
    editForm.mode === 'exact_occurrence' &&
    orig.matchCountInFragment !== 1
  );
});

function triggerReanchorFromModal() {
  const orig = editingOriginal.value;
  if (!orig) return;
  editModalOpen.value = false;
  emit('start-reanchor-binding', {
    bindingId: orig.id,
    variableId: editForm.variableId,
    scope: editForm.scope,
  });
}

function submitEditModal() {
  const orig = editingOriginal.value;
  if (!orig || editSaving.value) return;
  if (!editForm.varKey.trim() || !editForm.varLabel.trim()) return;
  if (editForm.mode === 'global_text' && !editForm.sourceText) return;

  const currentVar = varMap.value.get(editForm.variableId);
  const nextVarKey = editForm.varKey.trim();
  const nextVarLabel = editForm.varLabel.trim();
  const nextVarCategory = editForm.varCategory.trim() || '通用';
  const nextVarDescription = editForm.varDescription.trim();

  const variableChanged =
    !currentVar ||
    currentVar.key !== nextVarKey ||
    currentVar.label !== nextVarLabel ||
    currentVar.defaultValue !== editForm.varDefault ||
    currentVar.category !== nextVarCategory ||
    currentVar.description !== nextVarDescription;

  const variableUpdate: UpsertVariableInput | null = variableChanged
    ? {
        id: editForm.variableId,
        key: nextVarKey,
        label: nextVarLabel,
        defaultValue: editForm.varDefault,
        category: nextVarCategory,
        description: nextVarDescription,
      }
    : null;

  const bindingChanged =
    orig.variableId !== editForm.variableId ||
    orig.mode !== editForm.mode ||
    orig.scope !== editForm.scope ||
    (editForm.mode === 'global_text' && orig.sourceText !== editForm.sourceText);

  const bindingUpdate: UpdateBindingInput | null = bindingChanged
    ? {
        bindingId: orig.id,
        variableId: editForm.variableId,
        mode: editForm.mode,
        scope: editForm.scope,
        sourceText: editForm.mode === 'global_text' ? editForm.sourceText : undefined,
        fragmentId: props.fragment?.id ?? null,
      }
    : null;

  if (!variableUpdate && !bindingUpdate) {
    editModalOpen.value = false;
    return;
  }

  editSaving.value = true;
  emit('save-binding-edit', {
    bindingId: orig.id,
    variableUpdate,
    bindingUpdate,
    done: (ok) => {
      editSaving.value = false;
      if (ok) {
        editModalOpen.value = false;
      }
    },
  });
}
</script>

<template>
  <aside class="flex h-full min-w-0 shrink-0 flex-col bg-white">
    <!-- Active Preset Selector -->
    <div class="border-b border-slate-200 p-3.5 space-y-2">
      <div class="flex items-center justify-between gap-2">
        <span class="min-w-0 truncate text-xs font-semibold uppercase tracking-wider text-slate-500">
          机型方案与变量替换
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

    <!-- Main Variable Bindings List -->
    <div class="flex-1 overflow-x-hidden overflow-y-auto p-3.5 space-y-2.5">
      <div
        v-if="!fragment"
        class="py-16 text-center text-xs text-slate-400"
      >
        选择并录入片段后，在此查看和修改该片段的变量。
      </div>

      <template v-else>
        <!-- Global Coupling Status Bar -->
        <div
          v-if="fragment.globalDecoupled"
          class="flex items-center justify-between gap-2 rounded-lg border border-orange-200 bg-orange-50/90 px-2.5 py-2 text-[11px] text-orange-900"
        >
          <div class="flex min-w-0 items-center gap-1.5">
            <Unlink class="h-3.5 w-3.5 shrink-0 text-orange-600" />
            <span class="truncate font-medium">
              已整体解耦全文变量{{ fragment.globalPotentialCount > 0 ? `（屏蔽 ${fragment.globalPotentialCount} 处）` : '' }}
            </span>
          </div>
          <button
            type="button"
            class="shrink-0 whitespace-nowrap rounded border border-orange-300 bg-white px-2 py-0.5 text-[11px] font-medium text-orange-800 hover:bg-orange-100"
            @click="emit('toggle-fragment-decoupled', false)"
          >
            恢复联动
          </button>
        </div>

        <div
          v-else-if="fragment.globalAffectedCount > 0 || fragment.decoupledGlobalBindingCount > 0"
          class="flex items-center justify-between gap-2 rounded-lg border border-teal-200/80 bg-teal-50/60 px-2.5 py-1.5 text-[11px] text-teal-900"
        >
          <div class="flex min-w-0 items-center gap-1.5">
            <Globe class="h-3.5 w-3.5 shrink-0 text-teal-600" />
            <span class="truncate">
              全文联动：影响 <strong class="font-semibold">{{ fragment.globalAffectedCount }}</strong> 处
              <template v-if="fragment.decoupledGlobalBindingCount > 0">
                · 单条解耦 {{ fragment.decoupledGlobalBindingCount }} 个
              </template>
            </span>
          </div>
          <button
            type="button"
            class="shrink-0 whitespace-nowrap rounded border border-teal-200 bg-white px-2 py-0.5 text-[11px] font-medium text-teal-700 hover:border-orange-300 hover:bg-orange-50 hover:text-orange-700"
            title="解耦后本片段将不再受任何全文内变量影响"
            @click="emit('toggle-fragment-decoupled', true)"
          >
            本片段解耦
          </button>
        </div>

        <!-- Conflict Banner -->
        <div
          v-if="hasConflicts"
          class="rounded-lg border border-rose-200 bg-rose-50 p-2.5 text-xs text-rose-800 space-y-1"
        >
          <div class="flex items-center gap-1.5 font-semibold">
            <AlertOctagon class="h-4 w-4 shrink-0 text-rose-600" />
            检测到变量区域重叠冲突（已阻止复制/导出）
          </div>
          <div
            v-for="(c, idx) in renderPreview!.conflicts"
            :key="idx"
            class="text-[11px] leading-relaxed"
          >
            • {{ c.description }}
          </div>
        </div>

        <!-- Unresolved / Stale Banner -->
        <div
          v-if="hasUnresolved"
          class="rounded-lg border border-amber-200 bg-amber-50 p-2.5 text-xs text-amber-900 space-y-1"
        >
          <div class="flex items-center gap-1.5 font-semibold">
            <AlertTriangle class="h-4 w-4 shrink-0 text-amber-600" />
            {{ renderPreview!.unresolvedBindings.length }} 项参数为空、未匹配或已失效
          </div>
          <div
            v-for="u in renderPreview!.unresolvedBindings"
            :key="u.bindingId"
            class="text-[11px]"
          >
            • {{ u.variableLabel }}：{{ u.reason }}
          </div>
        </div>

        <!-- Compact Collapsible Warnings (collapsed by default) -->
        <div
          v-if="parsedWarnings.total > 0"
          class="rounded-lg border border-slate-200/90 bg-slate-50/90 text-[11px] text-slate-600"
        >
          <button
            type="button"
            class="flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left transition-colors hover:bg-slate-100/80"
            @click="warningsExpanded = !warningsExpanded"
          >
            <span class="flex min-w-0 items-center gap-1.5">
              <Info class="h-3.5 w-3.5 shrink-0 text-slate-400" />
              <span class="truncate font-medium text-slate-700">
                <template v-if="parsedWarnings.others.length > 0 && parsedWarnings.formatRuns.length > 0">
                  替换提示：{{ parsedWarnings.others.length }} 条注意 + {{ parsedWarnings.formatRuns.length }} 处跨格式
                </template>
                <template v-else-if="parsedWarnings.formatRuns.length > 0">
                  替换提示：{{ parsedWarnings.formatRuns.length }} 处跨格式（默认继承首字符格式）
                </template>
                <template v-else>
                  替换提示（{{ parsedWarnings.others.length }} 条）
                </template>
              </span>
            </span>
            <span class="inline-flex shrink-0 items-center gap-0.5 text-[10px] text-slate-400">
              {{ warningsExpanded ? '收起' : '详情' }}
              <ChevronDown v-if="warningsExpanded" class="h-3 w-3" />
              <ChevronRight v-else class="h-3 w-3" />
            </span>
          </button>
          <div
            v-if="warningsExpanded"
            class="max-h-40 overflow-y-auto border-t border-slate-200/80 px-2.5 py-2 space-y-1 text-[11px] leading-relaxed text-slate-500"
          >
            <div v-for="(w, idx) in parsedWarnings.others" :key="`o-${idx}`" class="text-amber-800">
              • {{ w }}
            </div>
            <div v-for="(w, idx) in parsedWarnings.formatRuns" :key="`f-${idx}`">
              • {{ w }}
            </div>
          </div>
        </div>

        <!-- Empty Bindings State -->
        <div
          v-if="activeBindings.length === 0 && decoupledGlobalBindings.length === 0"
          class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-5 text-center text-xs text-slate-500"
        >
          <p class="font-medium text-slate-700">当前片段尚未绑定变量</p>
          <p class="mt-1 leading-relaxed text-[11px] text-slate-400">
            在中间「标变量视图」用鼠标划选型号、电压或组合图标注数字，即可设为单处精准锚点或全文内同名变量。
          </p>
        </div>

        <!-- Active Binding Cards -->
        <div
          v-for="b in activeBindings"
          :key="b.id"
          class="rounded-lg border p-3 transition-all"
          :class="
            b.stale
              ? 'border-amber-300 bg-amber-50/50'
              : b.id === activeBindingId
                ? 'border-blue-400 bg-blue-50/50 ring-1 ring-blue-200'
                : 'border-slate-200 bg-white hover:border-slate-300'
          "
        >
          <div class="flex items-start justify-between gap-2">
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <span class="min-w-0 truncate text-xs font-semibold text-slate-900">
                  {{ b.variableLabel }}
                </span>
                <span
                  class="shrink-0 whitespace-nowrap rounded px-1.5 py-0.2 text-[10px] font-medium"
                  :class="
                    b.mode === 'exact_occurrence'
                      ? 'bg-indigo-100 text-indigo-700'
                      : 'bg-teal-100 text-teal-800'
                  "
                >
                  {{ modeLabel(b) }}
                </span>
                <span
                  v-if="b.mode === 'global_text'"
                  class="shrink-0 whitespace-nowrap rounded bg-slate-100 px-1 py-0.2 text-[10px] text-slate-500"
                  :title="`本片段命中 ${b.matchCountInFragment} 处；全文共影响 ${b.globalAffectedFragments} 个章节 ${b.globalAffectedOccurrences} 处`"
                >
                  本段{{ b.matchCountInFragment }}处 · 全文{{ b.globalAffectedFragments }}章
                </span>
              </div>
              <div class="mt-0.5 truncate font-mono text-[11px] text-slate-400" :title="b.sourceText">
                原文: "{{ b.sourceText }}"
              </div>
            </div>

            <div class="flex shrink-0 items-center gap-0.5">
              <button
                v-if="!b.stale"
                type="button"
                class="rounded p-1 text-slate-500 hover:bg-blue-50 hover:text-blue-600"
                title="在片段中高亮定位"
                @click="emit('locate-binding', b)"
              >
                <Crosshair class="h-3.5 w-3.5" />
              </button>
              <button
                v-else
                type="button"
                class="inline-flex shrink-0 items-center gap-0.5 whitespace-nowrap rounded bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 hover:bg-amber-200"
                title="重新划选位置修复失效锚点"
                @click="emit('rebind-stale', b.id)"
              >
                <RefreshCw class="h-3 w-3 shrink-0" />
                重绑
              </button>
              <button
                type="button"
                class="rounded p-1 text-slate-500 hover:bg-blue-50 hover:text-blue-600"
                title="编辑变量定义与绑定规则"
                @click="openEditModal(b)"
              >
                <Pencil class="h-3.5 w-3.5" />
              </button>
              <button
                v-if="b.mode === 'global_text'"
                type="button"
                class="rounded p-1 text-slate-400 hover:bg-orange-50 hover:text-orange-600"
                title="仅在本片段解耦此全文变量（不影响其他章节）"
                @click="emit('toggle-binding-excluded', { bindingId: b.id, excluded: true })"
              >
                <Unlink class="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                class="rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                :title="b.mode === 'global_text' ? '删除此全文变量规则（全库生效）' : '删除此绑定'"
                @click="emit('delete-binding', b)"
              >
                <Trash2 class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div v-if="b.stale" class="mt-1.5 text-[11px] text-amber-800">
            失效原因：{{ b.staleReason || '片段已重新录入，请点右上角「重绑」重新确认位置' }}
          </div>

          <!-- Inline Variable Note / Description -->
          <div class="mt-2 flex items-center gap-1.5 rounded-md border border-slate-200/90 bg-slate-50/70 px-2 py-1 focus-within:border-blue-400 focus-within:bg-white">
            <StickyNote class="h-3 w-3 shrink-0 text-slate-400" />
            <input
              v-model="noteDrafts[b.variableId]"
              type="text"
              placeholder="添加备注说明（如参数含义、单位）..."
              class="min-w-0 flex-1 bg-transparent text-[11px] text-slate-700 placeholder-slate-400 focus:outline-none"
              @input="onVariableNoteInput(b.variableId)"
              @blur="commitVariableDescription(b)"
              @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
              @keydown.esc.prevent="resetVariableDescription(b); ($event.target as HTMLInputElement).blur()"
            />
            <span
              v-if="savedNoteVarId === b.variableId"
              class="inline-flex shrink-0 items-center gap-0.5 text-[10px] font-medium text-emerald-600"
            >
              <Check class="h-3 w-3" />
              已存
            </span>
          </div>

          <!-- Active value input -->
          <div class="mt-2 flex items-center gap-1.5">
            <input
              type="text"
              :value="getEffectiveValue(b.variableId)"
              placeholder="输入当前机型替换值..."
              class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs text-slate-900 focus:border-blue-500 focus:outline-none"
              @input="emit('update-override', b.variableId, ($event.target as HTMLInputElement).value)"
            />
            <button
              v-if="isOverridden(b.variableId) && activePresetId !== null"
              type="button"
              class="shrink-0 rounded-md border border-blue-200 bg-blue-50 p-1.5 text-blue-700 hover:bg-blue-100"
              title="将此修改保存到当前机型方案"
              @click="emit('save-override-to-preset', b.variableId, getEffectiveValue(b.variableId))"
            >
              <Save class="h-3.5 w-3.5" />
            </button>
            <button
              v-else-if="isOverridden(b.variableId) && activePresetId === null"
              type="button"
              class="shrink-0 rounded-md border border-emerald-200 bg-emerald-50 p-1.5 text-emerald-700 hover:bg-emerald-100"
              title="将此修改保存为该变量的默认基础值"
              @click="emit('save-override-to-default', b.variableId, getEffectiveValue(b.variableId))"
            >
              <Save class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <!-- Decoupled Global Bindings Section (collapsible) -->
        <div
          v-if="decoupledGlobalBindings.length > 0"
          class="rounded-lg border border-dashed border-orange-200 bg-orange-50/35"
        >
          <button
            type="button"
            class="flex w-full items-center justify-between gap-2 px-2.5 py-2 text-left text-[11px] font-medium text-orange-800 hover:bg-orange-50/70"
            @click="decoupledSectionExpanded = !decoupledSectionExpanded"
          >
            <span class="flex min-w-0 items-center gap-1.5">
              <Unlink class="h-3.5 w-3.5 shrink-0 text-orange-500" />
              <span class="truncate">
                本片段已解耦的全文变量 ({{ decoupledGlobalBindings.length }})
              </span>
            </span>
            <ChevronDown v-if="decoupledSectionExpanded" class="h-3.5 w-3.5 shrink-0 text-orange-400" />
            <ChevronRight v-else class="h-3.5 w-3.5 shrink-0 text-orange-400" />
          </button>

          <div
            v-if="decoupledSectionExpanded"
            class="border-t border-orange-200/70 p-2 space-y-1.5"
          >
            <div
              v-for="b in decoupledGlobalBindings"
              :key="b.id"
              class="flex items-center justify-between gap-2 rounded-md border border-slate-200/80 bg-white/90 px-2.5 py-2 text-[11px]"
            >
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5">
                  <span class="truncate font-medium text-slate-700">{{ b.variableLabel }}</span>
                  <span class="shrink-0 rounded bg-slate-100 px-1 py-0.2 text-[10px] text-slate-500">
                    命中{{ b.matchCountInFragment }}处
                  </span>
                </div>
                <div class="mt-0.5 truncate font-mono text-[10px] text-slate-400">
                  原文: "{{ b.sourceText }}"
                </div>
              </div>
              <div class="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  class="rounded p-1 text-slate-400 hover:bg-blue-50 hover:text-blue-600"
                  title="编辑变量定义与全文规则"
                  @click="openEditModal(b)"
                >
                  <Pencil class="h-3 w-3" />
                </button>
                <button
                  v-if="!fragment.globalDecoupled"
                  type="button"
                  class="inline-flex items-center gap-0.5 whitespace-nowrap rounded border border-teal-200 bg-teal-50 px-1.5 py-0.5 text-[10px] font-medium text-teal-700 hover:bg-teal-100"
                  title="恢复此全文变量在本片段生效"
                  @click="emit('toggle-binding-excluded', { bindingId: b.id, excluded: false })"
                >
                  <Link2 class="h-3 w-3" />
                  恢复
                </button>
              </div>
            </div>
          </div>
        </div>
      </template>
    </div>

    <!-- Sticky Footer CTA -->
    <div v-if="fragment" class="border-t border-slate-200 bg-slate-50 p-3.5 space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 text-[11px] text-slate-500">
        <span class="min-w-0">
          <template v-if="renderPreview">
            预计替换 <strong class="text-slate-800">{{ renderPreview.replacedCount }}</strong> 处
          </template>
          <template v-else>等待参数核对</template>
          <template v-if="(renderPreview?.shapeReplacedCount ?? 0) > 0">
            （含 <strong class="text-indigo-700">{{ renderPreview!.shapeReplacedCount }}</strong> 处组合图标注）
          </template>
        </span>
        <span class="shrink-0 whitespace-nowrap font-mono text-emerald-700">纯 RTF 保真</span>
      </div>

      <div class="grid grid-cols-2 gap-2">
        <button
          type="button"
          class="inline-flex min-w-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg bg-emerald-600 px-2.5 py-2.5 text-xs font-medium text-white shadow-sm hover:bg-emerald-700 disabled:opacity-40"
          :disabled="outputDisabled"
          title="选择保存路径，将当前章节成品导出为 Word/RTF 文件"
          @click="emit('export-word')"
        >
          <Loader2 v-if="exporting" class="h-3.5 w-3.5 shrink-0 animate-spin" />
          <FileDown v-else class="h-3.5 w-3.5 shrink-0" />
          <span class="truncate">{{ exporting ? '导出中...' : '导出到 Word' }}</span>
        </button>

        <button
          type="button"
          class="inline-flex min-w-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg bg-teal-600 px-2.5 py-2.5 text-xs font-medium text-white shadow-sm hover:bg-teal-700 disabled:opacity-40"
          :disabled="outputDisabled"
          title="生成临时 Word 文件并立即打开显示当前章节，下次点击时自动删除已关闭的旧临时文件"
          @click="emit('quick-open-word')"
        >
          <Loader2 v-if="quickOpening" class="h-3.5 w-3.5 shrink-0 animate-spin" />
          <ExternalLink v-else class="h-3.5 w-3.5 shrink-0" />
          <span class="truncate">{{ quickOpening ? '打开中...' : 'Word 快速打开' }}</span>
        </button>
      </div>

      <button
        type="button"
        class="inline-flex w-full items-center justify-center gap-2 whitespace-nowrap rounded-lg bg-blue-600 px-3 py-2.5 text-[13px] font-medium text-white shadow-sm hover:bg-blue-700 disabled:opacity-40"
        :disabled="outputDisabled"
        @click="emit('copy-rendered', false)"
      >
        <ClipboardCopy class="h-4 w-4 shrink-0" />
        <span class="truncate">一键复制成品到剪贴板</span>
      </button>

      <div class="flex flex-wrap items-center gap-2">
        <button
          v-if="hasUnresolved && !hasConflicts"
          type="button"
          class="min-w-[136px] flex-1 whitespace-nowrap rounded-md border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-xs font-medium text-amber-800 hover:bg-amber-100"
          :disabled="outputDisabled"
          @click="emit('copy-rendered', true)"
        >
          保留未解决项原文并复制
        </button>
        <button
          type="button"
          class="inline-flex min-w-[136px] flex-1 items-center justify-center gap-1.5 whitespace-nowrap rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
          @click="emit('enqueue-current')"
        >
          <ListPlus class="h-3.5 w-3.5 shrink-0" />
          加入按序复制队列
        </button>
      </div>
    </div>

    <!-- Edit Variable & Binding Modal -->
    <div
      v-if="editModalOpen && editingOriginal"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4"
      @click.self="editModalOpen = false"
    >
      <div class="w-full max-w-lg rounded-xl bg-white p-5 shadow-2xl ring-1 ring-slate-200">
        <div class="mb-3 flex items-center justify-between">
          <h3 class="text-base font-semibold text-slate-900">编辑变量与绑定规则</h3>
          <button
            type="button"
            class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
            @click="editModalOpen = false"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <form class="space-y-4 text-xs" @submit.prevent="submitEditModal">
          <!-- Binding Rule Section -->
          <div class="rounded-lg border border-slate-200 bg-slate-50/70 p-3 space-y-3">
            <div class="font-semibold text-slate-700">绑定规则</div>

            <div>
              <label class="mb-1 block text-[11px] text-slate-600">关联变量</label>
              <select
                :value="editForm.variableId"
                class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                @change="onEditVariableSelectChange(Number(($event.target as HTMLSelectElement).value))"
              >
                <option v-for="v in variables" :key="v.id" :value="v.id">
                  [{{ v.category }}] {{ v.label }} ({{ v.key }}) — 默认: {{ v.defaultValue }}
                </option>
              </select>
            </div>

            <div>
              <label class="mb-1 block text-[11px] text-slate-600">替换模式</label>
              <div class="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  class="rounded-lg border p-2 text-left transition-colors"
                  :class="
                    editForm.mode === 'exact_occurrence'
                      ? 'border-indigo-500 bg-indigo-50 text-indigo-900'
                      : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'
                  "
                  @click="editForm.mode = 'exact_occurrence'"
                >
                  <div class="font-semibold">单处精准锚点</div>
                  <div class="mt-0.5 text-[10px] opacity-80">仅替换当前片段内指定位置</div>
                </button>
                <button
                  type="button"
                  class="rounded-lg border p-2 text-left transition-colors"
                  :class="
                    editForm.mode === 'global_text'
                      ? 'border-teal-500 bg-teal-50 text-teal-900'
                      : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'
                  "
                  @click="editForm.mode = 'global_text'"
                >
                  <div class="font-semibold">全文内同名替换</div>
                  <div class="mt-0.5 text-[10px] opacity-80">全库所有未解耦片段同步生效</div>
                </button>
              </div>
            </div>

            <template v-if="editForm.mode === 'global_text'">
              <div class="grid grid-cols-2 gap-2.5">
                <div>
                  <label class="mb-1 block text-[11px] text-slate-600">匹配原文 *</label>
                  <input
                    v-model="editForm.sourceText"
                    type="text"
                    required
                    class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 font-mono text-xs focus:border-blue-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label class="mb-1 block text-[11px] text-slate-600">替换范围</label>
                  <select
                    v-model="editForm.scope"
                    class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                  >
                    <option value="all">全部（正文 + 表格 + 组合图标注）</option>
                    <option value="body_only">仅正文与表格</option>
                    <option value="shape_only">仅组合图标注框</option>
                  </select>
                </div>
              </div>
              <p class="text-[11px] text-teal-700">
                提示：全文内规则修改后将同步更新全库所有未解耦章节。
              </p>
            </template>

            <div
              v-else
              class="flex flex-wrap items-center justify-between gap-2 rounded-md border border-indigo-200/80 bg-white px-2.5 py-2"
            >
              <div class="min-w-0 flex-1">
                <div class="text-[11px] text-slate-500">
                  当前锚定原文：<span class="font-mono font-semibold text-slate-800">"{{ editingOriginal.sourceText }}"</span>
                </div>
                <div v-if="editNeedsManualAnchor" class="mt-0.5 text-[10px] text-amber-700">
                  该全文规则在当前片段命中 {{ editingOriginal.matchCountInFragment }} 处，转为精准锚点请先在片段中划选目标位置。
                </div>
              </div>
              <button
                type="button"
                class="inline-flex shrink-0 items-center gap-1 rounded border border-indigo-300 bg-indigo-50 px-2.5 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100"
                @click="triggerReanchorFromModal"
              >
                <Crosshair class="h-3 w-3" />
                重新划选位置
              </button>
            </div>
          </div>

          <!-- Variable Definition Section -->
          <div class="rounded-lg border border-slate-200 bg-slate-50/70 p-3 space-y-2.5">
            <div class="flex items-center justify-between">
              <span class="font-semibold text-slate-700">变量定义（全局共享）</span>
              <span class="text-[10px] text-slate-400">修改后同步更新引用此变量的全部绑定</span>
            </div>
            <div class="grid grid-cols-2 gap-2.5">
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">变量显示名 *</label>
                <input
                  v-model="editForm.varLabel"
                  type="text"
                  required
                  class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">变量标识 Key *</label>
                <input
                  v-model="editForm.varKey"
                  type="text"
                  required
                  class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 font-mono text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">默认基础值</label>
                <input
                  v-model="editForm.varDefault"
                  type="text"
                  class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="mb-1 block text-[11px] text-slate-600">分组</label>
                <input
                  v-model="editForm.varCategory"
                  type="text"
                  class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
              <div class="col-span-2">
                <label class="mb-1 block text-[11px] text-slate-600">备注说明（可选）</label>
                <input
                  v-model="editForm.varDescription"
                  type="text"
                  placeholder="如：动力输出轴最大功率 kW(HP)、参数用途说明"
                  class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
                />
              </div>
            </div>
          </div>

          <div class="flex justify-end gap-2 pt-1">
            <button
              type="button"
              class="rounded-md border border-slate-200 px-3.5 py-1.5 text-xs text-slate-600 hover:bg-slate-50"
              @click="editModalOpen = false"
            >
              取消
            </button>
            <button
              type="submit"
              class="inline-flex items-center gap-1 rounded-md bg-blue-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
              :disabled="editSaving || editNeedsManualAnchor"
            >
              <Loader2 v-if="editSaving" class="h-3.5 w-3.5 animate-spin" />
              <Check v-else class="h-3.5 w-3.5" />
              保存修改
            </button>
          </div>
        </form>
      </div>
    </div>
  </aside>
</template>
