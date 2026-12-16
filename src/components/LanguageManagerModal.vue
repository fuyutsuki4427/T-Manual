<script setup lang="ts">
import { onBeforeUnmount, reactive, ref } from 'vue';
import { Check, Globe, Pencil, Plus, Trash2, X } from 'lucide-vue-next';
import type { LanguageDto, UpsertLanguageInput } from '../types/api';

const props = defineProps<{
  open: boolean;
  languages: LanguageDto[];
  activeLang: string;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'upsert', input: UpsertLanguageInput): void;
  (e: 'delete', code: string): void;
  (e: 'select', code: string): void;
}>();

const newForm = reactive({
  code: '',
  name: '',
  shortLabel: '',
});

const editingCode = ref<string | null>(null);
const editName = ref('');
const editShort = ref('');

const quickPresets = [
  { code: 'de', name: '德文', shortLabel: '德' },
  { code: 'it', name: '意大利文', shortLabel: '意' },
  { code: 'tr', name: '土耳其文', shortLabel: '土' },
  { code: 'ja', name: '日文', shortLabel: '日' },
  { code: 'ko', name: '韩文', shortLabel: '韩' },
  { code: 'pl', name: '波兰文', shortLabel: '波' },
  { code: 'uk', name: '乌克兰文', shortLabel: '乌' },
];

function hasCode(code: string): boolean {
  return props.languages.some((l) => l.code.toLowerCase() === code.toLowerCase());
}

function submitNew() {
  const code = newForm.code.trim().toLowerCase();
  const name = newForm.name.trim();
  const shortLabel = newForm.shortLabel.trim();
  if (!code || !name) return;
  emit('upsert', {
    code,
    name,
    shortLabel: shortLabel || null,
  });
  newForm.code = '';
  newForm.name = '';
  newForm.shortLabel = '';
}

function addQuickPreset(p: { code: string; name: string; shortLabel: string }) {
  emit('upsert', { code: p.code, name: p.name, shortLabel: p.shortLabel });
}

function startEdit(lang: LanguageDto) {
  editingCode.value = lang.code;
  editName.value = lang.name;
  editShort.value = lang.shortLabel;
}

function saveEdit(lang: LanguageDto) {
  const name = editName.value.trim();
  const shortLabel = editShort.value.trim();
  if (!name) return;
  emit('upsert', {
    code: lang.code,
    name,
    shortLabel: shortLabel || null,
    sortOrder: lang.sortOrder,
  });
  editingCode.value = null;
}

function onKeydown(e: KeyboardEvent) {
  if (props.open && e.key === 'Escape') {
    emit('close');
  }
}

window.addEventListener('keydown', onKeydown);
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown));
</script>

