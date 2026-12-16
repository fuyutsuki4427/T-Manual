import { computed, nextTick, onBeforeUnmount, ref, watch, type Ref } from 'vue';
import { formatError, preassemblyApi } from '../services/tauri';
import type {
  NodeSummary,
  PreassemblyNoteDto,
  PreassemblyWorkspaceState,
  UpsertPreassemblyNoteInput,
} from '../types/api';
import type PreassemblyNoteCards from '../components/preassembly/PreassemblyNoteCards.vue';

export function usePreassemblyEditor(
  id: string,
  nodes: Ref<NodeSummary[]>,
  selected: Ref<number | null>,
  preset: Ref<number | null>,
  overrides: Record<string, string>,
  notify: (text: string, kind: 'error' | 'success') => void,
  activeLang?: Ref<string>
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
    const children = new Map<number | null, NodeSummary[]>();
    for (const node of nodes.value) {
      const list = children.get(node.parentId) ?? [];
      list.push(node);
      children.set(node.parentId, list);
    }
    const ids: number[] = [];
    function visit(parent: number | null) {
      for (const node of children.get(parent) ?? []) {
        if (node.hasFragment && !excluded.has(node.id)) ids.push(node.id);
        visit(node.id);
      }
    }
    visit(null);
    return ids;
  });

  async function load() {
    if (!id) return;
    const workspace = await preassemblyApi.getWorkspaceState(id, activeLang?.value ?? null);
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
      state.value = await preassemblyApi.getWorkspaceState(id, activeLang?.value ?? null);
    });
  }

  watch(preset, activePresetId => {
    if (!state.value) return;
    enqueue(async () => {
      state.value!.summary = await preassemblyApi.updateMeta(id, { activePresetId, updateActivePreset: true });
    });
  });

  let overrideTimer: ReturnType<typeof setTimeout> | undefined;
  function saveOverrides() {
    clearTimeout(overrideTimer);
    overrideTimer = undefined;
    const values = { ...overrides };
    enqueue(async () => {
      state.value!.summary = await preassemblyApi.setOverrides(id, values);
    });
  }
  watch(overrides, () => {
    if (!state.value) return;
    clearTimeout(overrideTimer);
    overrideTimer = setTimeout(saveOverrides, 300);
  });
  onBeforeUnmount(() => clearTimeout(overrideTimer));

  async function flush() {
    await nextTick();
    cards.value?.flushPendingSaves();
    if (overrideTimer) saveOverrides();
    if (!running && pending.length) running = drain();
    await running;
    return !pending.length;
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
      nodes.value = result.nodes;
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
