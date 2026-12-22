export type PlatformColor =
  | 'blue'
  | 'indigo'
  | 'violet'
  | 'emerald'
  | 'teal'
  | 'amber'
  | 'rose'
  | 'slate';

export interface PlatformTheme {
  id: PlatformColor;
  label: string;
  swatch: string;
  dot: string;
  cardBorder: string;
  cardBorderActive: string;
  headerBg: string;
  headerHover: string;
  iconTile: string;
  titleText: string;
  codeBadge: string;
  countBadge: string;
  pillActive: string;
  pillIdle: string;
  dropRing: string;
  softSurface: string;
  accentBar: string;
}

export const PLATFORM_COLOR_LIST: PlatformColor[] = [
  'blue',
  'indigo',
  'violet',
  'emerald',
  'teal',
  'amber',
  'rose',
  'slate',
];

export const PLATFORM_THEMES: Record<PlatformColor, PlatformTheme> = {
  blue: {
    id: 'blue',
    label: '科技蓝',
    swatch: 'bg-blue-500 ring-blue-300',
    dot: 'bg-blue-500',
    cardBorder: 'border-blue-200/80',
    cardBorderActive: 'border-blue-400 shadow-xs shadow-blue-100/80',
    headerBg: 'bg-gradient-to-r from-blue-50/90 via-sky-50/60 to-white',
    headerHover: 'hover:from-blue-100/70 hover:via-sky-50/80 hover:to-blue-50/30',
    iconTile: 'bg-blue-600 text-white shadow-2xs shadow-blue-600/25',
    titleText: 'text-slate-900',
    codeBadge: 'bg-blue-100/90 text-blue-700 ring-blue-200/80',
    countBadge: 'bg-white/90 text-blue-700 ring-blue-200/80',
    pillActive: 'border-blue-600 bg-blue-600 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-blue-300 hover:bg-blue-50/50',
    dropRing: 'border-blue-500 bg-blue-50/70 ring-2 ring-blue-300/70',
    softSurface: 'bg-blue-50/50 text-blue-700 ring-blue-200/80',
    accentBar: 'bg-blue-500',
  },
  indigo: {
    id: 'indigo',
    label: '深靛蓝',
    swatch: 'bg-indigo-500 ring-indigo-300',
    dot: 'bg-indigo-500',
    cardBorder: 'border-indigo-200/80',
    cardBorderActive: 'border-indigo-400 shadow-xs shadow-indigo-100/80',
    headerBg: 'bg-gradient-to-r from-indigo-50/90 via-blue-50/50 to-white',
    headerHover: 'hover:from-indigo-100/70 hover:via-indigo-50/80 hover:to-indigo-50/30',
    iconTile: 'bg-indigo-600 text-white shadow-2xs shadow-indigo-600/25',
    titleText: 'text-slate-900',
    codeBadge: 'bg-indigo-100/90 text-indigo-700 ring-indigo-200/80',
    countBadge: 'bg-white/90 text-indigo-700 ring-indigo-200/80',
    pillActive: 'border-indigo-600 bg-indigo-600 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-indigo-300 hover:bg-indigo-50/50',
    dropRing: 'border-indigo-500 bg-indigo-50/70 ring-2 ring-indigo-300/70',
    softSurface: 'bg-indigo-50/50 text-indigo-700 ring-indigo-200/80',
    accentBar: 'bg-indigo-500',
  },
  violet: {
    id: 'violet',
    label: '紫罗兰',
    swatch: 'bg-violet-500 ring-violet-300',
    dot: 'bg-violet-500',
    cardBorder: 'border-violet-200/80',
    cardBorderActive: 'border-violet-400 shadow-xs shadow-violet-100/80',
    headerBg: 'bg-gradient-to-r from-violet-50/90 via-purple-50/50 to-white',
    headerHover: 'hover:from-violet-100/70 hover:via-purple-50/80 hover:to-violet-50/30',
    iconTile: 'bg-violet-600 text-white shadow-2xs shadow-violet-600/25',
    titleText: 'text-slate-900',
    codeBadge: 'bg-violet-100/90 text-violet-700 ring-violet-200/80',
    countBadge: 'bg-white/90 text-violet-700 ring-violet-200/80',
    pillActive: 'border-violet-600 bg-violet-600 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-violet-300 hover:bg-violet-50/50',
    dropRing: 'border-violet-500 bg-violet-50/70 ring-2 ring-violet-300/70',
    softSurface: 'bg-violet-50/50 text-violet-700 ring-violet-200/80',
    accentBar: 'bg-violet-500',
  },
  emerald: {
    id: 'emerald',
    label: '翡翠绿',
    swatch: 'bg-emerald-500 ring-emerald-300',
    dot: 'bg-emerald-500',
    cardBorder: 'border-emerald-200/80',
    cardBorderActive: 'border-emerald-400 shadow-xs shadow-emerald-100/80',
    headerBg: 'bg-gradient-to-r from-emerald-50/90 via-teal-50/50 to-white',
    headerHover: 'hover:from-emerald-100/70 hover:via-emerald-50/80 hover:to-emerald-50/30',
    iconTile: 'bg-emerald-600 text-white shadow-2xs shadow-emerald-600/25',
    titleText: 'text-slate-900',
    codeBadge: 'bg-emerald-100/90 text-emerald-700 ring-emerald-200/80',
    countBadge: 'bg-white/90 text-emerald-700 ring-emerald-200/80',
    pillActive: 'border-emerald-600 bg-emerald-600 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-emerald-300 hover:bg-emerald-50/50',
    dropRing: 'border-emerald-500 bg-emerald-50/70 ring-2 ring-emerald-300/70',
    softSurface: 'bg-emerald-50/50 text-emerald-700 ring-emerald-200/80',
    accentBar: 'bg-emerald-500',
  },
  teal: {
    id: 'teal',
    label: '青瓷绿',
    swatch: 'bg-teal-500 ring-teal-300',
    dot: 'bg-teal-500',
    cardBorder: 'border-teal-200/80',
    cardBorderActive: 'border-teal-400 shadow-xs shadow-teal-100/80',
    headerBg: 'bg-gradient-to-r from-teal-50/90 via-cyan-50/50 to-white',
    headerHover: 'hover:from-teal-100/70 hover:via-cyan-50/80 hover:to-teal-50/30',
    iconTile: 'bg-teal-600 text-white shadow-2xs shadow-teal-600/25',
    titleText: 'text-slate-900',
    codeBadge: 'bg-teal-100/90 text-teal-700 ring-teal-200/80',
    countBadge: 'bg-white/90 text-teal-700 ring-teal-200/80',
    pillActive: 'border-teal-600 bg-teal-600 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-teal-300 hover:bg-teal-50/50',
    dropRing: 'border-teal-500 bg-teal-50/70 ring-2 ring-teal-300/70',
    softSurface: 'bg-teal-50/50 text-teal-700 ring-teal-200/80',
    accentBar: 'bg-teal-500',
  },
  amber: {
    id: 'amber',
    label: '琥珀金',
    swatch: 'bg-amber-500 ring-amber-300',
    dot: 'bg-amber-500',
    cardBorder: 'border-amber-200/90',
    cardBorderActive: 'border-amber-400 shadow-xs shadow-amber-100/80',
    headerBg: 'bg-gradient-to-r from-amber-50/90 via-orange-50/45 to-white',
    headerHover: 'hover:from-amber-100/70 hover:via-amber-50/80 hover:to-amber-50/30',
    iconTile: 'bg-amber-500 text-white shadow-2xs shadow-amber-500/25',
    titleText: 'text-slate-900',
    codeBadge: 'bg-amber-100/90 text-amber-800 ring-amber-200/90',
    countBadge: 'bg-white/90 text-amber-800 ring-amber-200/90',
    pillActive: 'border-amber-500 bg-amber-500 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-amber-300 hover:bg-amber-50/50',
    dropRing: 'border-amber-500 bg-amber-50/70 ring-2 ring-amber-300/70',
    softSurface: 'bg-amber-50/60 text-amber-800 ring-amber-200/80',
    accentBar: 'bg-amber-500',
  },
  rose: {
    id: 'rose',
    label: '珊瑚红',
    swatch: 'bg-rose-500 ring-rose-300',
    dot: 'bg-rose-500',
    cardBorder: 'border-rose-200/80',
    cardBorderActive: 'border-rose-400 shadow-xs shadow-rose-100/80',
    headerBg: 'bg-gradient-to-r from-rose-50/90 via-pink-50/45 to-white',
    headerHover: 'hover:from-rose-100/70 hover:via-rose-50/80 hover:to-rose-50/30',
    iconTile: 'bg-rose-600 text-white shadow-2xs shadow-rose-600/25',
    titleText: 'text-slate-900',
    codeBadge: 'bg-rose-100/90 text-rose-700 ring-rose-200/80',
    countBadge: 'bg-white/90 text-rose-700 ring-rose-200/80',
    pillActive: 'border-rose-600 bg-rose-600 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-rose-300 hover:bg-rose-50/50',
    dropRing: 'border-rose-500 bg-rose-50/70 ring-2 ring-rose-300/70',
    softSurface: 'bg-rose-50/50 text-rose-700 ring-rose-200/80',
    accentBar: 'bg-rose-500',
  },
  slate: {
    id: 'slate',
    label: '钛岩灰',
    swatch: 'bg-slate-600 ring-slate-300',
    dot: 'bg-slate-500',
    cardBorder: 'border-slate-200/90',
    cardBorderActive: 'border-slate-400 shadow-xs shadow-slate-200/70',
    headerBg: 'bg-gradient-to-r from-slate-100/90 via-slate-50/70 to-white',
    headerHover: 'hover:from-slate-200/70 hover:via-slate-100/80 hover:to-slate-50/40',
    iconTile: 'bg-slate-700 text-white shadow-2xs shadow-slate-700/20',
    titleText: 'text-slate-900',
    codeBadge: 'bg-slate-200/80 text-slate-700 ring-slate-300/80',
    countBadge: 'bg-white/90 text-slate-700 ring-slate-200/90',
    pillActive: 'border-slate-700 bg-slate-700 text-white shadow-2xs',
    pillIdle: 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-100/70',
    dropRing: 'border-slate-500 bg-slate-100/80 ring-2 ring-slate-300/80',
    softSurface: 'bg-slate-100 text-slate-700 ring-slate-200/90',
    accentBar: 'bg-slate-600',
  },
};

export function normalizePlatformColor(color?: string | null): PlatformColor {
  const key = (color ?? '').trim().toLowerCase() as PlatformColor;
  return key in PLATFORM_THEMES ? key : 'blue';
}

export function getPlatformTheme(color?: string | null): PlatformTheme {
  return PLATFORM_THEMES[normalizePlatformColor(color)];
}
