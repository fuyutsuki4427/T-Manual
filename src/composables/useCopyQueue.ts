import { computed, ref, type Ref } from 'vue';
import type { CopyQueueItem, NodeSummary, PlatformDto } from '../types/api';
import type { WorkspaceApi } from '../services/tauri';
import { fragmentLanguage } from '../utils/chapters.ts';

interface CopyContext {
  api: Pick<WorkspaceApi, 'copyRenderedFragmentToClipboard'>;
  nodes: Ref<NodeSummary[]>;
  platforms: Ref<PlatformDto[]>;
  activeLang: Ref<string>;
  selectedNodeId: Ref<number | null>;
  activePresetId: Ref<number | null>;
  getOverridesPayload: () => Record<string, string> | null;
  copying: Ref<boolean>;
  notify: (message: string, kind: 'success' | 'error' | 'info') => void;
  formatError: (error: unknown) => string;
}

export function useCopyQueue(context: CopyContext) {
  const { api, nodes, platforms, selectedNodeId, activeLang, copying, notify } = context;
  const queueOpen = ref(false);
  const copyQueue = ref<CopyQueueItem[]>([]);
  const queueIndex = ref(0);
  const chapters = computed(() => new Map(nodes.value.map(node => [node.id, node])));

  function enqueue(ids: number[], replace: boolean, fallback = false) {
    const list = replace ? [] : [...copyQueue.value];
    const existing = new Set(list.map(item => `${item.nodeId}:${item.lang}`));
    const originalSize = list.length;
    const labels = new Map(platforms.value.map(p => [p.id, p]));
    for (const id of ids) {
      const node = chapters.value.get(id);
      const lang = fragmentLanguage(node, activeLang.value, fallback);
      if (!node || !lang) {
        notify('所选章节或语种已发生变化，请重新核对复制清单。', 'error');
        return;
      }
      const key = `${id}:${lang}`;
      if (existing.has(key)) continue;
      existing.add(key);
      const platform = labels.size > 1 ? labels.get(node.platformId) : undefined;
      list.push({
        nodeId: id, title: node.title, conditionNote: node.conditionNote,
        lang, fallback: lang !== activeLang.value,
        platformId: platform?.id, platformName: platform?.code || platform?.name,
        platformColor: platform?.color, copied: false, lastCopiedAt: null,
      });
    }
    if (!list.length) return;
    copyQueue.value = list;
    if (replace) queueIndex.value = 0;
    queueOpen.value = true;
    if (list.length > originalSize) {
      notify(`已添加 ${list.length - originalSize} 个章节到按序复制队列`, 'success');
    }
  }

  function selectItem(index: number) {
    const item = copyQueue.value[index];
    if (!item) return;
    queueIndex.value = index;
    selectedNodeId.value = item.nodeId;
  }

  function removeItem(index: number) {
    copyQueue.value.splice(index, 1);
    if (index < queueIndex.value || queueIndex.value >= copyQueue.value.length) {
      queueIndex.value = Math.max(0, queueIndex.value - 1);
    }
  }

  async function copyQueueCurrent(advance: boolean) {
    const index = queueIndex.value;
    const item = copyQueue.value[index];
    if (!item || copying.value) return;
    copying.value = true;
    try {
      const res = await api.copyRenderedFragmentToClipboard(
        item.nodeId, context.activePresetId.value, context.getOverridesPayload(), false, item.lang
      );
      item.copied = true;
      item.lastCopiedAt = new Date().toLocaleTimeString();
      notify(`已复制「${item.title}」${item.lang.toUpperCase()}（替换 ${res.replacedCount} 处），请回 WPS 粘贴`, 'success');
      if (advance && copyQueue.value[queueIndex.value] === item) selectItem(queueIndex.value + 1);
    } catch (error) {
      notify(`复制队列第 ${index + 1} 项失败：${context.formatError(error)}`, 'error');
    } finally {
      copying.value = false;
    }
  }

  return { queueOpen, copyQueue, queueIndex, enqueue, selectItem, removeItem, copyQueueCurrent };
}
