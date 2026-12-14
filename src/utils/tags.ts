const TAG_PALETTES = [
  {
    inactive: 'bg-blue-50 text-blue-700 ring-blue-200/80 hover:bg-blue-100',
    active: 'bg-blue-600 text-white ring-blue-600 hover:bg-blue-700',
  },
  {
    inactive: 'bg-emerald-50 text-emerald-700 ring-emerald-200/80 hover:bg-emerald-100',
    active: 'bg-emerald-600 text-white ring-emerald-600 hover:bg-emerald-700',
  },
  {
    inactive: 'bg-violet-50 text-violet-700 ring-violet-200/80 hover:bg-violet-100',
    active: 'bg-violet-600 text-white ring-violet-600 hover:bg-violet-700',
  },
  {
    inactive: 'bg-amber-50 text-amber-800 ring-amber-200/80 hover:bg-amber-100',
    active: 'bg-amber-600 text-white ring-amber-600 hover:bg-amber-700',
  },
  {
    inactive: 'bg-rose-50 text-rose-700 ring-rose-200/80 hover:bg-rose-100',
    active: 'bg-rose-600 text-white ring-rose-600 hover:bg-rose-700',
  },
  {
    inactive: 'bg-cyan-50 text-cyan-800 ring-cyan-200/80 hover:bg-cyan-100',
    active: 'bg-cyan-600 text-white ring-cyan-600 hover:bg-cyan-700',
  },
  {
    inactive: 'bg-indigo-50 text-indigo-700 ring-indigo-200/80 hover:bg-indigo-100',
    active: 'bg-indigo-600 text-white ring-indigo-600 hover:bg-indigo-700',
  },
  {
    inactive: 'bg-teal-50 text-teal-700 ring-teal-200/80 hover:bg-teal-100',
    active: 'bg-teal-600 text-white ring-teal-600 hover:bg-teal-700',
  },
] as const;

export function normalizeTags(tags: string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of tags) {
    const clean = raw.trim();
    if (!clean || seen.has(clean)) continue;
    seen.add(clean);
    out.push(clean);
  }
  return out;
}

export function parseTagInput(raw: string): string[] {
  return normalizeTags(raw.split(/[,，;；\r\n]+/));
}

export function tagBadgeStyle(tag: string, active = false): string {
  let hash = 2166136261;
  for (let i = 0; i < tag.length; i++) {
    hash ^= tag.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  const palette = TAG_PALETTES[Math.abs(hash) % TAG_PALETTES.length];
  return active ? palette.active : palette.inactive;
}
