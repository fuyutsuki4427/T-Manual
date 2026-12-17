<script setup lang="ts">
import { computed, ref } from 'vue';
import { ChevronDown, ChevronRight, Columns2, FileText, RotateCcw } from 'lucide-vue-next';
import {
  DEFAULT_WORD_PAGE_LAYOUT,
  PAPER_SIZE_OPTIONS,
  formatWordPageLayoutSummary,
  useWordPageLayout,
  validateWordPageLayout,
} from '../utils/wordLayout';

const props = defineProps<{
  twoColumnChapterCount?: number;
  totalChapterCount?: number;
}>();

const { wordPageLayout, resetWordPageLayout } = useWordPageLayout();
const expanded = ref(false);

const summaryText = computed(() => formatWordPageLayoutSummary(wordPageLayout.value));
const validationError = computed(() => validateWordPageLayout(wordPageLayout.value));

const isDefaultLayout = computed(() => {
  const cur = wordPageLayout.value;
  const def = DEFAULT_WORD_PAGE_LAYOUT;
  return (
    cur.paperSize === def.paperSize &&
    cur.orientation === def.orientation &&
    cur.marginTopCm === def.marginTopCm &&
    cur.marginBottomCm === def.marginBottomCm &&
    cur.marginLeftCm === def.marginLeftCm &&
    cur.marginRightCm === def.marginRightCm &&
    cur.gutterCm === def.gutterCm &&
    cur.columnSpacingCm === def.columnSpacingCm &&
    cur.columnLineBetween === def.columnLineBetween &&
    cur.sectionBreakMode === def.sectionBreakMode
  );
});

function onNumberInput(
  key: 'marginTopCm' | 'marginBottomCm' | 'marginLeftCm' | 'marginRightCm' | 'gutterCm' | 'columnSpacingCm',
  event: Event,
  max: number
) {
  const input = event.target as HTMLInputElement;
  const parsed = Number.parseFloat(input.value);
  if (!Number.isFinite(parsed)) {
    input.value = String(wordPageLayout.value[key]);
    return;
  }
  const clamped = Math.round(Math.min(max, Math.max(0, parsed)) * 100) / 100;
  wordPageLayout.value[key] = clamped;
  input.value = String(clamped);
}
</script>

