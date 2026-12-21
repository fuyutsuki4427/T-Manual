<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue';
import { Check, Search, X } from 'lucide-vue-next';
import type { BindingMode, BindingScope, RtfSegmentDto, VariableDefDto } from '../../types/api';

export interface BindingSelectionInfo {
  segmentId: number;
  segmentKind: RtfSegmentDto['kind'];
  segmentLabel: string;
  inferredHeader: string;
  charStart: number;
  charEnd: number;
  sourceText: string;
  inferredDescription: string;
}

const props = defineProps<{
  open: boolean;
  selection: BindingSelectionInfo | null;
  variables: VariableDefDto[];
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'submit', payload: {
    variableId: number | null;
    newVarKey: string;
    newVarLabel: string;
    newVarDefault: string;
    newVarCategory: string;
    newVarDescription: string;
    mode: BindingMode;
    sourceText: string;
    scope: BindingScope;
    segmentId: number;
    charStart: number;
    charEnd: number;
  }): void;
}>();

const existingVarSearch = ref('');
const newLabelInputEl = ref<HTMLInputElement | null>(null);
const existingVarSearchInputEl = ref<HTMLInputElement | null>(null);

const form = reactive({
  createNew: true,
  existingVariableId: null as number | null,
  newKey: '',
  newLabel: '',
  newDefault: '',
  newCategory: '通用',
  newDescription: '',
  mode: 'global_text' as BindingMode,
  scope: 'all' as BindingScope,
});

const filteredVariables = computed(() => {
  const q = existingVarSearch.value.trim().toLowerCase();
  if (!q) return props.variables;
  return props.variables.filter(
    (v) =>
      v.label.toLowerCase().includes(q) ||
      v.key.toLowerCase().includes(q) ||
      v.category.toLowerCase().includes(q) ||
      v.defaultValue.toLowerCase().includes(q) ||
      v.description.toLowerCase().includes(q)
  );
});

watch(
  [() => props.open, () => props.selection],
  ([isOpen, sel]) => {
    if (!isOpen || !sel) return;
    const trimmed = sel.sourceText.trim();
    const isNumericOrShort = /^\d+([.-]\d+)?$/.test(trimmed) || trimmed.length <= 2;
    form.mode = sel.segmentKind === 'shape_text' || isNumericOrShort ? 'exact_occurrence' : 'global_text';
    form.scope = sel.segmentKind === 'shape_text' ? 'shape_only' : 'all';

    const baseKey =
      sel.segmentKind === 'shape_text'
        ? `callout_${trimmed}`
        : `var_${Date.now().toString().slice(-4)}`;
    form.newKey = baseKey.replace(/[^a-zA-Z0-9_\u4e00-\u9fa5-]/g, '_');
    if (sel.segmentKind === 'shape_text') {
      form.newLabel = `标注 ${trimmed}`;
    } else if (sel.inferredHeader) {
      form.newLabel = sel.inferredHeader;
    } else {
      form.newLabel = trimmed.slice(0, 16);
    }
    form.newDefault = sel.sourceText;
    form.newCategory = sel.segmentKind === 'shape_text' ? '图片标注' : '机型参数';
    form.newDescription = sel.inferredDescription;

    const matchedVar = props.variables.find(
      (v) =>
        v.defaultValue === sel.sourceText ||
        v.label === sel.sourceText ||
        (sel.inferredHeader ? v.label === sel.inferredHeader : false)
    );
    if (matchedVar) {
      form.createNew = false;
      form.existingVariableId = matchedVar.id;
    } else {
      form.createNew = true;
      form.existingVariableId = props.variables[0]?.id ?? null;
    }
    existingVarSearch.value = '';

    void nextTick(() => {
      if (form.createNew) {
        newLabelInputEl.value?.focus();
        newLabelInputEl.value?.select();
      } else {
        existingVarSearchInputEl.value?.focus();
      }
    });
  }
);

watch(
  () => form.createNew,
  (isNew) => {
    if (!props.open) return;
    void nextTick(() => {
      if (isNew) {
        newLabelInputEl.value?.focus();
        newLabelInputEl.value?.select();
      } else {
        existingVarSearchInputEl.value?.focus();
      }
    });
  }
);

function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape' && props.open) {
    emit('close');
  }
}

window.addEventListener('keydown', onKeyDown);
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeyDown);
});

