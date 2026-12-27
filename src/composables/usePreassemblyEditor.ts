import { computed, nextTick, onScopeDispose, ref, watch, type Ref } from 'vue';
import { chapterRows, chapterTree } from '../utils/chapters.ts';
import { formatError, preassemblyApi } from '../services/tauri.ts';
import type {
  NodeSummary,
  PlatformDto,
  PreassemblyNoteDto,
  PreassemblyWorkspaceState,
  UpsertPreassemblyNoteInput,
} from '../types/api';
import type PreassemblyNoteCards from '../components/preassembly/PreassemblyNoteCards.vue';

export function usePreassemblyEditor(
  id: string,
  nodes: Ref<NodeSummary[]>,
  platforms: Ref<PlatformDto[]>,
  selected: Ref<number | null>,
  preset: Ref<number | null>,
  overrides: Record<string, string>,
  notify: (text: string, kind: 'error' | 'success') => void
) {
  const state = ref<PreassemblyWorkspaceState | null>(null);
  const cards = ref<InstanceType<typeof PreassemblyNoteCards> | null>(null);
  const saving = ref(false);
  const error = ref('');
  const globalNote = computed(() => state.value?.notes.find(n => n.kind === 'global') ?? null);
  const chapterNotes = computed(() => state.value?.notes.filter(
    n => n.kind === 'chapter' && n.nodeId === selected.value
  ) ?? []);
  const wordIds = computed(() => {
    const excluded = new Set(state.value?.nodeTasks.filter(t => !t.included).map(t => t.nodeId));
    return chapterRows(chapterTree(nodes.value, platforms.value))
      .filter(({ node }) => node.hasFragment && !excluded.has(node.id))
      .map(({ node }) => node.id);
  });

  async function load() {
    if (!id) return;
    const workspace = await preassemblyApi.getWorkspaceState(id, { includeNodes: false });
    preset.value = workspace.summary.activePresetId;
    await nextTick();
    Object.assign(overrides, workspace.overrides);
    await nextTick();
    state.value = workspace;
  }

  // Serialize writes from blur, selection changes and export. Keep a failed write for retry.
  const pending: Array<() => Promise<void>> = [];
  let running: Promise<void> | null = null;
  async function drain() {
    saving.value = true;
    error.value = '';
    try {
      while (pending.length) {
        await pending[0]();
        pending.shift();
      }
    } catch (err) {
      error.value = formatError(err);
      notify('保存失败：' + error.value, 'error');
    } finally {
      saving.value = false;
      running = null;
    }
  }

  function enqueue(action: () => Promise<void>) {
    pending.push(action);
    if (!running && !error.value) running = drain();
  }

  function refreshTasks() {
    if (state.value) enqueue(async () => {
      state.value = await preassemblyApi.getWorkspaceState(id, { includeNodes: false, touchOpened: false });
    });
  }

  let overrideTimer: ReturnType<typeof setTimeout> | undefined;
  function saveParameters() {
    clearTimeout(overrideTimer);
    overrideTimer = undefined;
    const activePresetId = preset.value;
    const values = { ...overrides };
    enqueue(async () => {
      const summary = await preassemblyApi.updateMeta(id, {
        activePresetId, updateActivePreset: true, overrides: values,
      });
      state.value!.summary = summary;
      state.value!.overrides = values;
    });
  }

  watch([preset, () => ({ ...overrides })], ([next], [previous]) => {
    if (!state.value) return;
    clearTimeout(overrideTimer);
    if (next !== previous) saveParameters();
    else overrideTimer = setTimeout(saveParameters, 300);
  });
  onScopeDispose(() => clearTimeout(overrideTimer));

  async function flush() {
    // An input can schedule another debounce while the previous write is running.
    while (true) {
      await nextTick();
      cards.value?.flushPendingSaves();
      if (overrideTimer) saveParameters();
      if (!running && !pending.length) return true;
      if (!running) running = drain();
      await running;
      if (error.value) return false;
    }
  }

  function saveNote(input: UpsertPreassemblyNoteInput) {
    enqueue(async () => {
      const workspace = state.value!;
      const noteId = input.kind === 'global' ? globalNote.value?.id : input.id;
      const result = await preassemblyApi.upsertNote(id, { ...input, id: noteId });
      const index = workspace.notes.findIndex(n => n.id === result.note.id);
      if (index < 0) workspace.notes.push(result.note);
      else workspace.notes[index] = result.note;
      workspace.summary = result.summary;
    });
  }

  function editGap({ note, ...changes }: {
    note: PreassemblyNoteDto; body?: string; reply?: string; status?: 'done' | 'pending';
  }) {
    saveNote({ ...note, ...changes });
  }

  function deleteNote(noteId: string) {
    enqueue(async () => {
      const workspace = state.value!;
      workspace.summary = await preassemblyApi.deleteNote(id, noteId);
      workspace.notes = workspace.notes.filter(n => n.id !== noteId);
    });
  }

  function insertChapter({ noteId, title }: { noteId: string; title: string }) {
    enqueue(async () => {
      const result = await preassemblyApi.createNodeFromGapNote(id, noteId, title);
      // The mutation result uses the default language. Preserve the active
      // language's summary for every existing node when inserting a blank one.
      const summaries = new Map(nodes.value.map(node => [node.id, node]));
      nodes.value = result.nodes.map(node => {
        const existing = summaries.get(node.id);
        return existing ? { ...existing, sortOrder: node.sortOrder, updatedAt: node.updatedAt } : node;
      });
      state.value!.notes = result.notes;
      state.value!.nodeTasks = result.nodeTasks;
      state.value!.summary = result.summary;
      selected.value = result.node.id;
    });
  }

  function setTask({ nodeId, included, done }: { nodeId: number; included?: boolean; done?: boolean }) {
    enqueue(async () => {
      const status = done === undefined ? null : done ? 'done' : 'pending';
      const result = await preassemblyApi.setNodeTask(id, nodeId, included, status);
      const workspace = state.value!;
      workspace.nodeTasks = [...workspace.nodeTasks.filter(t => t.nodeId !== nodeId), result.task];
      workspace.summary = result.summary;
    });
  }

  const packaging = ref(false);
  async function exportPackage() {
    if (packaging.value || !state.value) return;
    packaging.value = true;
    try {
      const path = await preassemblyApi.pickPreassemblySavePath(state.value.summary.title);
      if (!path || !(await flush())) return;
      const result = await preassemblyApi.exportWorkspace(id, path);
      if (result.summary) state.value.summary = result.summary;
      notify('预组包已保存至 ' + result.path, 'success');
    } catch (err) {
      notify(formatError(err), 'error');
    } finally {
      packaging.value = false;
    }
  }

  return {
    state, cards, saving, error, packaging, globalNote, chapterNotes, wordIds, load,
    refreshTasks, flush, saveNote, editGap, deleteNote, insertChapter, setTask, exportPackage,
  };
}
