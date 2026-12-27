<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import {
  Copy,
  Plus,
  Save,
  Trash2,
  X,
} from 'lucide-vue-next';
import type { PresetDto, UpsertVariableInput, VariableDefDto } from '../types/api';

const props = defineProps<{
  open: boolean;
  presets: PresetDto[];
  variables: VariableDefDto[];
  activePresetId: number | null;
  confirmDiscard: (options: { title: string; message: string; confirmText: string }) => Promise<boolean>;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'create-preset', name: string, description: string, cloneFromId: number | null): void;
  (e: 'update-preset', id: number, name: string, description: string): void;
  (e: 'save-preset-values', presetId: number, values: Record<string, string>, done: (success: boolean) => void): void;
  (e: 'delete-preset', id: number): void;
  (e: 'upsert-variable', input: UpsertVariableInput): void;
  (e: 'delete-variable', id: number): void;
}>();

const tab = ref<'presets' | 'variables'>('presets');
const editingPresetId = ref<number | null>(null);
const draftValues = ref<Record<string, string>>({});
const saving = ref(false);

// New preset form
const newPresetName = ref('');
const newPresetDesc = ref('');
const cloneFromId = ref<number | null>(null);

// New variable form
const varForm = reactive({
  id: null as number | null,
  key: '',
  label: '',
  defaultValue: '',
  category: '机型参数',
  description: '',
});

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) {
      resetVarForm();
    }
  }
);

const currentPreset = computed(
  () => props.presets.find(p => p.id === editingPresetId.value) ?? null
);

watch([() => props.open, () => props.presets], ([open], old) => {
  if (!open) return;
  if (!old?.[0] || !currentPreset.value) {
    editingPresetId.value = props.presets.find(p => p.id === props.activePresetId)?.id
      ?? props.presets[0]?.id ?? null;
    draftValues.value = {};
  }
}, { immediate: true });

function fieldValue(variable: VariableDefDto) {
  return draftValues.value[variable.id] ?? currentPreset.value?.values[variable.id] ?? variable.defaultValue;
}

function updateField(variable: VariableDefDto, event: Event) {
  const value = (event.target as HTMLInputElement).value;
  const saved = currentPreset.value?.values[variable.id] ?? variable.defaultValue;
  if (value === saved) delete draftValues.value[variable.id];
  else draftValues.value[variable.id] = value;
}

const changedCount = computed(() => Object.keys(draftValues.value).length);

async function canClose() {
  if (saving.value) return false;
  if (!changedCount.value) return true;
  const discard = await props.confirmDiscard({
    title: '机型参数尚未保存',
    message: `「${currentPreset.value?.name}」有 ${changedCount.value} 个参数已修改。要放弃这些修改吗？`,
    confirmText: '放弃修改',
  });
  if (discard) draftValues.value = {};
  return discard;
}
defineExpose({ canClose });

async function close() {
  if (await canClose()) emit('close');
}

async function selectPreset(id: number) {
  if (id !== editingPresetId.value && await canClose()) editingPresetId.value = id;
}

async function submitNewPreset() {
  const name = newPresetName.value.trim();
  if (!name || !(await canClose())) return;
  emit('create-preset', name, newPresetDesc.value.trim(), cloneFromId.value);
  newPresetName.value = '';
  newPresetDesc.value = '';
  cloneFromId.value = null;
}

function saveValues() {
  if (editingPresetId.value === null || saving.value || !changedCount.value) return;
  saving.value = true;
  emit('save-preset-values', editingPresetId.value, { ...draftValues.value }, success => {
    if (success) draftValues.value = {};
    saving.value = false;
  });
}

function startEditVar(v: VariableDefDto) {
  varForm.id = v.id;
  varForm.key = v.key;
  varForm.label = v.label;
  varForm.defaultValue = v.defaultValue;
  varForm.category = v.category;
  varForm.description = v.description;
}

function resetVarForm() {
  varForm.id = null;
  varForm.key = '';
  varForm.label = '';
  varForm.defaultValue = '';
  varForm.category = '机型参数';
  varForm.description = '';
}

