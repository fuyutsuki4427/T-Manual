import { computed, reactive, ref, watch, type Ref } from 'vue';
import { formatError } from '../services/tauri';
import type { useWorkspaceApi } from './useWorkspaceApi';
import type { FragmentDetail, FragmentImageDto, NodeSummary, ParallelImageDto } from '../types/api';

const IMAGE_CACHE_MAX = 8;

type WorkspaceApiRef = ReturnType<typeof useWorkspaceApi>;

export interface UseFragmentImagesOptions {
  node: Ref<NodeSummary | null>;
  fragment: Ref<FragmentDetail | null>;
  activeTab: Ref<'binding' | 'html' | 'images' | 'parallel_images'>;
  showReferencePane: Ref<boolean>;
  referenceMode: Ref<'images' | 'html'>;
  workspaceApi: WorkspaceApiRef;
  onParallelImagesChanged: (payload: { nodeId: number; count: number }) => void;
  onNotify: (payload: { text: string; kind: 'success' | 'error' | 'info' }) => void;
}

export function useFragmentImages(options: UseFragmentImagesOptions) {
  const {
    node,
    fragment,
    activeTab,
    showReferencePane,
    referenceMode,
    workspaceApi,
    onParallelImagesChanged,
    onNotify,
  } = options;

  const chapterImageCache = reactive<Record<string, FragmentImageDto[]>>({});
  const chapterImageCacheOrder: string[] = [];
  const loadingChapterImages = ref(false);
  const chapterImagesError = ref<string | null>(null);
  let imageLoadSeq = 0;

  const parallelImageCache = reactive<Record<number, ParallelImageDto[]>>({});
  const parallelImageCacheOrder: number[] = [];
  const loadingParallelImages = ref(false);
  const parallelImagesError = ref<string | null>(null);
  let parallelImageLoadSeq = 0;
  const parallelNoteSaveSeq = new Map<number, number>();

  function setBoundedChapterImageCache(hash: string, imgs: FragmentImageDto[]) {
    chapterImageCache[hash] = imgs;
    const idx = chapterImageCacheOrder.indexOf(hash);
    if (idx !== -1) chapterImageCacheOrder.splice(idx, 1);
    chapterImageCacheOrder.push(hash);
    while (chapterImageCacheOrder.length > IMAGE_CACHE_MAX) {
      const evictIdx = chapterImageCacheOrder.findIndex(
        (key) => key !== fragment.value?.contentHash && key !== hash
      );
      if (evictIdx === -1) break;
      const [oldest] = chapterImageCacheOrder.splice(evictIdx, 1);
      delete chapterImageCache[oldest];
    }
  }

  function setBoundedParallelImageCache(nodeId: number, imgs: ParallelImageDto[]) {
    parallelImageCache[nodeId] = imgs;
    const idx = parallelImageCacheOrder.indexOf(nodeId);
    if (idx !== -1) parallelImageCacheOrder.splice(idx, 1);
    parallelImageCacheOrder.push(nodeId);
    while (parallelImageCacheOrder.length > IMAGE_CACHE_MAX) {
      const evictIdx = parallelImageCacheOrder.findIndex(
        (id) => id !== node.value?.id && id !== nodeId
      );
      if (evictIdx === -1) break;
      const [oldest] = parallelImageCacheOrder.splice(evictIdx, 1);
      delete parallelImageCache[oldest];
    }
  }

  const currentChapterImages = computed<FragmentImageDto[]>(() => {
    const hash = fragment.value?.contentHash;
    if (!hash) return [];
    return chapterImageCache[hash] ?? [];
  });

  const hasLoadedCurrentImages = computed(() => {
    const hash = fragment.value?.contentHash;
    return Boolean(hash && hash in chapterImageCache);
  });

  const currentParallelImages = computed<ParallelImageDto[]>(() => {
    const nodeId = node.value?.id;
    if (nodeId === undefined) return [];
    return parallelImageCache[nodeId] ?? [];
  });

  const parallelImageBadgeCount = computed(() => {
    const nodeId = node.value?.id;
    if (nodeId === undefined) return 0;
    if (nodeId in parallelImageCache) return parallelImageCache[nodeId].length;
    return node.value?.parallelImageCount ?? 0;
  });

  async function ensureChapterImagesLoaded() {
    const nodeId = node.value?.id;
    const frag = fragment.value;
    const seq = ++imageLoadSeq;
    if (nodeId === undefined || !frag || frag.nodeId !== nodeId) {
      loadingChapterImages.value = false;
      chapterImagesError.value = null;
      return;
    }
    const contentHash = frag.contentHash;
    if (contentHash in chapterImageCache) {
      loadingChapterImages.value = false;
      chapterImagesError.value = null;
      return;
    }
    loadingChapterImages.value = true;
    chapterImagesError.value = null;
    const activeApi = workspaceApi.value;
    try {
      const imgs = await activeApi.listFragmentImages(nodeId, frag.lang);
      if (seq !== imageLoadSeq || activeApi.cacheKey !== workspaceApi.value.cacheKey) return;
      setBoundedChapterImageCache(contentHash, imgs);
    } catch (err) {
      if (seq === imageLoadSeq && activeApi.cacheKey === workspaceApi.value.cacheKey) {
        chapterImagesError.value = formatError(err);
      }
    } finally {
      if (seq === imageLoadSeq && activeApi.cacheKey === workspaceApi.value.cacheKey) {
        loadingChapterImages.value = false;
      }
    }
  }

  async function ensureParallelImagesLoaded(force = false, explicitNodeId?: number) {
    const nodeId = explicitNodeId ?? node.value?.id;
    const seq = ++parallelImageLoadSeq;
    if (nodeId === undefined) {
      loadingParallelImages.value = false;
      parallelImagesError.value = null;
      return;
    }
    if (!force && nodeId in parallelImageCache) {
      loadingParallelImages.value = false;
      parallelImagesError.value = null;
      return;
    }
    loadingParallelImages.value = true;
    parallelImagesError.value = null;
    const activeApi = workspaceApi.value;
    try {
      const imgs = await activeApi.listParallelImages(nodeId);
      if (seq !== parallelImageLoadSeq || activeApi.cacheKey !== workspaceApi.value.cacheKey) return;
      setBoundedParallelImageCache(nodeId, imgs);
      onParallelImagesChanged({ nodeId, count: imgs.length });
    } catch (err) {
      if (seq === parallelImageLoadSeq && activeApi.cacheKey === workspaceApi.value.cacheKey) {
        parallelImagesError.value = formatError(err);
      }
    } finally {
      if (seq === parallelImageLoadSeq && activeApi.cacheKey === workspaceApi.value.cacheKey) {
        loadingParallelImages.value = false;
      }
    }
  }

  function handleParallelImagesAdded(payload: { nodeId: number; images: ParallelImageDto[] }) {
    const { nodeId, images } = payload;
    if (nodeId in parallelImageCache) {
      const existing = parallelImageCache[nodeId];
      const existingIds = new Set(existing.map((i) => i.id));
      const merged = [...existing, ...images.filter((i) => !existingIds.has(i.id))];
      setBoundedParallelImageCache(nodeId, merged);
      onParallelImagesChanged({ nodeId, count: merged.length });
    } else {
      void ensureParallelImagesLoaded(true, nodeId);
    }
  }

  function handleParallelImageDeleted(payload: { nodeId: number; imageId: number }) {
    const { nodeId, imageId } = payload;
    if (nodeId in parallelImageCache) {
      const next = parallelImageCache[nodeId].filter((item) => item.id !== imageId);
      setBoundedParallelImageCache(nodeId, next);
      onParallelImagesChanged({ nodeId, count: next.length });
    } else {
      void ensureParallelImagesLoaded(true, nodeId);
    }
  }

  async function handleSaveParallelImageNote(payload: {
    nodeId: number;
    imageId: number;
    note: string;
    done: (ok: boolean) => void;
  }) {
    const { nodeId, imageId, note, done } = payload;
    const seq = (parallelNoteSaveSeq.get(imageId) ?? 0) + 1;
    parallelNoteSaveSeq.set(imageId, seq);
    const activeApi = workspaceApi.value;
    try {
      const updated = await activeApi.updateParallelImageNote(imageId, note, nodeId);
      if (
        parallelNoteSaveSeq.get(imageId) !== seq ||
        activeApi.cacheKey !== workspaceApi.value.cacheKey
      ) {
        return;
      }
      if (nodeId in parallelImageCache) {
        setBoundedParallelImageCache(
          nodeId,
          parallelImageCache[nodeId].map((item) => (item.id === updated.id ? updated : item))
        );
      }
      done(true);
    } catch (err) {
      if (parallelNoteSaveSeq.get(imageId) === seq) {
        done(false);
        onNotify({
          text: `保存图片备注失败：${formatError(err)}`,
          kind: 'error',
        });
      }
    }
  }

  function clearImageCaches() {
    imageLoadSeq++;
    parallelImageLoadSeq++;
    parallelNoteSaveSeq.clear();
    for (const key of Object.keys(chapterImageCache)) delete chapterImageCache[key];
    chapterImageCacheOrder.length = 0;
    for (const key of Object.keys(parallelImageCache)) delete parallelImageCache[Number(key)];
    parallelImageCacheOrder.length = 0;
    if (activeTab.value === 'images') {
      void ensureChapterImagesLoaded();
    } else if (activeTab.value === 'parallel_images') {
      void ensureParallelImagesLoaded(true);
    }
  }

  watch(
    () => workspaceApi.value.cacheKey,
    () => {
      clearImageCaches();
    }
  );

  watch(
    [activeTab, showReferencePane, referenceMode, () => fragment.value?.contentHash, () => node.value?.id],
    ([tab, refOpen, refMode]) => {
      if (tab === 'images' || (tab === 'binding' && refOpen && refMode === 'images')) {
        void ensureChapterImagesLoaded();
      } else if (tab === 'parallel_images') {
        void ensureParallelImagesLoaded();
      }
    },
    { immediate: true }
  );

  return {
    loadingChapterImages,
    chapterImagesError,
    loadingParallelImages,
    parallelImagesError,
    currentChapterImages,
    hasLoadedCurrentImages,
    currentParallelImages,
    parallelImageBadgeCount,
    ensureChapterImagesLoaded,
    ensureParallelImagesLoaded,
    handleParallelImagesAdded,
    handleParallelImageDeleted,
    handleSaveParallelImageNote,
    clearImageCaches,
  };
}
