import { nextTick, onScopeDispose, ref } from 'vue';
import { preassemblyApi } from '../services/tauri.ts';
import type { PmPreassemblyDraft } from '../types/api';

// A PM draft is a complete snapshot. A newer edit can supersede queued edits,
// but must never overtake an earlier file write.
export function usePmDraftWriter(
  snapshot: () => Omit<PmPreassemblyDraft, 'updatedAt'>,
  onError: (error: unknown) => void
) {
  const savedAt = ref<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let dirty = false;
  let writing: Promise<boolean> | null = null;

  function schedule() {
    dirty = true;
    clearTimeout(timer);
    timer = setTimeout(() => void flush(), 400);
  }

  async function save() {
    clearTimeout(timer);
    dirty = false;
    try {
      const result = await preassemblyApi.savePmDraft({ ...snapshot(), updatedAt: new Date().toISOString() });
      savedAt.value = result.updatedAt;
      return true;
    } catch (error) {
      dirty = true;
      onError(error);
      return false;
    }
  }

  async function flush() {
    await nextTick();
    while (dirty || writing) {
      writing ??= save().finally(() => { writing = null; });
      if (!(await writing)) return false;
      await nextTick();
    }
    return true;
  }

  onScopeDispose(() => clearTimeout(timer));
  return { savedAt, schedule, flush };
}
