<script setup lang="ts">
import type { LanguageDto } from '../../types/api';

defineProps<{
  languages?: LanguageDto[];
  effectiveLang: string;
  isNonDefaultLang: boolean;
  activeLangName: string;
  fallbackToDefaultLang: boolean;
  missingTargetLangCount: number;
  fallbackNodeCount: number;
}>();

const emit = defineEmits<{
  (e: 'change-lang', lang: string): void;
  (e: 'update:fallbackToDefaultLang', value: boolean): void;
}>();
</script>

<template>
  <div
    v-if="(languages?.length ?? 0) > 0"
    class="space-y-1.5 rounded-lg border border-slate-200 bg-slate-50/70 p-2 text-xs"
  >
    <div class="flex items-center justify-between gap-2">
      <span class="shrink-0 font-medium text-slate-600">组装语种：</span>
      <select
        :value="effectiveLang"
        class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-1 text-xs font-medium text-slate-800 focus:border-blue-500 focus:outline-none"
        @change="emit('change-lang', ($event.target as HTMLSelectElement).value)"
      >
        <option v-for="l in languages" :key="l.code" :value="l.code">
          {{ l.name }} ({{ l.code }}) · {{ l.fragmentCount }} 章
        </option>
      </select>
    </div>
    <label
      v-if="isNonDefaultLang"
      class="flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600 select-none"
    >
      <input
        :checked="fallbackToDefaultLang"
        type="checkbox"
        class="h-3.5 w-3.5 rounded border-slate-300 text-blue-600 focus:ring-blue-500"
        @change="emit('update:fallbackToDefaultLang', ($event.target as HTMLInputElement).checked)"
      />
      <span>缺「{{ activeLangName }}」时自动回退使用中文原稿</span>
    </label>
    <div
      v-if="isNonDefaultLang && missingTargetLangCount > 0"
      class="text-[11px] text-amber-700"
    >
      有 {{ missingTargetLangCount }} 章暂缺「{{ activeLangName }}」
      <template v-if="fallbackToDefaultLang && fallbackNodeCount > 0">
        （已选章节中 {{ fallbackNodeCount }} 章将回退中文）
      </template>
    </div>
  </div>
</template>
