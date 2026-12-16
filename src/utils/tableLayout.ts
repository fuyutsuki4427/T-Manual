import type { LayoutBlockDto, RtfSegmentDto, TableCellDto, TableRowDto } from '../types/api';

export interface CellHeaderContext {
  label: string;
  description: string;
}

export interface TableBlockStats {
  rowCount: number;
  colCount: number;
  nonEmptyCellCount: number;
  boundCellCount: number;
}

const INDEX_CODE_RE = /^[A-Z]$/;
const PURE_UNIT_RE =
  /^(mm|cm|m|kg|g|t|kW|kw|HP|hp|PS|kW\s*\(HP\)|r\/min|rpm|km\/h|m\/s|L|l|mL|MPa|kPa|Pa|bar|V|A|Ah|Hz|N·m|N\.m|Nm|°|%|℃)$/i;
const LIKELY_VALUE_RE = /^[≥≤<>±~]?\d/;

/**
 * Normalize multi-line cell text into a single human-readable label.
 * Soft line wraps inside Chinese words (e.g. "前轮\n距 (mm)") are joined without a stray space.
 */
export function normalizeCellLabelText(raw: string): string {
  return raw
    .replace(/([\u4e00-\u9fa5])\s*\r?\n\s*([\u4e00-\u9fa5])/g, '$1$2')
    .replace(/\r?\n+/g, ' ')
    .replace(/\s{2,}/g, ' ')
    .trim();
}

export function getCellText(cell: TableCellDto, segmentMap: Map<number, RtfSegmentDto>): string {
  const parts: string[] = [];
  for (const id of cell.segmentIds) {
    const seg = segmentMap.get(id);
    if (!seg) continue;
    const text = normalizeCellLabelText(seg.text);
    if (text) parts.push(text);
  }
  return parts.join(' ').trim();
}

function isPureIndexCode(text: string): boolean {
  return INDEX_CODE_RE.test(text.trim());
}

function isPureUnit(text: string): boolean {
  return PURE_UNIT_RE.test(text.trim());
}

function isLikelyHeaderText(text: string): boolean {
  const trimmed = text.trim();
  if (!trimmed || trimmed.length > 24) return false;
  if (LIKELY_VALUE_RE.test(trimmed)) return false;
  return true;
}

/**
 * Expand a table's row/colspan cells into a 2D logical grid so vertically merged
 * cells from earlier rows are visible when inspecting left-hand headers of later rows.
 */
function expandTableGrid(rows: TableRowDto[]): {
  grid: (TableCellDto | null)[][];
  colCount: number;
} {
  let colCount = 0;
  for (const row of rows) {
    for (const cell of row.cells) {
      colCount = Math.max(colCount, cell.colIndex + Math.max(1, cell.colSpan));
    }
  }
  if (colCount === 0) {
    return { grid: [], colCount: 0 };
  }

  const grid: (TableCellDto | null)[][] = Array.from({ length: rows.length }, () =>
    Array<TableCellDto | null>(colCount).fill(null)
  );

  for (let r = 0; r < rows.length; r++) {
    for (const cell of rows[r].cells) {
      const cSpan = Math.max(1, cell.colSpan);
      const rSpan = Math.max(1, cell.rowSpan);
      for (let dr = 0; dr < rSpan && r + dr < rows.length; dr++) {
        for (let dc = 0; dc < cSpan && cell.colIndex + dc < colCount; dc++) {
          if (grid[r + dr][cell.colIndex + dc] === null) {
            grid[r + dr][cell.colIndex + dc] = cell;
          }
        }
      }
    }
  }

  return { grid, colCount };
}

/**
 * Infer smart variable naming suggestions for every table cell segment by reading
 * its left-hand row headers (including vertically merged group headers like "轮胎").
 */