<template>
  <div
    class="rounded-lg border transition-colors"
    :class="validationError ? 'border-rose-300 bg-rose-50/40' : 'border-slate-200 bg-white'"
  >
    <button
      type="button"
      class="flex w-full items-center justify-between gap-2 px-2.5 py-2 text-left hover:bg-slate-50/80"
      @click="expanded = !expanded"
    >
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-800">
          <FileText class="h-3.5 w-3.5 shrink-0 text-blue-600" />
          <span>Word 页面格式预设</span>
          <span
            v-if="(props.twoColumnChapterCount ?? 0) > 0"
            class="inline-flex items-center gap-0.5 rounded bg-indigo-50 px-1.5 py-0 text-[10px] font-medium text-indigo-700 ring-1 ring-indigo-200/80"
          >
            <Columns2 class="h-2.5 w-2.5" />
            {{ props.twoColumnChapterCount }}/{{ props.totalChapterCount ?? props.twoColumnChapterCount }} 章两栏
          </span>
        </div>
        <div class="mt-0.5 truncate text-[10px] text-slate-500" :title="summaryText">
          {{ summaryText }}
        </div>
      </div>
      <ChevronDown v-if="expanded" class="h-3.5 w-3.5 shrink-0 text-slate-400" />
      <ChevronRight v-else class="h-3.5 w-3.5 shrink-0 text-slate-400" />
    </button>

    <div v-if="validationError" class="border-t border-rose-200 bg-rose-50 px-2.5 py-1.5 text-[11px] text-rose-700">
      {{ validationError }}
    </div>

    <div v-if="expanded" class="space-y-2.5 border-t border-slate-100 px-2.5 py-2.5 text-[11px]">
      <!-- Paper Size & Orientation -->
      <div class="grid grid-cols-2 gap-2">
        <label class="space-y-1">
          <span class="block font-medium text-slate-600">纸张规格</span>
          <select
            v-model="wordPageLayout.paperSize"
            class="w-full rounded-md border border-slate-300 bg-white px-2 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
          >
            <option v-for="opt in PAPER_SIZE_OPTIONS" :key="opt.value" :value="opt.value">
              {{ opt.label }}
            </option>
          </select>
        </label>

        <div class="space-y-1">
          <span class="block font-medium text-slate-600">纸张方向</span>
          <div class="grid grid-cols-2 gap-1 rounded-md bg-slate-100 p-0.5">
            <button
              type="button"
              class="rounded py-1 text-[11px] font-medium transition-colors"
              :class="
                wordPageLayout.orientation === 'portrait'
                  ? 'bg-white text-blue-700 shadow-2xs'
                  : 'text-slate-600 hover:text-slate-900'
              "
              @click="wordPageLayout.orientation = 'portrait'"
            >
              纵向
            </button>
            <button
              type="button"
              class="rounded py-1 text-[11px] font-medium transition-colors"
              :class="
                wordPageLayout.orientation === 'landscape'
                  ? 'bg-white text-blue-700 shadow-2xs'
                  : 'text-slate-600 hover:text-slate-900'
              "
              @click="wordPageLayout.orientation = 'landscape'"
            >
              横向
            </button>
          </div>
        </div>
      </div>

      <!-- 4 Margins (cm) -->
      <div class="space-y-1">
        <span class="block font-medium text-slate-600">页边距（厘米 cm）</span>
        <div class="grid grid-cols-4 gap-1.5">
          <label class="space-y-0.5">
            <span class="block text-[10px] text-slate-400">上</span>
            <input
              type="number"
              step="0.1"
              min="0"
              max="10"
              :value="wordPageLayout.marginTopCm"
              class="w-full rounded border border-slate-300 px-1.5 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              @change="onNumberInput('marginTopCm', $event, 10)"
            />
          </label>
          <label class="space-y-0.5">
            <span class="block text-[10px] text-slate-400">下</span>
            <input
              type="number"
              step="0.1"
              min="0"
              max="10"
              :value="wordPageLayout.marginBottomCm"
              class="w-full rounded border border-slate-300 px-1.5 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              @change="onNumberInput('marginBottomCm', $event, 10)"
            />
          </label>
          <label class="space-y-0.5">
            <span class="block text-[10px] text-slate-400">左</span>
            <input
              type="number"
              step="0.1"
              min="0"
              max="10"
              :value="wordPageLayout.marginLeftCm"
              class="w-full rounded border border-slate-300 px-1.5 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              @change="onNumberInput('marginLeftCm', $event, 10)"
            />
          </label>
          <label class="space-y-0.5">
            <span class="block text-[10px] text-slate-400">右</span>
            <input
              type="number"
              step="0.1"
              min="0"
              max="10"
              :value="wordPageLayout.marginRightCm"
              class="w-full rounded border border-slate-300 px-1.5 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
              @change="onNumberInput('marginRightCm', $event, 10)"
            />
          </label>
        </div>
      </div>

      <!-- Column Spacing & Gutter -->
      <div class="grid grid-cols-2 gap-2">
        <label class="space-y-1">
          <span class="block font-medium text-slate-600">两栏栏间距 (cm)</span>
          <input
            type="number"
            step="0.05"
            min="0"
            max="5"
            :value="wordPageLayout.columnSpacingCm"
            class="w-full rounded border border-slate-300 px-2 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
            @change="onNumberInput('columnSpacingCm', $event, 5)"
          />
        </label>
        <label class="space-y-1">
          <span class="block font-medium text-slate-600">装订线 (cm, 靠左)</span>
          <input
            type="number"
            step="0.1"
            min="0"
            max="5"
            :value="wordPageLayout.gutterCm"
            class="w-full rounded border border-slate-300 px-2 py-1 text-xs text-slate-800 focus:border-blue-500 focus:outline-none"
            @change="onNumberInput('gutterCm', $event, 5)"
          />
        </label>
      </div>

      <!-- Section Break Mode -->
      <div class="space-y-1">
        <span class="block font-medium text-slate-600">单栏↔两栏切换时的分节符</span>
        <div class="grid grid-cols-2 gap-1 rounded-md bg-slate-100 p-0.5">
          <button
            type="button"
            class="rounded py-1 text-[11px] font-medium transition-colors"
            :class="
              wordPageLayout.sectionBreakMode === 'continuous'
                ? 'bg-white text-blue-700 shadow-2xs'
                : 'text-slate-600 hover:text-slate-900'
            "
            @click="wordPageLayout.sectionBreakMode = 'continuous'"
          >
            连续分节符
          </button>
          <button
            type="button"
            class="rounded py-1 text-[11px] font-medium transition-colors"
            :class="
              wordPageLayout.sectionBreakMode === 'next_page'
                ? 'bg-white text-blue-700 shadow-2xs'
                : 'text-slate-600 hover:text-slate-900'
            "
            @click="wordPageLayout.sectionBreakMode = 'next_page'"
          >
            下一页分节符
          </button>
        </div>
      </div>

      <!-- Footer: Divider toggle & Reset -->
      <div class="flex items-center justify-between border-t border-slate-100 pt-2">
        <label class="flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600">
          <input
            v-model="wordPageLayout.columnLineBetween"
            type="checkbox"
            class="rounded border-slate-300 text-blue-600"
          />
          <span>两栏分隔线</span>
        </label>

        <button
          type="button"
          class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-800 disabled:opacity-40"
          :disabled="isDefaultLayout"
          title="恢复说明书默认规范（A4 纵向、四边距 2cm、栏距 0.75cm、连续分节）"
          @click="resetWordPageLayout"
        >
          <RotateCcw class="h-3 w-3" />
          恢复规范默认
        </button>
      </div>
    </div>
  </div>
</template>
