import { ref, watch } from 'vue';
import type {
  LayoutColumns,
  WordPageLayout,
  WordPageOrientation,
  WordPaperSize,
  WordSectionBreakMode,
} from '../types/api';

const STORAGE_KEY = 'tmanual.wordPageLayout.v1';

export const PAPER_SIZE_OPTIONS: Array<{
  value: WordPaperSize;
  label: string;
  widthCm: number;
  heightCm: number;
}> = [
  { value: 'a4', label: 'A4 (210×297mm)', widthCm: 21.0, heightCm: 29.7 },
  { value: 'a5', label: 'A5 (148×210mm)', widthCm: 14.8, heightCm: 21.0 },
  { value: 'b5', label: 'B5 (182×257mm)', widthCm: 18.2, heightCm: 25.7 },
  { value: 'letter', label: 'Letter (216×279mm)', widthCm: 21.59, heightCm: 27.94 },
];

export const DEFAULT_WORD_PAGE_LAYOUT: WordPageLayout = {
  paperSize: 'a4',
  orientation: 'portrait',
  marginTopCm: 2.0,
  marginBottomCm: 2.0,
  marginLeftCm: 2.0,
  marginRightCm: 2.0,
  gutterCm: 0.0,
  columnSpacingCm: 0.75,
  columnLineBetween: false,
  sectionBreakMode: 'continuous',
};

export function normalizeLayoutColumns(value: number | null | undefined): LayoutColumns {
  return value === 2 ? 2 : 1;
}

function clampFinite(value: unknown, fallback: number, min: number, max: number): number {
  const num = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(num)) return fallback;
  return Math.round(Math.min(max, Math.max(min, num)) * 100) / 100;
}

function isPaperSize(value: unknown): value is WordPaperSize {
  return value === 'a4' || value === 'a5' || value === 'b5' || value === 'letter';
}

function isOrientation(value: unknown): value is WordPageOrientation {
  return value === 'portrait' || value === 'landscape';
}

function isSectionBreakMode(value: unknown): value is WordSectionBreakMode {
  return value === 'continuous' || value === 'next_page';
}

export function sanitizeWordPageLayout(raw: Partial<WordPageLayout> | null | undefined): WordPageLayout {
  const src = raw ?? {};
  return {
    paperSize: isPaperSize(src.paperSize) ? src.paperSize : DEFAULT_WORD_PAGE_LAYOUT.paperSize,
    orientation: isOrientation(src.orientation)
      ? src.orientation
      : DEFAULT_WORD_PAGE_LAYOUT.orientation,
    marginTopCm: clampFinite(src.marginTopCm, DEFAULT_WORD_PAGE_LAYOUT.marginTopCm, 0, 10),
    marginBottomCm: clampFinite(src.marginBottomCm, DEFAULT_WORD_PAGE_LAYOUT.marginBottomCm, 0, 10),
    marginLeftCm: clampFinite(src.marginLeftCm, DEFAULT_WORD_PAGE_LAYOUT.marginLeftCm, 0, 10),
    marginRightCm: clampFinite(src.marginRightCm, DEFAULT_WORD_PAGE_LAYOUT.marginRightCm, 0, 10),
    gutterCm: clampFinite(src.gutterCm, DEFAULT_WORD_PAGE_LAYOUT.gutterCm, 0, 5),
    columnSpacingCm: clampFinite(
      src.columnSpacingCm,
      DEFAULT_WORD_PAGE_LAYOUT.columnSpacingCm,
      0,
      5
    ),
    columnLineBetween:
      typeof src.columnLineBetween === 'boolean'
        ? src.columnLineBetween
        : DEFAULT_WORD_PAGE_LAYOUT.columnLineBetween,
    sectionBreakMode: isSectionBreakMode(src.sectionBreakMode)
      ? src.sectionBreakMode
      : DEFAULT_WORD_PAGE_LAYOUT.sectionBreakMode,
  };
}

function loadSavedLayout(): WordPageLayout {
  try {
    const text = window.localStorage.getItem(STORAGE_KEY);
    if (!text) return { ...DEFAULT_WORD_PAGE_LAYOUT };
    return sanitizeWordPageLayout(JSON.parse(text));
  } catch {
    return { ...DEFAULT_WORD_PAGE_LAYOUT };
  }
}

const sharedWordPageLayout = ref<WordPageLayout>(loadSavedLayout());

watch(
  sharedWordPageLayout,
  (next) => {
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(sanitizeWordPageLayout(next)));
    } catch {
      // Ignore storage quota errors in restricted webviews.
    }
  },
  { deep: true }
);

export function useWordPageLayout() {
  function resetWordPageLayout() {
    sharedWordPageLayout.value = { ...DEFAULT_WORD_PAGE_LAYOUT };
  }

  return {
    wordPageLayout: sharedWordPageLayout,
    resetWordPageLayout,
  };
}