function submitBind() {
  const sel = props.selection;
  if (!sel) return;
  if (!form.createNew && !form.existingVariableId) return;
  if (form.createNew && (!form.newKey.trim() || !form.newLabel.trim())) return;

  emit('submit', {
    variableId: form.createNew ? null : form.existingVariableId,
    newVarKey: form.newKey.trim(),
    newVarLabel: form.newLabel.trim(),
    newVarDefault: form.newDefault,
    newVarCategory: form.newCategory.trim() || '通用',
    newVarDescription: form.newDescription.trim(),
    mode: form.mode,
    sourceText: sel.sourceText,
    scope: form.scope,
    segmentId: sel.segmentId,
    charStart: sel.charStart,
    charEnd: sel.charEnd,
  });
}
</script>

<template>
  <div
    v-if="open && selection"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4"
    @click.self="emit('close')"
  >
    <div class="w-full max-w-md rounded-xl bg-white p-5 shadow-xl ring-1 ring-slate-200">
      <div class="mb-3 flex items-center justify-between">
        <h3 class="text-base font-semibold text-slate-900">将选中内容设为变量</h3>
        <button type="button" class="text-slate-400 hover:text-slate-600" @click="emit('close')">
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="mb-4 rounded-lg bg-slate-50 p-3 text-xs ring-1 ring-slate-200/80">
        <div class="flex flex-wrap items-center justify-between gap-1.5 text-slate-500">
          <span>来源位置：{{ selection.segmentLabel }}</span>
          <span
            v-if="selection.inferredHeader"
            class="rounded bg-teal-50 px-1.5 py-0.5 text-[10px] font-medium text-teal-700 ring-1 ring-teal-200/70"
          >
            表头识别：{{ selection.inferredHeader }}
          </span>
        </div>
        <div class="mt-1 font-mono text-sm font-semibold text-blue-700 break-all">
          "{{ selection.sourceText }}"
        </div>
      </div>

      <form class="space-y-3.5 text-xs" @submit.prevent="submitBind">
        <!-- Mode -->
        <div>
          <label class="mb-1.5 block font-medium text-slate-700">替换模式</label>
          <div class="grid grid-cols-2 gap-2">
            <button
              type="button"
              class="rounded-lg border p-2 text-left transition-colors"
              :class="
                form.mode === 'exact_occurrence'
                  ? 'border-blue-500 bg-blue-50 text-blue-900'
                  : 'border-slate-200 text-slate-600 hover:bg-slate-50'
              "
              @click="form.mode = 'exact_occurrence'"
            >
              <div class="font-semibold">单处精准锚点</div>
              <div class="mt-0.5 text-[10px] opacity-80">仅替换这一处，绝不误伤其他数字</div>
            </button>
            <button
              type="button"
              class="rounded-lg border p-2 text-left transition-colors"
              :class="
                form.mode === 'global_text'
                  ? 'border-teal-500 bg-teal-50 text-teal-900'
                  : 'border-slate-200 text-slate-600 hover:bg-slate-50'
              "
              @click="form.mode = 'global_text'"
            >
              <div class="font-semibold">全文内同名替换</div>
              <div class="mt-0.5 text-[10px] opacity-80">全库所有未解耦片段同步生效，支持单章解耦</div>
            </button>
          </div>
        </div>

        <!-- Scope (only for global_text) -->
        <div v-if="form.mode === 'global_text'">
          <label class="mb-1 block font-medium text-slate-700">替换范围</label>
          <select
            v-model="form.scope"
            class="w-full rounded-md border border-slate-300 px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
          >
            <option value="all">全部（正文 + 表格 + 组合图标注）</option>
            <option value="body_only">仅正文与表格（不碰组合图标注）</option>
            <option value="shape_only">仅组合图标注框</option>
          </select>
        </div>

        <!-- Variable selection or creation -->
        <div>
          <div class="mb-1.5 flex items-center gap-3">
            <label class="inline-flex cursor-pointer items-center gap-1.5 font-medium text-slate-700">
              <input v-model="form.createNew" type="radio" :value="true" />
              新建变量
            </label>
            <label
              v-if="variables.length > 0"
              class="inline-flex cursor-pointer items-center gap-1.5 font-medium text-slate-700"
            >
              <input v-model="form.createNew" type="radio" :value="false" />
              绑定已有变量 ({{ variables.length }})
            </label>
          </div>

          <!-- Searchable Existing Variable Picker -->
          <div v-if="!form.createNew" class="space-y-2 rounded-lg border border-slate-200 bg-slate-50/70 p-2.5">
            <div class="relative">
              <Search class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
              <input
                ref="existingVarSearchInputEl"
                v-model="existingVarSearch"
                type="text"
                placeholder="搜索变量名、Key、分组或默认值..."
                class="w-full rounded border border-slate-300 bg-white py-1.5 pr-7 pl-8 text-xs focus:border-blue-500 focus:outline-none"
              />
              <button
                v-if="existingVarSearch"
                type="button"
                class="absolute top-1/2 right-2 -translate-y-1/2 text-slate-400 hover:text-slate-600"
                @click="existingVarSearch = ''"
              >
                <X class="h-3 w-3" />
              </button>
            </div>
            <div class="max-h-44 space-y-1 overflow-y-auto pr-0.5">
              <div
                v-if="filteredVariables.length === 0"
                class="py-4 text-center text-[11px] text-slate-400"
              >
                未找到匹配的变量
              </div>
              <button
                v-for="v in filteredVariables"
                :key="v.id"
                type="button"
                class="flex w-full items-center justify-between gap-2 rounded-md border px-2.5 py-1.5 text-left transition-colors"
                :class="
                  form.existingVariableId === v.id
                    ? 'border-blue-500 bg-blue-50 text-blue-950'
                    : 'border-slate-200/80 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
                "
                @click="form.existingVariableId = v.id"
                @dblclick="
                  form.existingVariableId = v.id;
                  submitBind();
                "
              >
                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-1.5">
                    <span class="shrink-0 rounded bg-slate-100 px-1 py-0.2 text-[10px] text-slate-500">
                      {{ v.category }}
                    </span>
                    <span class="truncate font-medium">{{ v.label }}</span>
                  </div>
                  <div class="mt-0.5 flex items-center gap-2 text-[10px] text-slate-400">
                    <span class="font-mono">{{ v.key }}</span>
                    <span class="truncate">默认: {{ v.defaultValue || '（空）' }}</span>
                  </div>
                </div>
                <Check
                  v-if="form.existingVariableId === v.id"
                  class="h-3.5 w-3.5 shrink-0 text-blue-600"
                />
              </button>
            </div>
          </div>

          <div v-else class="grid grid-cols-2 gap-2.5 rounded-lg border border-slate-200 bg-slate-50/70 p-3">
            <div>
              <label class="mb-1 block text-[11px] text-slate-600">变量显示名 *</label>
              <input
                ref="newLabelInputEl"
                v-model="form.newLabel"
                type="text"
                required
                placeholder="例如：额定电压"
                class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
              />
            </div>
            <div>
              <label class="mb-1 block text-[11px] text-slate-600">变量标识 Key *</label>
              <input
                v-model="form.newKey"
                type="text"
                required
                placeholder="例如：rated_voltage"
                class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 font-mono text-xs focus:border-blue-500 focus:outline-none"
              />
            </div>
            <div>
              <label class="mb-1 block text-[11px] text-slate-600">默认值</label>
              <input
                v-model="form.newDefault"
                type="text"
                class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
              />
            </div>
            <div>
              <label class="mb-1 block text-[11px] text-slate-600">分组</label>
              <input
                v-model="form.newCategory"
                type="text"
                placeholder="机型参数 / 图片标注"
                class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
              />
            </div>
            <div class="col-span-2">
              <label class="mb-1 block text-[11px] text-slate-600">备注说明（可选）</label>
              <input
                v-model="form.newDescription"
                type="text"
                placeholder="如：动力输出轴最大功率 kW(HP)、或标注位置说明"
                class="w-full rounded border border-slate-300 bg-white px-2 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
              />
            </div>
          </div>
        </div>

        <div class="flex items-center justify-between gap-2 pt-2">
          <span class="text-[10px] text-slate-400">快捷键：Enter 确认 · Esc 取消</span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              class="rounded-md border border-slate-200 px-3.5 py-1.5 text-xs text-slate-600 hover:bg-slate-50"
              @click="emit('close')"
            >
              取消
            </button>
            <button
              type="submit"
              class="inline-flex items-center gap-1 rounded-md bg-blue-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
            >
              <Check class="h-3.5 w-3.5" />
              确认绑定
            </button>
          </div>
        </div>
      </form>
    </div>
  </div>
</template>
