import type { NodeSummary, PlatformDto, TreeNode } from '../types/api';

export function fragmentLanguage(
  node: Pick<NodeSummary, 'availableLangs'> | undefined,
  lang: string,
  fallback = false
): string | null {
  if (node?.availableLangs.includes(lang)) return lang;
  if (fallback && node?.availableLangs.includes('zh')) return 'zh';
  return null;
}

export function chapterTree(
  nodes: NodeSummary[],
  platforms: PlatformDto[] = [],
  hasContent: (node: NodeSummary) => boolean = (node) => node.hasFragment
): TreeNode[] {
  const byId = new Map<number, TreeNode>();
  for (const node of nodes) {
    byId.set(node.id, { ...node, hasFragment: hasContent(node), children: [] });
  }
  const roots: TreeNode[] = [];
  const order = new Map(platforms.map((p, index) => [p.id, index]));
  const compare = (a: TreeNode, b: TreeNode) => a.sortOrder - b.sortOrder || a.id - b.id;
  for (const node of byId.values()) {
    const parent = node.parentId === null ? undefined : byId.get(node.parentId);
    (parent?.children ?? roots).push(node);
  }
  for (const node of byId.values()) {
    if (node.children.length > 1) node.children.sort(compare);
  }
  roots.sort((a, b) =>
    (order.get(a.platformId) ?? platforms.length) - (order.get(b.platformId) ?? platforms.length)
    || a.platformId - b.platformId || compare(a, b)
  );
  return roots;
}

export interface ChapterRow {
  node: TreeNode;
  depth: number;
  siblingIndex: number;
  siblingCount: number;
  hasChildren: boolean;
}

// Root sort indices, like SQLite's move operation, are local to each platform.
export function chapterRows(roots: TreeNode[]): ChapterRow[] {
  const groups = new Map<number, TreeNode[]>();
  for (const root of roots) {
    const group = groups.get(root.platformId) ?? [];
    group.push(root);
    groups.set(root.platformId, group);
  }
  const out: ChapterRow[] = [];
  const pending: ChapterRow[] = [];
  function pushSiblings(nodes: TreeNode[], depth: number) {
    for (let i = nodes.length - 1; i >= 0; i--) {
      const node = nodes[i];
      pending.push({
        node, depth, siblingIndex: i, siblingCount: nodes.length, hasChildren: node.children.length > 0,
      });
    }
  }
  for (const siblings of groups.values()) {
    pushSiblings(siblings, 0);
    while (pending.length) {
      const row = pending.pop()!;
      out.push(row);
      if (row.hasChildren) pushSiblings(row.node.children, row.depth + 1);
    }
  }
  return out;
}

// A branch is selected even when only a translated child has content.
export function branchesContaining(rows: ChapterRow[], ids: ReadonlySet<number>) {
  const branches = new Set(ids);
  for (let i = rows.length - 1; i >= 0; i--) {
    const { node } = rows[i];
    if (node.parentId !== null && branches.has(node.id)) branches.add(node.parentId);
  }
  return branches;
}

export function chaptersByTag(
  roots: TreeNode[], tag: string, checked: ReadonlySet<number>,
  multiSelect: ReadonlySet<number>, includeEmpty: boolean
) {
  const rows = chapterRows(roots);
  const tagged = new Set<number>();
  const candidates = new Set<number>();
  for (const { node } of rows) {
    if (node.tags.includes(tag) || (node.parentId !== null && tagged.has(node.parentId))) {
      tagged.add(node.id);
      if (includeEmpty || node.hasFragment) candidates.add(node.id);
    }
  }

  // A batch add must not replace a manual choice or resolve an ambiguous
  // single-select group by whichever sibling happens to be visited last.
  const selected = branchesContaining(rows, checked);
  const matched = branchesContaining(rows, candidates);
  const skipped = new Set<number>();
  let skippedGroups = 0;
  const ids: number[] = [];
  for (const { node } of rows) {
    if (node.parentId !== null && skipped.has(node.parentId)) skipped.add(node.id);
    if (skipped.has(node.id)) continue;
    if (candidates.has(node.id) && !checked.has(node.id)) ids.push(node.id);
    if (multiSelect.has(node.id)) continue;
    const options = node.children.filter(c => c.kind === 'parallel');
    const hits = options.filter(c => matched.has(c.id));
    const existing = options.filter(c => selected.has(c.id));
    if (hits.length > 1 || existing.length) {
      const blocked = hits.filter(c => !selected.has(c.id));
      if (blocked.length) skippedGroups++;
      for (const child of blocked) skipped.add(child.id);
    }
  }
  return { ids, skippedGroups };
}