export function getPaperDimensionsCm(layout: WordPageLayout): { widthCm: number; heightCm: number } {
  const found =
    PAPER_SIZE_OPTIONS.find((item) => item.value === layout.paperSize) ?? PAPER_SIZE_OPTIONS[0];
  return layout.orientation === 'landscape'
    ? { widthCm: found.heightCm, heightCm: found.widthCm }
    : { widthCm: found.widthCm, heightCm: found.heightCm };
}

export function validateWordPageLayout(layout: WordPageLayout): string | null {
  const { widthCm, heightCm } = getPaperDimensionsCm(layout);
  const printableW = widthCm - layout.marginLeftCm - layout.marginRightCm - layout.gutterCm;
  const printableH = heightCm - layout.marginTopCm - layout.marginBottomCm;
  if (printableW < 3.0) {
    return `可用版心宽度不足（当前 ${printableW.toFixed(2)}cm，至少需保留 3.0cm），请减小左右边距或装订线`;
  }
  if (printableH < 3.0) {
    return `可用版心高度不足（当前 ${printableH.toFixed(2)}cm，至少需保留 3.0cm），请减小上下边距`;
  }
  if (printableW - layout.columnSpacingCm < 2.0) {
    return `两栏净宽不足，请减小栏间距（当前 ${layout.columnSpacingCm.toFixed(2)}cm）`;
  }
  return null;
}

export function formatWordPageLayoutSummary(layout: WordPageLayout): string {
  const paper = layout.paperSize.toUpperCase();
  const orient = layout.orientation === 'landscape' ? '横向' : '纵向';
  const sameMargins =
    layout.marginTopCm === layout.marginBottomCm &&
    layout.marginTopCm === layout.marginLeftCm &&
    layout.marginTopCm === layout.marginRightCm;
  const marginText = sameMargins
    ? `边距 ${layout.marginTopCm}cm`
    : `边距 ${layout.marginTopCm}/${layout.marginBottomCm}/${layout.marginLeftCm}/${layout.marginRightCm}cm`;
  const breakText = layout.sectionBreakMode === 'next_page' ? '下一页分节' : '连续分节';
  return `${paper} ${orient} · ${marginText} · 栏距 ${layout.columnSpacingCm}cm · ${breakText}`;
}

export function buildWordPreviewPageMetrics(layout: WordPageLayout) {
  const { widthCm, heightCm } = getPaperDimensionsCm(layout);
  const pxPerCm = 37.795;
  const sheetMaxWidthPx = Math.round(widthCm * pxPerCm);
  const sheetMinHeightPx = Math.round(heightCm * pxPerCm * 0.48);
  const padTopPct = ((layout.marginTopCm / widthCm) * 100).toFixed(2);
  const padRightPct = ((layout.marginRightCm / widthCm) * 100).toFixed(2);
  const padBottomPct = ((layout.marginBottomCm / widthCm) * 100).toFixed(2);
  const padLeftPct = (((layout.marginLeftCm + layout.gutterCm) / widthCm) * 100).toFixed(2);
  const colGapPx = Math.max(10, Math.round(layout.columnSpacingCm * pxPerCm));
  return {
    widthCm,
    heightCm,
    sheetMaxWidthPx,
    sheetMinHeightPx,
    paddingCss: `${padTopPct}% ${padRightPct}% ${padBottomPct}% ${padLeftPct}%`,
    colGapPx,
  };
}

export function buildWordColumnsCss(layout: WordPageLayout): string {
  const metrics = buildWordPreviewPageMetrics(layout);
  const ruleCss = layout.columnLineBetween ? '1px solid #cbd5e1' : 'none';
  return `
    .tm-word-paper {
      width: 100%;
      max-width: ${metrics.sheetMaxWidthPx}px;
      margin: 0 auto;
      background: #ffffff;
      border: 1px solid #d6deeb;
      border-radius: 6px;
      box-shadow: 0 6px 20px rgba(15, 23, 42, 0.06);
      padding: ${metrics.paddingCss};
      box-sizing: border-box;
    }
    .tm-columns-1 {
      column-count: 1;
    }
    .tm-columns-2 {
      column-count: 2;
      column-gap: ${metrics.colGapPx}px;
      column-rule: ${ruleCss};
      column-fill: balance;
    }
    .tm-columns-2 * {
      max-width: 100% !important;
      box-sizing: border-box;
    }
    .tm-columns-2 img,
    .tm-columns-2 svg,
    .tm-columns-2 figure {
      max-width: 100% !important;
      height: auto !important;
      break-inside: avoid;
      page-break-inside: avoid;
    }
    .tm-columns-2 table {
      width: 100% !important;
      max-width: 100% !important;
      table-layout: fixed;
      word-break: break-word;
      overflow-wrap: anywhere;
      font-size: 11.5px;
      break-inside: avoid;
      page-break-inside: avoid;
    }
    .tm-columns-2 h1,
    .tm-columns-2 h2,
    .tm-columns-2 h3,
    .tm-columns-2 h4 {
      break-after: avoid;
      page-break-after: avoid;
    }
    .tm-columns-2 p {
      orphans: 2;
      widows: 2;
    }
  `;
}