export function buildTableCellContextMap(
  layoutBlocks: LayoutBlockDto[] | undefined,
  segmentMap: Map<number, RtfSegmentDto>
): Map<number, CellHeaderContext> {
  const map = new Map<number, CellHeaderContext>();
  if (!layoutBlocks || layoutBlocks.length === 0) return map;

  for (const block of layoutBlocks) {
    if (block.kind !== 'table' || block.rows.length === 0) continue;
    const { grid, colCount } = expandTableGrid(block.rows);
    if (colCount === 0) continue;

    // Detect whether row 0 looks like a genuine column-header row (all non-empty cells are non-numeric labels)
    const row0Cells = block.rows[0]?.cells ?? [];
    const row0Texts = row0Cells.map((c) => getCellText(c, segmentMap)).filter(Boolean);
    const hasTopColumnHeaders =
      block.rows.length >= 2 &&
      row0Texts.length >= 2 &&
      row0Texts.every((t) => isLikelyHeaderText(t) && !isPureIndexCode(t));

    for (let r = 0; r < block.rows.length; r++) {
      for (const cell of block.rows[r].cells) {
        if (cell.segmentIds.length === 0) continue;

        // Gather unique cells strictly to the left of this cell on the same visual row
        const seenLeft = new Set<TableCellDto>();
        const leftTexts: string[] = [];
        for (let c = 0; c < cell.colIndex && c < colCount; c++) {
          const leftCell = grid[r]?.[c];
          if (!leftCell || leftCell === cell || seenLeft.has(leftCell)) continue;
          seenLeft.add(leftCell);
          const text = getCellText(leftCell, segmentMap);
          if (text) leftTexts.push(text);
        }

        const indexTags: string[] = [];
        const unitTags: string[] = [];
        const nameParts: string[] = [];

        for (const text of leftTexts) {
          if (isPureIndexCode(text)) {
            indexTags.push(text);
          } else if (isPureUnit(text)) {
            unitTags.push(text);
          } else {
            nameParts.push(text);
          }
        }

        // Optional column header from row 0 (for multi-column model tables)
        let colHeader = '';
        if (hasTopColumnHeaders && r > 0 && cell.colIndex > 0) {
          const topCell = grid[0]?.[cell.colIndex];
          if (topCell && topCell !== cell) {
            const topText = getCellText(topCell, segmentMap);
            if (topText && !nameParts.includes(topText) && !isPureUnit(topText)) {
              colHeader = topText;
            }
          }
        }

        // Build primary label (concise, readable) and description (full table path)
        let label = '';
        if (nameParts.length > 0) {
          label = nameParts.join(' - ');
          if (colHeader && nameParts.length <= 2 && colCount >= 4) {
            label = `${label} (${colHeader})`;
          }
        } else if (colHeader) {
          label = colHeader;
        } else if (indexTags.length > 0) {
          label = `参数 ${indexTags.join('/')}`;
        }

        if (!label) continue;

        const descParts: string[] = [];
        if (indexTags.length > 0) descParts.push(`图注 ${indexTags.join('/')}`);
        if (nameParts.length > 0) descParts.push(nameParts.join(' · '));
        if (unitTags.length > 0) descParts.push(`单位: ${unitTags.join('/')}`);
        if (colHeader) descParts.push(`列: ${colHeader}`);

        const ctx: CellHeaderContext = {
          label: label.slice(0, 36),
          description: descParts.join(' · ').slice(0, 100),
        };
        for (const segId of cell.segmentIds) {
          if (!map.has(segId)) {
            map.set(segId, ctx);
          }
        }
      }
    }
  }

  return map;
}

export function computeTableStats(
  rows: TableRowDto[],
  highlightedSegmentIds: Set<number>
): TableBlockStats {
  let colCount = 0;
  let nonEmptyCellCount = 0;
  let boundCellCount = 0;
  for (const row of rows) {
    for (const cell of row.cells) {
      colCount = Math.max(colCount, cell.colIndex + Math.max(1, cell.colSpan));
      if (cell.segmentIds.length > 0) {
        nonEmptyCellCount += 1;
        if (cell.segmentIds.some((id) => highlightedSegmentIds.has(id))) {
          boundCellCount += 1;
        }
      }
    }
  }
  return {
    rowCount: rows.length,
    colCount,
    nonEmptyCellCount,
    boundCellCount,
  };
}

/**
 * Find the exact Unicode scalar range [charStart, charEnd) for the trimmed content
 * of a segment, so one-click whole-cell binding excludes accidental leading/trailing spaces.
 */
export function trimmedScalarRange(text: string): {
  charStart: number;
  charEnd: number;
  selectedText: string;
} | null {
  const chars = Array.from(text);
  let start = 0;
  while (start < chars.length && /\s/.test(chars[start])) start += 1;
  let end = chars.length;
  while (end > start && /\s/.test(chars[end - 1])) end -= 1;
  if (end <= start) return null;
  return {
    charStart: start,
    charEnd: end,
    selectedText: chars.slice(start, end).join(''),
  };
}
