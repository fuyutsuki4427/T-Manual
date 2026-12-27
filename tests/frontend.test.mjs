import test from 'node:test';
import assert from 'node:assert/strict';
import { setImmediate as tick } from 'node:timers/promises';
import { effectScope, reactive, ref } from 'vue';
import { chapterRows, chaptersByTag, chapterTree, fragmentLanguage } from '../src/utils/chapters.ts';
import { suggestBinding } from '../src/utils/binding.ts';
import { matchChapters, workspaceTargetKey } from '../src/utils/capture.ts';
import { useChapterCache } from '../src/composables/useChapterCache.ts';
import { useCopyQueue } from '../src/composables/useCopyQueue.ts';
import { useSelectedFragment } from '../src/composables/useSelectedFragment.ts';
import { usePmDraftWriter } from '../src/composables/usePmDraftWriter.ts';
import { usePreassemblyEditor } from '../src/composables/usePreassemblyEditor.ts';
import { createWorkspaceApi, preassemblyApi } from '../src/services/tauri.ts';

function chapter(id, platformId = 1, parentId = null, sortOrder = 0) {
  return { id, parentId, sortOrder, platformId, title: 'Chapter ' + id,
    hasFragment: true, availableLangs: ['en', 'zh'] };
}

function deferred() {
  let resolve, reject;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

test('platform order and sibling indices agree with move and export semantics', () => {
  const nodes = [chapter(3, 1), chapter(5, 2, 4), chapter(4, 2), chapter(1, 1, null, 1)];
  const rows = chapterRows(chapterTree(nodes, [{ id: 2 }, { id: 1 }]));
  assert.deepEqual(rows.map(r => [r.node.id, r.depth, r.siblingIndex, r.siblingCount]),
    [[4, 0, 0, 1], [5, 1, 0, 1], [3, 0, 0, 2], [1, 0, 1, 2]]);
  assert.equal('children' in nodes[0], false);
  const large = Array.from({ length: 10000 }, (_, i) => chapter(i + 1, 1, i || null));
  assert.equal(chapterRows(chapterTree(large)).at(-1).depth, 9999);
});

test('tag selection respects platform scope, manual alternatives and inherited tags', () => {
  const nodes = [
    { ...chapter(1), tags: ['A'] },
    { ...chapter(2, 1, 1), kind: 'parallel', tags: [], hasFragment: false },
    { ...chapter(3, 1, 2), tags: ['B'] },
    { ...chapter(4, 1, 1), kind: 'parallel', tags: [] },
    { ...chapter(5, 2), tags: ['A'] },
  ];
  const scoped = chapterTree(nodes).filter(n => n.platformId === 1);
  const add = (tag, checked = [], multi = [], pm = false) =>
    chaptersByTag(scoped, tag, new Set(checked), new Set(multi), pm);
  assert.deepEqual(add('A'), { ids: [1], skippedGroups: 1 });
  assert.deepEqual(add('A', [3]), { ids: [1], skippedGroups: 1 });
  assert.deepEqual(add('B'), { ids: [3], skippedGroups: 0 });
  assert.deepEqual(add('B', [4]), { ids: [], skippedGroups: 1 });
  assert.deepEqual(add('A', [], [1], true), { ids: [1, 2, 3, 4], skippedGroups: 0 });
});

test('a repeated engineering value cannot preselect a variable by list order', () => {
  const vars = [
    { id: 1, label: '宽度', defaultValue: '540' },
    { id: 2, label: '输出转速', defaultValue: '540' },
  ];
  const sel = { sourceText: '540', inferredHeader: '', segmentKind: 'table_cell' };
  assert.deepEqual(suggestBinding(vars, sel), { mode: 'exact_occurrence', variableId: null });
  assert.equal(suggestBinding(vars.slice(0, 1), sel).variableId, null);
  assert.equal(suggestBinding(vars, { ...sel, sourceText: '540 rpm' }).mode, 'exact_occurrence');
  sel.inferredHeader = '输出转速';
  assert.equal(suggestBinding(vars, sel).variableId, 2);
  assert.equal(suggestBinding(vars.slice(0, 1), sel).variableId, null);
  assert.equal(suggestBinding([...vars, { ...vars[1], id: 3 }], sel).variableId, null);
  assert.equal(suggestBinding(vars, { ...sel, sourceText: '输出转速', inferredHeader: '' }).variableId, 2);
});

test('automatic binding skips duplicate chapter numbers and retains explicit choices', () => {
  const nodes = [
    { ...chapter(1), title: '1.1 A' }, { ...chapter(2, 2), title: '1.1 B' },
    { ...chapter(3), title: '第二章 设置' }, { ...chapter(4), title: '附录 A' },
  ];
  const drafts = [
    { id: 'repeat', title: '1.1 Title' }, { id: 'unique', title: 'Chapter 2 Settings' },
    { id: 'manual', title: 'Chapter 2', bindToNodeId: 4, bindTargetKey: 'master' },
    { id: 'taken', title: 'Appendix A' },
  ];
  assert.deepEqual(matchChapters(drafts, nodes, 'master'), [{ itemId: 'unique', nodeId: 3 }]);
  assert.deepEqual(matchChapters([...drafts, { id: 'another', title: 'Chapter 2' }], nodes, 'master'), []);
  assert.equal(workspaceTargetKey({ kind: 'preassembly', id: 'ws_123' }), 'pre_ws_123');
  assert.equal(workspaceTargetKey({ kind: 'master' }, 'master_other'), 'master_other');
});

test('the service sends the exact workspace, language and sparse preset patch to Tauri', async t => {
  const calls = [];
  globalThis.window = { __TAURI_INTERNALS__: { invoke: async (cmd, args) => calls.push({ cmd, args }) } };
  t.after(() => { delete globalThis.window; });
  const target = { kind: 'preassembly', id: 'ws_example' };
  const api = createWorkspaceApi(target);
  await api.previewManualAssembly([9, 4], 6, { 2: '540' }, 'en', true);
  await api.patchPresetValues(6, { 3: '700' });
  await preassemblyApi.getWorkspaceState(target.id, { includeNodes: false, touchOpened: false });
  assert.deepEqual(calls, [
    { cmd: 'preview_manual_assembly', args: { target, nodeIds: [9, 4], presetId: 6,
      overrides: { 2: '540' }, lang: 'en', fallbackToDefaultLang: true } },
    { cmd: 'patch_preset_values', args: { target, presetId: 6, values: { 3: '700' } } },
    { cmd: 'get_preassembly_workspace_state',
      args: { workspaceId: target.id, includeNodes: false, touchOpened: false } },
  ]);
});

test('a fallback stays Chinese in the queue and changing language cannot retarget queued copies', async () => {
  const nodes = ref([{ ...chapter(1), availableLangs: ['zh'], hasFragment: false }, chapter(2)]);
  const activeLang = ref('en');
  const calls = [];
  const queue = useCopyQueue({
    nodes, platforms: ref([]), activeLang, selectedNodeId: ref(null), activePresetId: ref(3),
    copying: ref(false), notify() {}, formatError: String, getOverridesPayload: () => null,
    api: { async copyRenderedFragmentToClipboard(...args) { calls.push(args); return { replacedCount: 1 }; } },
  });
  assert.equal(fragmentLanguage(nodes.value[0], 'en'), null);
  queue.enqueue([1, 2, 2], true, true);
  assert.equal(queue.copyQueue.value[0].fallback, true);
  activeLang.value = 'de';
  await queue.copyQueueCurrent(true);
  await queue.copyQueueCurrent(false);
  assert.deepEqual(calls, [[1, 3, null, false, 'zh'], [2, 3, null, false, 'en']]);
  queue.removeItem(0);
  assert.equal(queue.queueIndex.value, 0);
  assert.equal(queue.copyQueue.value[0].nodeId, 2);
});

test('old cache responses cannot replace a translated chapter or clear its loading flag', async t => {
  const scope = effectScope();
  t.after(() => scope.stop());
  const original = deferred(), translated = deferred();
  const loads = [original, translated];
  const cache = scope.run(() => useChapterCache(() => loads.shift().promise, String));
  const a = cache.load(1);
  assert.equal(a, cache.load(1));
  cache.clear();
  const b = cache.load(1);
  original.resolve('zh');
  await a;
  assert.equal(cache.loading.has(1), true);
  assert.equal(cache.values[1], undefined);
  translated.resolve('en');
  await b;
  assert.equal(cache.values[1], 'en');
  assert.equal(cache.loading.size, 0);
});

test('selection changes invalidate the reference, highlights and in-flight parameter preview', async t => {
  const scope = effectScope();
  t.after(() => scope.stop());
  const node = ref(null), lang = ref('en'), preset = ref(null);
  const first = deferred(), second = deferred(), latest = deferred();
  const errors = [];
  const session = scope.run(() => useSelectedFragment({
    node, lang, preset, defaultLang: ref('zh'), overrides: reactive({}),
    onReset() {}, onError(name) { errors.push(name); },
    api: {
      getFragment: async (nodeId, lang) => ({ nodeId, lang }),
      locateVariableMatches: async id => [id],
      previewRenderedFragment: id => id === 1 ? first.promise : preset.value ? latest.promise : second.promise,
    },
  }));
  node.value = 1;
  await tick();
  assert.equal(session.referenceFragment.value.lang, 'zh');
  node.value = 2;
  assert.equal(session.referenceFragment.value, null);
  await tick();
  preset.value = 9;
  const current = session.refreshRenderPreview();
  latest.resolve('latest');
  await current;
  second.resolve('old parameter');
  first.reject(new Error('old source'));
  await tick();
  assert.deepEqual(errors, []);
  assert.equal(session.renderPreview.value, 'latest');
  assert.deepEqual(session.highlights.value, [2]);
  assert.equal(session.referenceFragment.value.nodeId, 2);
  lang.value = 'zh';
  assert.equal(session.currentFragment.value, null);
  await tick();
  assert.equal(session.referenceFragment.value, null);
});

test('preassembly retries failed writes and flushes edits made during the earlier save', async t => {
  const scope = effectScope();
  t.after(() => scope.stop());
  const preset = ref(null), overrides = reactive({});
  const saved = [], busy = deferred();
  t.mock.method(preassemblyApi, 'getWorkspaceState', async () => ({
    summary: { activePresetId: 3 }, overrides: { 8: 'old' }, nodeTasks: [], notes: [],
  }));
  t.mock.method(preassemblyApi, 'updateMeta', async (workspace, data) => {
    saved.push([workspace, data]);
    if (saved.length === 1) throw new Error('busy');
    if (saved.length === 2) await busy.promise;
    return { activePresetId: data.activePresetId };
  });
  const project = scope.run(() => usePreassemblyEditor('ws_team', ref([]), ref([]),
    ref(null), preset, overrides, () => {}));
  await project.load();
  assert.equal(saved.length, 0);
  preset.value = 4;
  delete overrides[8];
  await tick();
  assert.ok(project.error.value);
  const result = project.flush();
  await tick();
  overrides[7] = 'edited during save';
  await tick();
  busy.resolve();
  assert.equal(await result, true);
  assert.equal(saved.length, 3);
  assert.deepEqual(saved[0], saved[1]);
  assert.deepEqual(saved[2], ['ws_team', {
    activePresetId: 4, updateActivePreset: true, overrides: { 7: 'edited during save' },
  }]);
  assert.equal(project.error.value, '');
});

test('PM autosave retries the latest snapshot and waits for edits during a write', async t => {
  const scope = effectScope();
  t.after(() => scope.stop());
  const saving = deferred();
  const attempts = [], errors = [];
  let title = 'A';
  t.mock.method(preassemblyApi, 'savePmDraft', async draft => {
    attempts.push(draft.title);
    if (attempts.length === 1) throw new Error('disk full');
    if (attempts.length === 2) await saving.promise;
    return { ...draft, updatedAt: 'saved ' + draft.title };
  });
  const writer = scope.run(() => usePmDraftWriter(() => ({ title }), e => errors.push(e.message)));
  writer.schedule();
  assert.equal(await writer.flush(), false);
  assert.equal(writer.savedAt.value, null);
  assert.deepEqual(errors, ['disk full']);
  const retry = writer.flush();
  await tick();
  title = 'B';
  writer.schedule();
  title = 'C';
  writer.schedule();
  const closing = writer.flush();
  await tick();
  assert.deepEqual(attempts, ['A', 'A']);
  saving.resolve();
  assert.deepEqual(await Promise.all([retry, closing]), [true, true]);
  assert.deepEqual(attempts, ['A', 'A', 'C']);
  assert.equal(writer.savedAt.value, 'saved C');
});

test('closing the project drains a new note entered while the first note was saving', async t => {
  const scope = effectScope();
  t.after(() => scope.stop());
  const first = deferred();
  const calls = [];
  t.mock.method(preassemblyApi, 'getWorkspaceState', async () => ({
    summary: { activePresetId: null }, overrides: {}, nodeTasks: [], notes: [],
  }));
  t.mock.method(preassemblyApi, 'upsertNote', async (_, note) => {
    calls.push(note.body);
    if (calls.length === 1) await first.promise;
    return { note: { ...note, id: String(calls.length) }, summary: {} };
  });
  const project = scope.run(() => usePreassemblyEditor('ws_notes', ref([]), ref([]),
    ref(1), ref(null), reactive({}), () => {}));
  await project.load();
  let body = 'first';
  project.cards.value = {
    flushPendingSaves() {
      if (!body) return;
      project.saveNote({ kind: 'chapter', nodeId: 1, body });
      body = '';
    },
  };
  const closing = project.flush();
  await tick();
  body = 'second';
  first.resolve();
  assert.equal(await closing, true);
  assert.deepEqual(calls, ['first', 'second']);
});
