<script setup lang="ts">
import { BookOpen, CheckCircle2, XCircle } from 'lucide-vue-next';

export interface ToastItem {
  id: number;
  kind: 'success' | 'error' | 'info';
  text: string;
}

defineProps<{
  toasts: ToastItem[];
}>();
</script>

<template>
  <div class="pointer-events-none fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-md">
    <div
      v-for="t in toasts"
      :key="t.id"
      class="pointer-events-auto flex items-center gap-2 rounded-lg px-3.5 py-2.5 text-xs font-medium shadow-lg ring-1"
      :class="
        t.kind === 'success'
          ? 'bg-emerald-600 text-white ring-emerald-700'
          : t.kind === 'error'
            ? 'bg-rose-600 text-white ring-rose-700'
            : 'bg-slate-800 text-white ring-slate-700'
      "
    >
      <CheckCircle2 v-if="t.kind === 'success'" class="h-4 w-4 shrink-0" />
      <XCircle v-else-if="t.kind === 'error'" class="h-4 w-4 shrink-0" />
      <BookOpen v-else class="h-4 w-4 shrink-0" />
      <span class="leading-snug">{{ t.text }}</span>
    </div>
  </div>
</template>