function submitVar() {
  if (!varForm.key.trim() || !varForm.label.trim()) return;
  emit('upsert-variable', {
    id: varForm.id,
    key: varForm.key.trim(),
    label: varForm.label.trim(),
    defaultValue: varForm.defaultValue,
    category: varForm.category.trim() || '通用',
    description: varForm.description.trim(),
  });
  resetVarForm();
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4"
    @click.self="close"
  >
    <div class="flex h-[82vh] w-full max-w-4xl flex-col rounded-2xl bg-white shadow-2xl ring-1 ring-slate-200 overflow-hidden">
      <!-- Header -->
      <div class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
        <div class="flex items-center gap-4">
          <h3 class="text-base font-semibold text-slate-900">机型方案与变量词典</h3>
          <div class="flex rounded-lg bg-slate-100 p-0.5 text-xs">
            <button
              type="button"
              class="rounded-md px-3 py-1 font-medium transition-colors"
              :class="tab === 'presets' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600'"
              @click="tab = 'presets'"
            >
              机型方案 ({{ presets.length }})
            </button>
            <button
              type="button"
              class="rounded-md px-3 py-1 font-medium transition-colors"
              :class="tab === 'variables' ? 'bg-white text-blue-700 shadow-xs' : 'text-slate-600'"
              @click="tab = 'variables'"
            >
              全局变量词典 ({{ variables.length }})
            </button>
          </div>
        </div>
        <button type="button" class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-600" @click="close">
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Tab 1: Model Presets -->
      <div v-if="tab === 'presets'" class="flex min-h-0 flex-1">
        <!-- Preset list sidebar -->
        <div class="flex w-64 shrink-0 flex-col border-r border-slate-200 bg-slate-50/70">
          <div class="flex-1 overflow-y-auto p-3 space-y-1.5">
            <div
              v-for="p in presets"
              :key="p.id"
              class="group flex items-center justify-between rounded-lg border px-3 py-2 text-xs cursor-pointer transition-colors"
              :class="
                editingPresetId === p.id
                  ? 'border-blue-400 bg-blue-50 text-blue-900 font-medium'
                  : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'
              "
              @click="selectPreset(p.id)"
            >
              <div class="min-w-0 flex-1">
                <div class="truncate">{{ p.name }}</div>
                <div v-if="p.description" class="truncate text-[10px] font-normal text-slate-400">
                  {{ p.description }}
                </div>
              </div>
              <button
                type="button"
                class="hidden rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600 group-hover:block"
                title="删除此机型方案"
                @click.stop="emit('delete-preset', p.id)"
              >
                <Trash2 class="h-3.5 w-3.5" />
              </button>
            </div>
            <div v-if="presets.length === 0" class="py-10 text-center text-xs text-slate-400">
              尚未创建机型方案，在下方新建一个吧
            </div>
          </div>

          <!-- New preset form -->
          <form class="border-t border-slate-200 bg-white p-3 space-y-2 text-xs" @submit.prevent="submitNewPreset">
            <div class="font-medium text-slate-700">新建机型方案</div>
            <input
              v-model="newPresetName"
              type="text"
              required
              placeholder="机型名，如：A200-出口版"
              class="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
            />
            <input
              v-model="newPresetDesc"
              type="text"
              placeholder="备注（可选）"
              class="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none"
            />
            <select
              v-if="presets.length > 0"
              v-model="cloneFromId"
              class="w-full rounded border border-slate-300 px-2 py-1.5 text-xs text-slate-600"
            >
              <option :value="null">基于变量默认值新建</option>
              <option v-for="p in presets" :key="p.id" :value="p.id">
                复制已有方案：{{ p.name }}
              </option>
            </select>
            <button
              type="submit"
              class="w-full inline-flex items-center justify-center gap-1 rounded-md bg-blue-600 px-3 py-1.5 font-medium text-white hover:bg-blue-700"
            >
              <Copy v-if="cloneFromId !== null" class="h-3.5 w-3.5" />
              <Plus v-else class="h-3.5 w-3.5" />
              {{ cloneFromId !== null ? '克隆并创建机型' : '创建机型方案' }}
            </button>
          </form>
        </div>

        <!-- Preset values editor -->
        <div class="flex min-w-0 flex-1 flex-col">
          <div v-if="!currentPreset" class="flex flex-1 items-center justify-center text-xs text-slate-400">
            请在左侧选择或新建一个机型方案
          </div>
          <template v-else>
            <div class="flex items-center justify-between border-b border-slate-100 px-5 py-3">
              <div>
                <div class="text-sm font-semibold text-slate-900">{{ currentPreset.name }}</div>
                <div class="text-xs text-slate-400">{{ currentPreset.description || '编辑此机型对应的全部变量参数值' }}</div>
              </div>
              <button
                type="button"
                class="inline-flex items-center gap-1.5 rounded-md bg-blue-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
                :disabled="saving || !changedCount"
                @click="saveValues"
              >
                <Save class="h-3.5 w-3.5" />
                {{ saving ? '正在保存…' : changedCount ? `保存 ${changedCount} 项修改` : '机型参数已同步' }}
              </button>
            </div>
            <div class="flex-1 overflow-y-auto p-4">
              <div v-if="variables.length === 0" class="py-12 text-center text-xs text-slate-400">
                还没有定义变量。先在片段中划词设为变量，或切换到「全局变量词典」页签手动新增。
              </div>
              <table v-else class="w-full text-left text-xs">
                <thead>
                  <tr class="border-b border-slate-200 text-slate-500">
                    <th class="pb-2 pr-3 font-medium">分组</th>
                    <th class="pb-2 pr-3 font-medium">变量名 (Key)</th>
                    <th class="pb-2 pr-3 font-medium">默认值</th>
                    <th class="pb-2 font-medium">当前机型值（仅保存修改项）</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-100">
                  <tr v-for="v in variables" :key="v.id">
                    <td class="py-2 pr-3 text-slate-400">{{ v.category }}</td>
                    <td class="py-2 pr-3">
                      <div class="font-medium text-slate-800">{{ v.label }}</div>
                      <div v-if="v.description" class="text-[11px] text-slate-500">{{ v.description }}</div>
                      <div class="font-mono text-[10px] text-slate-400">{{ v.key }}</div>
                    </td>
                    <td class="py-2 pr-3 font-mono text-slate-500">{{ v.defaultValue }}</td>
                    <td class="py-2">
                      <input
                        :value="fieldValue(v)"
                        :disabled="saving"
                        @input="updateField(v, $event)"
                        type="text"
                        class="w-full rounded border border-slate-300 px-2.5 py-1 text-xs focus:border-blue-500 focus:outline-none"
                      />
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </template>
        </div>
      </div>

      <!-- Tab 2: Global Variable Dictionary -->
      <div v-else class="flex min-h-0 flex-1 flex-col p-5 space-y-4">
        <form
          class="grid grid-cols-12 gap-2.5 rounded-xl border border-slate-200 bg-slate-50 p-3.5 text-xs"
          @submit.prevent="submitVar"
        >
          <div class="col-span-3">
            <label class="mb-1 block text-[11px] text-slate-600">变量显示名 *</label>
            <input
              v-model="varForm.label"
              type="text"
              required
              placeholder="如：额定功率"
              class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5"
            />
          </div>
          <div class="col-span-3">
            <label class="mb-1 block text-[11px] text-slate-600">唯一 Key *</label>
            <input
              v-model="varForm.key"
              type="text"
              required
              placeholder="如：rated_power"
              class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 font-mono"
            />
          </div>
          <div class="col-span-2">
            <label class="mb-1 block text-[11px] text-slate-600">默认值</label>
            <input
              v-model="varForm.defaultValue"
              type="text"
              placeholder="如：3.5kW"
              class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5"
            />
          </div>
          <div class="col-span-2">
            <label class="mb-1 block text-[11px] text-slate-600">分组</label>
            <input
              v-model="varForm.category"
              type="text"
              placeholder="机型参数"
              class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5"
            />
          </div>
          <div class="col-span-10">
            <label class="mb-1 block text-[11px] text-slate-600">备注说明（可选）</label>
            <input
              v-model="varForm.description"
              type="text"
              placeholder="如：动力输出轴最大功率 kW(HP)、参数用途或标注位置说明"
              class="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5"
            />
          </div>
          <div class="col-span-2 flex items-end gap-1">
            <button
              type="submit"
              class="flex-1 rounded-md bg-blue-600 py-1.5 font-medium text-white hover:bg-blue-700"
            >
              {{ varForm.id ? '更新' : '添加' }}
            </button>
            <button
              v-if="varForm.id"
              type="button"
              class="rounded-md border border-slate-300 bg-white px-2 py-1.5 text-slate-600"
              @click="resetVarForm"
            >
              取消
            </button>
          </div>
        </form>

        <div class="flex-1 overflow-y-auto rounded-xl border border-slate-200">
          <table class="w-full text-left text-xs">
            <thead class="sticky top-0 bg-slate-50 border-b border-slate-200 text-slate-500">
              <tr>
                <th class="px-3 py-2 font-medium">分组</th>
                <th class="px-3 py-2 font-medium">名称</th>
                <th class="px-3 py-2 font-medium">Key</th>
                <th class="px-3 py-2 font-medium">默认值</th>
                <th class="px-3 py-2 font-medium">已关联规则数</th>
                <th class="px-3 py-2 text-right font-medium">操作</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-100">
              <tr
                v-for="v in variables"
                :key="v.id"
                :class="varForm.id === v.id ? 'bg-blue-50/70' : 'hover:bg-slate-50/70'"
              >
                <td class="px-3 py-2 text-slate-500">{{ v.category }}</td>
                <td class="px-3 py-2">
                  <div class="font-medium text-slate-800">{{ v.label }}</div>
                  <div v-if="v.description" class="text-[11px] text-slate-500">{{ v.description }}</div>
                </td>
                <td class="px-3 py-2 font-mono text-slate-500">{{ v.key }}</td>
                <td class="px-3 py-2 font-mono text-slate-700">{{ v.defaultValue }}</td>
                <td class="px-3 py-2 text-slate-500">{{ v.bindingCount }}</td>
                <td class="px-3 py-2 text-right space-x-2">
                  <button
                    type="button"
                    class="text-blue-600 hover:underline"
                    @click="startEditVar(v)"
                  >
                    编辑
                  </button>
                  <button
                    type="button"
                    class="text-rose-600 hover:underline"
                    @click="emit('delete-variable', v.id)"
                  >
                    删除
                  </button>
                </td>
              </tr>
              <tr v-if="variables.length === 0">
                <td colspan="6" class="py-12 text-center text-slate-400">暂无变量定义</td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </div>
  </div>
</template>
