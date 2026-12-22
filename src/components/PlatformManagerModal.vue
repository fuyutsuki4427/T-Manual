<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import {
  AlertTriangle,
  ArrowDown,
  ArrowRightLeft,
  ArrowUp,
  Check,
  Folder,
  FolderKanban,
  FolderOpen,
  Plus,
  Save,
  Sparkles,
  Star,
  Trash2,
  X,
} from 'lucide-vue-next';
import type {
  CreatePlatformInput,
  DeletePlatformInput,
  PlatformColor,
  PlatformDto,
  UpdatePlatformInput,
} from '../types/api';
import {
  getPlatformTheme,
  normalizePlatformColor,
  PLATFORM_COLOR_LIST,
  PLATFORM_THEMES,
} from '../utils/platforms';

const props = defineProps<{
  open: boolean;
  platforms: PlatformDto[];
  initialEditId?: number | null;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
  (e: 'create', input: CreatePlatformInput): void;
  (e: 'update', input: UpdatePlatformInput): void;
  (e: 'reorder', platformIds: number[]): void;
  (e: 'delete', input: DeletePlatformInput): void;
}>();

const mode = ref<'create' | 'edit'>('create');
const selectedId = ref<number | null>(null);
const deletePanelOpen = ref(false);
const deleteStrategy = ref<'migrate' | 'cascade'>('migrate');
const migrateTargetId = ref<number | null>(null);

const form = reactive({
  name: '',
  code: '',
  description: '',
  color: 'blue' as PlatformColor,
  isDefault: false,
});

const selectedPlatform = computed(
  () => props.platforms.find((p) => p.id === selectedId.value) ?? null,
);
const otherPlatforms = computed(() =>
  props.platforms.filter((p) => p.id !== selectedId.value),
);
const totalNodes = computed(() =>
  props.platforms.reduce((sum, p) => sum + p.nodeCount, 0),
);
const previewTheme = computed(() => getPlatformTheme(form.color));

function startCreate() {
  mode.value = 'create';
  selectedId.value = null;
  deletePanelOpen.value = false;
  const nextColor = PLATFORM_COLOR_LIST[props.platforms.length % PLATFORM_COLOR_LIST.length] ?? 'blue';
  form.name = '';
  form.code = '';
  form.description = '';
  form.color = nextColor;
  form.isDefault = false;
}

function selectForEdit(platform: PlatformDto) {
  mode.value = 'edit';
  selectedId.value = platform.id;
  deletePanelOpen.value = false;
  form.name = platform.name;
  form.code = platform.code;
  form.description = platform.description;
  form.color = normalizePlatformColor(platform.color);
  form.isDefault = platform.isDefault;
}

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) {
      deletePanelOpen.value = false;
      return;
    }
    if (props.initialEditId != null) {
      const target = props.platforms.find((p) => p.id === props.initialEditId);
      if (target) {
        selectForEdit(target);
        return;
      }
    }
    if (props.platforms.length > 0) {
      selectForEdit(props.platforms[0]);
    } else {
      startCreate();
    }
  },
  { immediate: true },
);

watch(
  () => props.platforms,
  (list) => {
    if (!props.open) return;
    if (mode.value === 'edit' && selectedId.value !== null) {
      const updated = list.find((p) => p.id === selectedId.value);
      if (updated) {
        form.name = updated.name;
        form.code = updated.code;
        form.description = updated.description;
        form.color = normalizePlatformColor(updated.color);
        form.isDefault = updated.isDefault;
      } else if (list.length > 0) {
        selectForEdit(list[0]);
      } else {
        startCreate();
      }
    }
  },
  { deep: true },
);

function submitForm() {
  const name = form.name.trim();
  if (!name) return;
  if (mode.value === 'create') {
    emit('create', {
      name,
      code: form.code.trim(),
      description: form.description.trim(),
      color: form.color,
      isDefault: form.isDefault,
    });
    startCreate();
  } else if (selectedPlatform.value) {
    emit('update', {
      id: selectedPlatform.value.id,
      name,
      code: form.code.trim(),
      description: form.description.trim(),
      color: form.color,
      isDefault: form.isDefault ? true : undefined,
    });
  }
}

