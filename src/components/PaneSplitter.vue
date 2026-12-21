<script setup lang="ts">
const props = withDefaults(
  defineProps<{
    side: 'left' | 'right';
    resizingSide: 'left' | 'right' | null;
    label: string;
    title?: string;
  }>(),
  {
    title: '左右拖拽调整宽度，双击恢复默认',
  }
);

const emit = defineEmits<{
  (e: 'pointerdown', event: PointerEvent): void;
  (e: 'reset'): void;
  (e: 'keydown', event: KeyboardEvent): void;
}>();
</script>

<template>
  <div
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    :aria-label="props.label"
    :title="props.title"
    class="group relative z-20 flex w-1.5 shrink-0 cursor-col-resize items-center justify-center bg-slate-100/70 transition-colors hover:bg-blue-50 focus:bg-blue-50 focus:outline-none"
    :class="props.resizingSide === props.side ? 'bg-blue-100/90' : ''"
    @pointerdown="emit('pointerdown', $event)"
    @dblclick="emit('reset')"
    @keydown="emit('keydown', $event)"
  >
    <span
      class="pointer-events-none h-full w-px transition-colors"
      :class="
        props.resizingSide === props.side
          ? 'w-[2px] bg-blue-500'
          : 'bg-slate-200 group-hover:w-[2px] group-hover:bg-blue-400'
      "
    />
    <span
      class="pointer-events-none absolute top-1/2 h-9 w-1 -translate-y-1/2 rounded-full transition-all"
      :class="
        props.resizingSide === props.side
          ? 'scale-y-110 bg-blue-600 opacity-100'
          : 'bg-slate-400/75 opacity-45 group-hover:bg-blue-500 group-hover:opacity-100'
      "
    />
  </div>
</template>
