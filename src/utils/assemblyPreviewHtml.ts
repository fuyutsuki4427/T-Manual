import type {
  AssemblyChapterPreviewDto,
  FragmentDetail,
  LayoutColumns,
  NodeSummary,
  WordPageLayout,
} from '../types/api';
import { buildWordColumnsCss, normalizeLayoutColumns } from './wordLayout';

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

export function buildSingleChapterPreviewDoc(
  previewHtml: string | null | undefined,
  layoutColumns: LayoutColumns,
  layout: WordPageLayout
): string {
  if (!previewHtml) return '';
  const colClass = layoutColumns === 2 ? 'tm-columns-2' : 'tm-columns-1';
  const layoutCss = buildWordColumnsCss(layout);
  return `<!doctype html>
<html>
<head>
<meta charset="utf-8" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline';" />
<style>
  html, body { margin: 0; padding: 0; background: #edf2f7; }
  body { font-family: "Microsoft YaHei", SimSun, sans-serif; font-size: 13px; line-height: 1.55; color: #1e293b; padding: 18px 14px 28px; }
  table { border-collapse: collapse; max-width: 100%; }
  td, th { border: 1px solid #cbd5e1; padding: 4px 8px; }
  img { max-width: 100%; height: auto; }
  ${layoutCss}
</style>
</head>
<body>
  <div class="tm-word-paper">
    <div class="${colClass}">${previewHtml}</div>
  </div>
</body>
</html>`;
}

export interface CombinedFlowHtmlOptions {
  chapters: AssemblyChapterPreviewDto[];
  layout: WordPageLayout;
  nodeById: Map<number, NodeSummary>;
  fragmentCache: Record<number, FragmentDetail | null>;
  loadingFragments: Set<number>;
}