function movePlatform(index: number, delta: -1 | 1) {
  const targetIndex = index + delta;
  if (targetIndex < 0 || targetIndex >= props.platforms.length) return;
  const ids = props.platforms.map((p) => p.id);
  const [moved] = ids.splice(index, 1);
  ids.splice(targetIndex, 0, moved);
  emit('reorder', ids);
}

function openDeletePanel() {
  if (!selectedPlatform.value || props.platforms.length <= 1) return;
  deletePanelOpen.value = true;
  deleteStrategy.value = selectedPlatform.value.nodeCount > 0 ? 'migrate' : 'cascade';
  migrateTargetId.value = otherPlatforms.value[0]?.id ?? null;
}

function confirmDelete() {
  if (!selectedPlatform.value || props.platforms.length <= 1) return;
  if (selectedPlatform.value.nodeCount > 0 && deleteStrategy.value === 'migrate') {
    if (migrateTargetId.value === null) return;
    emit('delete', {
      id: selectedPlatform.value.id,
      migrateToPlatformId: migrateTargetId.value,
      deleteNodes: false,
    });
  } else {
    emit('delete', {
      id: selectedPlatform.value.id,
      migrateToPlatformId: null,
      deleteNodes: true,
    });
  }
  deletePanelOpen.value = false;
}

function onKeydown(e: KeyboardEvent) {
  if (props.open && e.key === 'Escape') emit('close');
}
window.addEventListener('keydown', onKeydown);
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown));
</script>

