import type { CaptureDraftItemDto, NodeSummary, WorkspaceTarget } from '../types/api';

export function workspaceTargetKey(target: WorkspaceTarget, masterKey = 'master') {
  return target.kind === 'master' ? masterKey : `pre_${target.id}`;
}

export interface OrderedNodeOption {
  id: number;
  node: NodeSummary;
  label: string;
  compactLabel: string;
  hasCommitLang: boolean;
}

function extractLeadingSectionKey(title: string): string | null {
  const trimmed = title.trim();
  if (!trimmed) return null;
  // Multi-level numeric: 1.2.3, 8.1, 12.4.1
  const dotted = trimmed.match(/^(\d+(?:\.\d+)+)(?=[\s、.)）\-—]|$)/);
  if (dotted) return dotted[1];
  // Appendix numeric: A.1, 附录A, Appendix A
  const appendix = trimmed.match(/^(?:附录|appendix)\s*([a-z](?:\.\d+)*)/i);
  if (appendix) return `app:${appendix[1].toLowerCase()}`;
  const alphaDotted = trimmed.match(/^([a-z]\.\d+(?:\.\d+)*)(?=[\s、.)）\-—]|$)/i);
  if (alphaDotted) return `app:${alphaDotted[1].toLowerCase()}`;
  // Chapter / Section Arabic: 第1章, Chapter 1, Section 2, 1. / 1、
  const chapterNum = trimmed.match(/^(?:第\s*(\d+)\s*[章节篇部分]|(?:chapter|section|part)\s*(\d+)|(\d+)[.、)）])(?=\s|$|\D)/i);
  if (chapterNum) {
    const num = chapterNum[1] ?? chapterNum[2] ?? chapterNum[3];
    if (num) return num;
  }
  // Chinese numeral headings: 一、 / 二、 / 第十一章
  const cnMatch = trimmed.match(/^(?:第\s*)?([一二三四五六七八九十百]+)(?:[、.．]|[章节篇部分])/);
  if (cnMatch) {
    const val = parseSimpleChineseNumeral(cnMatch[1]);
    if (val !== null) return String(val);
  }
  return null;
}

function parseSimpleChineseNumeral(text: string): number | null {
  const digits: Record<string, number> = {
    一: 1, 二: 2, 三: 3, 四: 4, 五: 5, 六: 6, 七: 7, 八: 8, 九: 9,
  };
  if (text === '十') return 10;
  if (text.length === 1 && digits[text]) return digits[text];
  if (text.startsWith('十') && text.length === 2 && digits[text[1]]) {
    return 10 + digits[text[1]];
  }
  const tenIdx = text.indexOf('十');
  if (tenIdx === 1 && digits[text[0]]) {
    const tens = digits[text[0]] * 10;
    if (text.length === 2) return tens;
    if (text.length === 3 && digits[text[2]]) return tens + digits[text[2]];
  }
  return null;
}

export function matchChapters(items: CaptureDraftItemDto[], nodes: NodeSummary[], targetKey: string) {
  const numbers = new Map<string, number | null>();
  const titles = new Map<string, number | null>();
  function record(map: Map<string, number | null>, key: string, id: number) {
    if (key) map.set(key, map.has(key) ? null : id);
  }
  for (const node of nodes) {
    record(numbers, extractLeadingSectionKey(node.title) ?? '', node.id);
    record(titles, node.title.trim().toLowerCase(), node.id);
  }

  // Never let a later ambiguous match overwrite a manual choice or reserve
  // whichever same-numbered chapter happens to come first in another platform.
  const used = new Set(items.filter(i => i.bindTargetKey === targetKey).map(i => i.bindToNodeId));
  const candidates = new Map<number, string | null>();
  for (const item of items) {
    if (item.bindToNodeId != null) continue;
    const id = titles.get(item.title.trim().toLowerCase())
      ?? numbers.get(extractLeadingSectionKey(item.title) ?? '');
    if (id != null && !used.has(id)) {
      candidates.set(id, candidates.has(id) ? null : item.id);
    }
  }
  return Array.from(candidates, ([nodeId, itemId]) => ({ nodeId, itemId }))
    .flatMap(({ nodeId, itemId }) => itemId === null ? [] : [{ nodeId, itemId }]);
}