export function buildCombinedFlowHtmlDoc(options: CombinedFlowHtmlOptions): string {
  const { chapters, layout, nodeById, fragmentCache, loadingFragments } = options;
  if (chapters.length === 0) return '';
  const layoutCss = buildWordColumnsCss(layout);
  const breakLabel = layout.sectionBreakMode === 'next_page' ? '下一页分节符' : '连续分节符';

  const tocLinks = chapters
    .map((ch, idx) => {
      const cols = normalizeLayoutColumns(nodeById.get(ch.nodeId)?.layoutColumns ?? ch.layoutColumns);
      const colBadge = cols === 2 ? '<span class="toc-col">2栏</span>' : '';
      return `<a class="toc-chip" href="#asm-ch-${ch.nodeId}"><span class="toc-num">${idx + 1}</span>${escapeHtml(ch.title)}${colBadge}</a>`;
    })
    .join('');

  let prevCols: LayoutColumns | null = null;
  const sections = chapters
    .map((ch, idx) => {
      const frag = fragmentCache[ch.nodeId];
      const cols = normalizeLayoutColumns(nodeById.get(ch.nodeId)?.layoutColumns ?? ch.layoutColumns);
      const sectionBreakBanner =
        prevCols !== null && prevCols !== cols
          ? `<div class="section-break-bar"><span>${breakLabel} · 切换为${cols === 2 ? '两栏' : '单栏'}</span></div>`
          : '';
      prevCols = cols;

      const badges: string[] = [];
      if (cols === 2) {
        badges.push(`<span class="badge badge-indigo">两栏</span>`);
      }
      if (ch.kind === 'parallel') {
        badges.push(`<span class="badge badge-violet">并行子章节</span>`);
      }
      if (ch.replacedCount > 0) {
        badges.push(`<span class="badge badge-emerald">预计替换 ${ch.replacedCount} 处</span>`);
      }
      if (ch.conflicts.length > 0) {
        badges.push(`<span class="badge badge-rose">冲突 ${ch.conflicts.length}</span>`);
      } else if (ch.unresolvedBindings.length > 0) {
        badges.push(`<span class="badge badge-amber">失效 ${ch.unresolvedBindings.length}</span>`);
      }

      const colClass = cols === 2 ? 'tm-columns-2' : 'tm-columns-1';
      let bodyHtml = '';
      if (frag?.previewHtml) {
        bodyHtml = `<div class="chapter-html ${colClass}">${frag.previewHtml}</div>`;
      } else if (loadingFragments.has(ch.nodeId)) {
        bodyHtml = `<div class="chapter-fallback">正在加载图文预览缓存...</div>`;
      } else {
        const lines = ch.segmentPreviews
          .map((sp) => `<p class="${sp.changedCount > 0 ? 'seg-changed' : ''}">${escapeHtml(sp.renderedText)}</p>`)
          .join('');
        bodyHtml = `<div class="chapter-text-fallback ${colClass}">${lines || '<p class="muted">（无文本段落）</p>'}</div>`;
      }

      return `${sectionBreakBanner}<section id="asm-ch-${ch.nodeId}" class="chapter-section">
        <div class="chapter-bar">
          <div class="chapter-title"><span class="chapter-idx">#${idx + 1}</span>${escapeHtml(ch.title)}</div>
          <div class="chapter-badges">${badges.join('')}</div>
        </div>
        ${bodyHtml}
      </section>`;
    })
    .join('');

  return `<!doctype html>
<html>
<head>
<meta charset="utf-8" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline';" />
<style>
  html { scroll-behavior: smooth; }
  body { font-family: "Microsoft YaHei", SimSun, sans-serif; font-size: 13px; line-height: 1.55; color: #1e293b; margin: 0; padding: 16px 14px 40px; background: #edf2f7; }
  .toc { max-width: 860px; margin: 0 auto 14px; display: flex; flex-wrap: wrap; gap: 6px; padding: 10px 12px; background: #fff; border: 1px solid #e2e8f0; border-radius: 10px; }
  .toc-chip { display: inline-flex; align-items: center; gap: 5px; padding: 3px 8px; border-radius: 6px; background: #f1f5f9; color: #334155; text-decoration: none; font-size: 11px; }
  .toc-chip:hover { background: #dbeafe; color: #1d4ed8; }
  .toc-num { font-family: Consolas, monospace; font-weight: 700; color: #64748b; }
  .toc-col { background: #e0e7ff; color: #4338ca; padding: 0 4px; border-radius: 4px; font-size: 9px; font-weight: 600; }
  .chapter-section { padding: 14px 0 18px; border-bottom: 1px dashed #cbd5e1; }
  .chapter-section:first-child { padding-top: 0; }
  .chapter-section:last-child { border-bottom: none; padding-bottom: 0; }
  .section-break-bar { display: flex; align-items: center; gap: 8px; margin: 14px 0 6px; color: #4338ca; font-size: 10px; font-weight: 600; }
  .section-break-bar::before, .section-break-bar::after { content: ""; flex: 1; border-top: 1px dashed #818cf8; }
  .chapter-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 10px; margin-bottom: 12px; background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 8px; font-size: 11px; }
  .chapter-title { font-weight: 600; color: #0f172a; display: flex; align-items: center; gap: 6px; }
  .chapter-idx { font-family: Consolas, monospace; color: #2563eb; background: #eff6ff; padding: 1px 6px; border-radius: 4px; }
  .chapter-badges { display: flex; flex-wrap: wrap; gap: 4px; }
  .badge { padding: 1px 6px; border-radius: 999px; font-size: 10px; font-weight: 600; }
  .badge-indigo { background: #e0e7ff; color: #3730a3; }
  .badge-violet { background: #ede9fe; color: #6d28d9; }
  .badge-emerald { background: #d1fae5; color: #047857; }
  .badge-rose { background: #ffe4e6; color: #be123c; }
  .badge-amber { background: #fef3c7; color: #b45309; }
  .chapter-html table { border-collapse: collapse; max-width: 100%; }
  .chapter-html td, .chapter-html th { border: 1px solid #cbd5e1; padding: 4px 8px; }
  .chapter-html img { max-width: 100%; height: auto; }
  .chapter-fallback { padding: 16px; text-align: center; color: #94a3b8; font-size: 12px; }
  .chapter-text-fallback p { margin: 4px 0; white-space: pre-wrap; }
  .seg-changed { background: #ecfdf5; color: #065f46; padding: 2px 6px; border-radius: 4px; }
  .muted { color: #94a3b8; }
  ${layoutCss}
</style>
</head>
<body>
  <nav class="toc">${tocLinks}</nav>
  <article class="tm-word-paper">${sections}</article>
</body>
</html>`;
}