<template>
  <Teleport to="body">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4 backdrop-blur-[1px]"
      @mousedown.self="emit('close')"
    >
      <div class="flex max-h-[84vh] w-full max-w-2xl flex-col overflow-hidden rounded-xl border border-slate-200 bg-white shadow-2xl">
        <!-- Header -->
        <div class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
          <div class="flex items-center gap-2.5">
            <div class="flex h-8 w-8 items-center justify-center rounded-lg bg-blue-50 text-blue-600">
              <Globe class="h-4 w-4" />
            </div>
            <div>
              <h3 class="text-sm font-semibold text-slate-900">多语言管理</h3>
              <p class="text-[11px] text-slate-500">
                内置中、英、法、俄、西、葡 6 种语种，支持按出口市场自由新增自定义语种
              </p>
            </div>
          </div>
          <button
            type="button"
            class="rounded-md p-1.5 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <!-- Body -->
        <div class="min-h-0 flex-1 space-y-4 overflow-y-auto p-5">
          <!-- Existing Languages -->
          <div class="space-y-1.5">
            <div class="flex items-center justify-between text-xs font-semibold text-slate-700">
              <span>已启用语种 ({{ languages.length }})</span>
              <span class="text-[11px] font-normal text-slate-400">已有正文的语种受保护，删除前需先清空内容</span>
            </div>
            <div class="divide-y divide-slate-100 rounded-lg border border-slate-200 bg-white">
              <div
                v-for="lang in languages"
                :key="lang.code"
                class="flex items-center justify-between gap-2 px-3 py-2 text-xs"
              >
                <div class="flex min-w-0 flex-1 items-center gap-2">
                  <span
                    class="inline-flex h-6 min-w-7 items-center justify-center rounded px-1.5 text-[11px] font-bold"
                    :class="
                      lang.code === activeLang
                        ? 'bg-blue-600 text-white'
                        : 'bg-slate-100 text-slate-700'
                    "
                  >
                    {{ lang.shortLabel }}
                  </span>

                  <template v-if="editingCode === lang.code">
                    <input
                      v-model="editName"
                      type="text"
                      placeholder="语种名称"
                      class="w-32 rounded border border-blue-400 px-2 py-0.5 text-xs focus:outline-none"
                      @keydown.enter="saveEdit(lang)"
                    />
                    <input
                      v-model="editShort"
                      type="text"
                      maxlength="4"
                      placeholder="简称"
                      class="w-16 rounded border border-blue-400 px-2 py-0.5 text-xs focus:outline-none"
                      @keydown.enter="saveEdit(lang)"
                    />
                    <button
                      type="button"
                      class="inline-flex items-center gap-0.5 rounded bg-blue-600 px-2 py-0.5 text-[11px] font-medium text-white hover:bg-blue-700"
                      @click="saveEdit(lang)"
                    >
                      <Check class="h-3 w-3" />
                      保存
                    </button>
                    <button
                      type="button"
                      class="rounded px-1.5 py-0.5 text-[11px] text-slate-500 hover:bg-slate-100"
                      @click="editingCode = null"
                    >
                      取消
                    </button>
                  </template>

                  <template v-else>
                    <span class="font-medium text-slate-800">{{ lang.name }}</span>
                    <span class="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-[10px] text-slate-500">
                      {{ lang.code }}
                    </span>
                    <span
                      v-if="lang.isDefault"
                      class="rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700"
                    >
                      默认原稿
                    </span>
                    <span class="text-[11px] text-slate-400">
                      {{ lang.fragmentCount }} 章已录入
                    </span>
                  </template>
                </div>

                <div class="flex shrink-0 items-center gap-1">
                  <button
                    v-if="lang.code !== activeLang"
                    type="button"
                    class="rounded border border-slate-200 px-2 py-0.5 text-[11px] text-slate-600 hover:border-blue-300 hover:text-blue-700"
                    @click="emit('select', lang.code)"
                  >
                    切换
                  </button>
                  <button
                    type="button"
                    class="rounded p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700"
                    title="修改名称或简称"
                    @click="startEdit(lang)"
                  >
                    <Pencil class="h-3.5 w-3.5" />
                  </button>
                  <button
                    v-if="!lang.isDefault"
                    type="button"
                    class="rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600 disabled:cursor-not-allowed disabled:opacity-30"
                    :disabled="lang.fragmentCount > 0"
                    :title="
                      lang.fragmentCount > 0
                        ? `该语种仍有 ${lang.fragmentCount} 章内容，无法删除`
                        : '移除此语种'
                    "
                    @click="emit('delete', lang.code)"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            </div>
          </div>

          <!-- Add Custom Language Form -->
          <div class="rounded-lg border border-slate-200 bg-slate-50/70 p-3.5 space-y-2.5">
            <div class="text-xs font-semibold text-slate-700">新增自定义语种</div>
            <div class="grid grid-cols-1 gap-2 sm:grid-cols-12">
              <input
                v-model="newForm.code"
                type="text"
                maxlength="16"
                placeholder="代码 (如 de, ja, zh-tw)"
                class="rounded-md border border-slate-300 bg-white px-2.5 py-1.5 font-mono text-xs focus:border-blue-500 focus:outline-none sm:col-span-4"
                @keydown.enter="submitNew"
              />
              <input
                v-model="newForm.name"
                type="text"
                maxlength="32"
                placeholder="显示名称 (如 德文)"
                class="rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none sm:col-span-4"
                @keydown.enter="submitNew"
              />
              <input
                v-model="newForm.shortLabel"
                type="text"
                maxlength="4"
                placeholder="简称 (如 德)"
                class="rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs focus:border-blue-500 focus:outline-none sm:col-span-2"
                @keydown.enter="submitNew"
              />
              <button
                type="button"
                class="inline-flex items-center justify-center gap-1 rounded-md bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50 sm:col-span-2"
                :disabled="!newForm.code.trim() || !newForm.name.trim()"
                @click="submitNew"
              >
                <Plus class="h-3.5 w-3.5" />
                添加
              </button>
            </div>

            <!-- One-click Quick Add Suggestions -->
            <div class="flex flex-wrap items-center gap-1.5 pt-1">
              <span class="text-[11px] text-slate-500">常用扩展：</span>
              <button
                v-for="p in quickPresets"
                :key="p.code"
                type="button"
                class="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] transition-colors"
                :class="
                  hasCode(p.code)
                    ? 'cursor-default border-emerald-200 bg-emerald-50 text-emerald-700'
                    : 'border-slate-200 bg-white text-slate-600 hover:border-blue-300 hover:text-blue-700'
                "
                :disabled="hasCode(p.code)"
                @click="addQuickPreset(p)"
              >
                <Check v-if="hasCode(p.code)" class="h-3 w-3" />
                <Plus v-else class="h-3 w-3" />
                {{ p.name }} ({{ p.code }})
              </button>
            </div>
          </div>
        </div>

        <!-- Footer -->
        <div class="flex justify-end border-t border-slate-200 bg-slate-50 px-5 py-3">
          <button
            type="button"
            class="rounded-md bg-slate-800 px-4 py-1.5 text-xs font-medium text-white hover:bg-slate-700"
            @click="emit('close')"
          >
            完成
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
