import { onScopeDispose, ref, shallowRef, watch, type Ref } from 'vue';
import type { FragmentDetail, MatchHighlightDto, RenderPreviewResult } from '../types/api';
import type { WorkspaceApi } from '../services/tauri';

interface Selection {
  api: Pick<WorkspaceApi, 'getFragment' | 'locateVariableMatches' | 'previewRenderedFragment'>;
  node: Ref<number | null>;
  lang: Ref<string>;
  defaultLang: Readonly<Ref<string>>;
  preset: Ref<number | null>;
  overrides: Record<string, string>;
  onReset: () => void;
  onError: (operation: string, error: unknown) => void;
}

// Each App owns one selection. A parameter edit can invalidate the preview
// independently of the more expensive source and highlight requests.
export function useSelectedFragment(selection: Selection) {
  const { api, node, lang, defaultLang, preset, overrides, onError } = selection;
  const currentFragment = shallowRef<FragmentDetail | null>(null);
  const referenceFragment = shallowRef<FragmentDetail | null>(null);
  const highlights = shallowRef<MatchHighlightDto[]>([]);
  const renderPreview = shallowRef<RenderPreviewResult | null>(null);
  const loading = ref(false);
  let sourceVersion = 0;
  let previewVersion = 0;
  let previewTimer: ReturnType<typeof setTimeout> | undefined;

  function invalidatePreview() {
    clearTimeout(previewTimer);
    previewVersion++;
    renderPreview.value = null;
  }

  async function refreshRenderPreview() {
    invalidatePreview();
    const version = previewVersion;
    const fragment = currentFragment.value;
    if (!fragment) return;
    try {
      const values = Object.keys(overrides).length ? { ...overrides } : null;
      const result = await api.previewRenderedFragment(fragment.nodeId, preset.value, values, fragment.lang);
      if (version === previewVersion) renderPreview.value = result;
    } catch (error) {
      if (version === previewVersion) onError('计算预览', error);
    }
  }

  async function locate(id: number, language: string, version: number) {
    try {
      const results = await api.locateVariableMatches(id, null, null, language);
      if (version === sourceVersion) highlights.value = results;
    } catch (error) {
      if (version === sourceVersion) onError('定位变量', error);
    }
  }

  async function loadSelectedFragment(saved?: FragmentDetail | null) {
    const id = node.value;
    const language = lang.value;
    if (saved && (saved.nodeId !== id || saved.lang !== language)) return;
    const version = ++sourceVersion;
    selection.onReset();
    invalidatePreview();
    highlights.value = [];
    currentFragment.value = null;
    referenceFragment.value = null;
    loading.value = id !== null;
    if (id === null) return;
    const reference = language === defaultLang.value ? null
      : api.getFragment(id, defaultLang.value).catch(error => {
          if (version === sourceVersion) onError('加载对照原稿', error);
          return null;
        });
    try {
      const [fragment, original] = await Promise.all([
        saved === undefined ? api.getFragment(id, language) : saved,
        reference,
      ]);
      if (version !== sourceVersion) return;
      currentFragment.value = fragment;
      referenceFragment.value = original;
      if (fragment) await Promise.all([locate(id, language, version), refreshRenderPreview()]);
    } catch (error) {
      if (version === sourceVersion) onError('加载片段', error);
    } finally {
      if (version === sourceVersion) loading.value = false;
    }
  }

  watch([node, lang], () => void loadSelectedFragment(), { flush: 'sync' });
  watch([preset, () => ({ ...overrides })], () => {
    invalidatePreview();
    if (currentFragment.value) previewTimer = setTimeout(refreshRenderPreview, 160);
  }, { flush: 'sync' });
  onScopeDispose(() => {
    sourceVersion++;
    invalidatePreview();
  });

  return {
    currentFragment, referenceFragment, highlights, renderPreview, loading,
    loadSelectedFragment, refreshRenderPreview,
  };
}