<template>
  <Teleport to="body">
    <div
      v-if="open"
      class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4 backdrop-blur-[2px]"
      @mousedown.self="emit('close')"
    >
      <div class="flex max-h-[86vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-slate-200/90 bg-white shadow-2xl">
        <!-- Header -->
        <div class="flex items-center justify-between border-b border-slate-200 bg-gradient-to-r from-slate-50 via-blue-50/40 to-white px-5 py-3.5">
          <div class="flex items-center gap-3">
            <div class="flex h-9 w-9 items-center justify-center rounded-xl bg-gradient-to-br from-blue-600 to-indigo-600 text-white shadow-sm shadow-blue-600/25">
              <FolderKanban class="h-4.5 w-4.5" />
            </div>
            <div>
              <div class="flex items-center gap-2">
                <h3 class="text-sm font-bold text-slate-900">平台文件夹管理</h3>
                <span class="rounded-full bg-blue-100/80 px-2 py-0.5 text-[10px] font-semibold text-blue-700">
                  {{ platforms.length }} 个平台 · {{ totalNodes }} 章
                </span>
              </div>
              <p class="text-[11px] text-slate-500">
                以大型文件夹并行管理多条产品线章节模板，支持自由定制配色、代号与顺序
              </p>
            </div>
          </div>
          <button
            type="button"
            class="rounded-lg p-1.5 text-slate-400 transition-colors hover:bg-slate-100 hover:text-slate-700"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <!-- Two-Column Studio -->
        <div class="grid min-h-0 flex-1 grid-cols-1 md:grid-cols-[310px_1fr]">
          <!-- Left: Platform List -->
          <div class="flex min-h-0 flex-col border-b border-slate-200 bg-slate-50/70 md:border-r md:border-b-0">
            <div class="flex items-center justify-between border-b border-slate-200/80 px-3.5 py-2.5">
              <span class="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                并行平台列表
              </span>
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded-lg bg-blue-600 px-2.5 py-1 text-[11px] font-semibold text-white shadow-2xs transition-colors hover:bg-blue-700"
                @click="startCreate"
              >
                <Plus class="h-3.5 w-3.5" />
                新建平台
              </button>
            </div>

            <div class="flex-1 space-y-2 overflow-y-auto p-3">
              <div
                v-for="(platform, idx) in platforms"
                :key="platform.id"
                class="group relative flex cursor-pointer items-center gap-2.5 overflow-hidden rounded-xl border bg-white p-2.5 transition-all"
                :class="
                  mode === 'edit' && selectedId === platform.id
                    ? `${getPlatformTheme(platform.color).cardBorderActive} ring-1 ring-blue-200/70`
                    : 'border-slate-200/80 hover:border-slate-300 hover:shadow-2xs'
                "
                @click="selectForEdit(platform)"
              >
                <span
                  class="absolute inset-y-0 left-0 w-1"
                  :class="getPlatformTheme(platform.color).accentBar"
                />
                <div
                  class="ml-1 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
                  :class="getPlatformTheme(platform.color).iconTile"
                >
                  <FolderOpen
                    v-if="mode === 'edit' && selectedId === platform.id"
                    class="h-4 w-4"
                  />
                  <Folder v-else class="h-4 w-4" />
                </div>

                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-1.5">
                    <span class="truncate text-xs font-bold text-slate-900">{{ platform.name }}</span>
                    <span
                      v-if="platform.code"
                      class="shrink-0 rounded px-1 py-0 text-[9px] font-bold ring-1"
                      :class="getPlatformTheme(platform.color).codeBadge"
                    >
                      {{ platform.code }}
                    </span>
                    <span
                      v-if="platform.isDefault"
                      class="inline-flex shrink-0 items-center gap-0.5 rounded bg-emerald-50 px-1 py-0 text-[9px] font-semibold text-emerald-700 ring-1 ring-emerald-200"
                    >
                      默认
                    </span>
                  </div>
                  <div class="mt-0.5 flex items-center gap-2 text-[10px] text-slate-500">
                    <span>{{ platform.nodeCount }} 章</span>
                    <span class="text-slate-300">·</span>
                    <span>{{ platform.fragmentCount }} 已录入</span>
                  </div>
                </div>

                <!-- Reorder Arrows -->
                <div class="flex shrink-0 flex-col gap-0.5 opacity-60 transition-opacity group-hover:opacity-100">
                  <button
                    type="button"
                    class="rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700 disabled:opacity-25"
                    :disabled="idx === 0"
                    title="上移平台顺序"
                    @click.stop="movePlatform(idx, -1)"
                  >
                    <ArrowUp class="h-3 w-3" />
                  </button>
                  <button
                    type="button"
                    class="rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700 disabled:opacity-25"
                    :disabled="idx === platforms.length - 1"
                    title="下移平台顺序"
                    @click.stop="movePlatform(idx, 1)"
                  >
                    <ArrowDown class="h-3 w-3" />
                  </button>
                </div>
              </div>
            </div>
          </div>

          <!-- Right: Editor / Creator Workbench -->
          <div class="min-h-0 flex-1 overflow-y-auto p-5 space-y-4">
            <!-- Live Preview Card -->
            <div class="space-y-1.5">
              <div class="flex items-center justify-between text-[11px] font-medium text-slate-500">
                <span class="inline-flex items-center gap-1">
                  <Sparkles class="h-3.5 w-3.5 text-blue-500" />
                  侧边栏大型文件夹外观预览
                </span>
                <span>{{ mode === 'create' ? '新建自定义平台' : '编辑平台属性' }}</span>
              </div>
              <div
                class="overflow-hidden rounded-xl border transition-all"
                :class="previewTheme.cardBorderActive"
              >
                <div class="flex items-center justify-between gap-2 px-3 py-2.5" :class="previewTheme.headerBg">
                  <div class="flex min-w-0 items-center gap-2.5">
                    <div class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg" :class="previewTheme.iconTile">
                      <FolderOpen class="h-4 w-4" />
                    </div>
                    <div class="min-w-0">
                      <div class="flex items-center gap-1.5">
                        <span class="truncate text-xs font-bold text-slate-900">
                          {{ form.name.trim() || '未命名平台（如：TE系列平台）' }}
                        </span>
                        <span
                          v-if="form.code.trim()"
                          class="shrink-0 rounded px-1.5 py-0.2 text-[10px] font-bold ring-1"
                          :class="previewTheme.codeBadge"
                        >
                          {{ form.code.trim() }}
                        </span>
                        <span
                          v-if="form.isDefault"
                          class="shrink-0 rounded bg-emerald-50 px-1.5 py-0.2 text-[9px] font-semibold text-emerald-700 ring-1 ring-emerald-200"
                        >
                          默认
                        </span>
                      </div>
                      <p v-if="form.description.trim()" class="truncate text-[10px] text-slate-500">
                        {{ form.description.trim() }}
                      </p>
                    </div>
                  </div>
                  <span class="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold ring-1" :class="previewTheme.countBadge">
                    {{ mode === 'edit' && selectedPlatform ? `${selectedPlatform.nodeCount} 章` : '0 章' }}
                  </span>
                </div>
              </div>
            </div>

            <!-- Form -->
            <form class="space-y-3.5" @submit.prevent="submitForm">
              <div class="grid grid-cols-1 gap-3 sm:grid-cols-[1fr_140px]">
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">
                    平台名称 <span class="text-rose-500">*</span>
                  </label>
                  <input
                    v-model="form.name"
                    type="text"
                    required
                    maxlength="64"
                    placeholder="如：TE系列平台、TB平台、通用基础平台"
                    class="w-full rounded-lg border border-slate-200 px-3 py-2 text-xs text-slate-900 focus:border-blue-500 focus:outline-none focus:ring-2 focus:ring-blue-100"
                  />
                </div>
                <div>
                  <label class="mb-1 block text-xs font-semibold text-slate-700">
                    简称 / 代号
                  </label>
                  <input
                    v-model="form.code"
                    type="text"
                    maxlength="16"
                    placeholder="如：TE / TB / STD"
                    class="w-full rounded-lg border border-slate-200 px-3 py-2 text-xs text-slate-900 focus:border-blue-500 focus:outline-none focus:ring-2 focus:ring-blue-100"
                  />
                </div>
              </div>

              <div>
                <label class="mb-1 block text-xs font-semibold text-slate-700">平台说明（可选）</label>
                <input
                  v-model="form.description"
                  type="text"
                  maxlength="160"
                  placeholder="如：70-100 马力段出口机型通用说明书章节库"
                  class="w-full rounded-lg border border-slate-200 px-3 py-2 text-xs text-slate-900 focus:border-blue-500 focus:outline-none focus:ring-2 focus:ring-blue-100"
                />
              </div>

              <!-- Theme Color Picker -->
              <div>
                <label class="mb-1.5 block text-xs font-semibold text-slate-700">文件夹主题色</label>
                <div class="grid grid-cols-4 gap-2 sm:grid-cols-8">
                  <button
                    v-for="colorKey in PLATFORM_COLOR_LIST"
                    :key="colorKey"
                    type="button"
                    class="flex flex-col items-center gap-1 rounded-lg border px-1.5 py-2 transition-all"
                    :class="
                      form.color === colorKey
                        ? 'border-slate-900 bg-slate-50 shadow-2xs'
                        : 'border-slate-200 bg-white hover:border-slate-300'
                    "
                    @click="form.color = colorKey"
                  >
                    <span
                      class="flex h-5 w-5 items-center justify-center rounded-full ring-2 ring-offset-1"
                      :class="PLATFORM_THEMES[colorKey].swatch"
                    >
                      <Check v-if="form.color === colorKey" class="h-3 w-3 text-white" />
                    </span>
                    <span class="text-[10px] font-medium text-slate-600">
                      {{ PLATFORM_THEMES[colorKey].label }}
                    </span>
                  </button>
                </div>
              </div>

              <!-- Default Platform Switch -->
              <label
                class="flex items-center justify-between gap-3 rounded-xl border border-slate-200 bg-slate-50/70 px-3.5 py-2.5 text-xs"
                :class="mode === 'edit' && selectedPlatform?.isDefault ? 'opacity-75' : 'cursor-pointer hover:bg-slate-100/70'"
              >
                <div class="flex items-center gap-2">
                  <Star class="h-4 w-4 text-amber-500" />
                  <div>
                    <div class="font-semibold text-slate-800">设为默认平台</div>
                    <div class="text-[10px] text-slate-500">
                      新建章节、目录导入或未指定平台时的默认归属文件夹
                    </div>
                  </div>
                </div>
                <input
                  v-model="form.isDefault"
                  type="checkbox"
                  :disabled="mode === 'edit' && selectedPlatform?.isDefault"
                  class="h-4 w-4 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
                />
              </label>

              <!-- Form Submit Bar -->
              <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
                <div>
                  <button
                    v-if="mode === 'edit' && selectedPlatform && platforms.length > 1"
                    type="button"
                    class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50/70 px-3 py-1.5 text-xs font-medium text-rose-700 transition-colors hover:bg-rose-100"
                    @click="openDeletePanel"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                    删除此平台
                  </button>
                  <span
                    v-else-if="mode === 'edit' && platforms.length <= 1"
                    class="text-[11px] text-slate-400"
                  >
                    至少保留 1 个平台文件夹
                  </span>
                </div>

                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    class="rounded-lg border border-slate-200 px-3.5 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-50"
                    @click="emit('close')"
                  >
                    关闭
                  </button>
                  <button
                    type="submit"
                    :disabled="!form.name.trim()"
                    class="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-1.5 text-xs font-semibold text-white shadow-xs transition-colors hover:bg-blue-700 disabled:opacity-40"
                  >
                    <Plus v-if="mode === 'create'" class="h-3.5 w-3.5" />
                    <Save v-else class="h-3.5 w-3.5" />
                    {{ mode === 'create' ? '创建平台' : '保存修改' }}
                  </button>
                </div>
              </div>
            </form>

            <!-- Safe Delete Panel -->
            <div
              v-if="deletePanelOpen && selectedPlatform"
              class="rounded-xl border border-rose-200 bg-rose-50/60 p-4 space-y-3"
            >
              <div class="flex items-start gap-2.5">
                <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" />
                <div class="text-xs">
                  <div class="font-bold text-rose-900">
                    确认删除平台「{{ selectedPlatform.name }}」？
                  </div>
                  <p class="mt-0.5 text-[11px] text-rose-700">
                    <template v-if="selectedPlatform.nodeCount > 0">
                      该平台下当前共有 <strong>{{ selectedPlatform.nodeCount }}</strong> 个章节（含 {{ selectedPlatform.fragmentCount }} 个已录入片段）。请选择如何处理这些章节：
                    </template>
                    <template v-else>
                      该平台下暂无章节，可以直接安全删除。
                    </template>
                  </p>
                </div>
              </div>

              <div v-if="selectedPlatform.nodeCount > 0" class="space-y-2">
                <label class="flex cursor-pointer items-start gap-2 rounded-lg border bg-white p-2.5 text-xs"
                  :class="deleteStrategy === 'migrate' ? 'border-blue-400 ring-1 ring-blue-200' : 'border-slate-200'"
                >
                  <input v-model="deleteStrategy" type="radio" value="migrate" class="mt-0.5 text-blue-600" />
                  <div class="min-w-0 flex-1 space-y-1.5">
                    <div class="flex items-center gap-1.5 font-semibold text-slate-900">
                      <ArrowRightLeft class="h-3.5 w-3.5 text-blue-600" />
                      先将所有章节迁移到其他平台，再删除（推荐）
                    </div>
                    <select
                      v-model="migrateTargetId"
                      :disabled="deleteStrategy !== 'migrate'"
                      class="w-full rounded-md border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-800 focus:border-blue-500 focus:bg-white focus:outline-none"
                    >
                      <option v-for="p in otherPlatforms" :key="p.id" :value="p.id">
                        迁移到：{{ p.name }}{{ p.code ? ` (${p.code})` : '' }}（现有 {{ p.nodeCount }} 章）
                      </option>
                    </select>
                  </div>
                </label>

                <label class="flex cursor-pointer items-start gap-2 rounded-lg border bg-white p-2.5 text-xs"
                  :class="deleteStrategy === 'cascade' ? 'border-rose-400 ring-1 ring-rose-200' : 'border-slate-200'"
                >
                  <input v-model="deleteStrategy" type="radio" value="cascade" class="mt-0.5 text-rose-600" />
                  <div class="min-w-0 flex-1">
                    <div class="font-semibold text-rose-700">
                      连同该平台内的 {{ selectedPlatform.nodeCount }} 个章节一并永久删除
                    </div>
                    <div class="text-[10px] text-slate-500">
                      将同步清除关联的说明书片段与变量绑定，此操作不可撤销
                    </div>
                  </div>
                </label>
              </div>

              <div class="flex justify-end gap-2">
                <button
                  type="button"
                  class="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-50"
                  @click="deletePanelOpen = false"
                >
                  取消
                </button>
                <button
                  type="button"
                  class="rounded-lg bg-rose-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-rose-700"
                  @click="confirmDelete"
                >
                  {{
                    selectedPlatform.nodeCount > 0 && deleteStrategy === 'migrate'
                      ? '迁移章节并删除平台'
                      : '确认永久删除'
                  }}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
