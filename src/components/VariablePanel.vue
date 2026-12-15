<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import {
  AlertOctagon,
  AlertTriangle,
  Check,
  ClipboardCopy,
  Crosshair,
  ExternalLink,
  FileDown,
  ListPlus,
  Loader2,
  RefreshCw,
  Save,
  SlidersHorizontal,
  StickyNote,
  Trash2,
} from 'lucide-vue-next';
import type {
  FragmentDetail,
  PresetDto,
  RenderPreviewResult,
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
  (e: 'update-variable-description', payload: {
    variableId: number;
    description: string;
    done?: (ok: boolean) => void;
  }): void;
  (e: 'locate-binding', binding: VariableBindingDto): void;
  (e: 'rebind-stale', bindingId: number): void;
  (e: 'delete-binding', bindingId: number): void;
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
  if (b.scope === 'shape_only') return '仅组合图标注';
  if (b.scope === 'body_only') return '仅正文/表格';
  return '片段内同名';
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
    <div class="flex-1 overflow-x-hidden overflow-y-auto p-3.5 space-y-3">
      <div
        v-if="!fragment"
        class="py-16 text-center text-xs text-slate-400"
      >
        选择并录入片段后，在此查看和修改该片段的变量。
      </div>

      <template v-else>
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
            {{ renderPreview!.unresolvedBindings.length }} 个绑定未匹配或已失效
          </div>
          <div
            v-for="u in renderPreview!.unresolvedBindings"
            :key="u.bindingId"
            class="text-[11px]"
          >
            • {{ u.variableLabel }}：{{ u.reason }}
          </div>
        </div>

        <!-- Warnings -->
        <div
          v-if="(renderPreview?.warnings.length ?? 0) > 0"
          class="rounded-lg border border-slate-200 bg-slate-50 p-2.5 text-[11px] text-slate-600 space-y-0.5"
        >
          <div class="font-medium text-slate-700">替换提示：</div>
          <div v-for="(w, idx) in renderPreview!.warnings" :key="idx">• {{ w }}</div>
        </div>

        <!-- Empty Bindings State -->
        <div
          v-if="fragment.bindings.length === 0"
          class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-5 text-center text-xs text-slate-500"
        >
          <p class="font-medium text-slate-700">当前片段尚未绑定变量</p>
          <p class="mt-1 leading-relaxed text-[11px] text-slate-400">
            在中间「标变量视图」用鼠标划选型号、电压或组合图标注数字，即可设为变量。
          </p>
        </div>

        <!-- Binding Cards -->
        <div
          v-for="b in fragment.bindings"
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
                      : 'bg-slate-100 text-slate-600'
                  "
                >
                  {{ modeLabel(b) }}
                </span>
              </div>
              <div class="mt-0.5 truncate font-mono text-[11px] text-slate-400">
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
                class="rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                title="删除此绑定"
                @click="emit('delete-binding', b.id)"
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
          </div>
        </div>
      </template>
    </div>

    <!-- Sticky Footer CTA -->
    <div v-if="fragment" class="border-t border-slate-200 bg-slate-50 p-3.5 space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 text-[11px] text-slate-500">
        <span class="min-w-0">
          预计替换
          <strong class="text-slate-800">{{ renderPreview?.replacedCount ?? 0 }}</strong> 处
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
          :disabled="exporting || quickOpening || copying || hasConflicts"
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
          :disabled="quickOpening || exporting || copying || hasConflicts"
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
        :disabled="copying || exporting || quickOpening || hasConflicts"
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
          :disabled="copying || exporting || quickOpening"
          @click="emit('copy-rendered', true)"
        >
          忽略失效项强行复制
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
  </aside>
</template>
