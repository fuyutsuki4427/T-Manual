import type { BindingMode, RtfSegmentDto, VariableDefDto } from '../types/api';

// Equal values such as 540 can describe unrelated dimensions or speeds.
export function suggestBinding(
  variables: VariableDefDto[],
  selection: { sourceText: string; inferredHeader: string; segmentKind: RtfSegmentDto['kind'] }
): { mode: BindingMode; variableId: number | null } {
  const source = selection.sourceText.trim();
  const header = selection.inferredHeader.trim();
  const exact = selection.segmentKind === 'shape_text' || source.length <= 2 || /^[+−-]?[\d.,]/.test(source);
  const mode = exact ? 'exact_occurrence' : 'global_text';
  const label = header || (exact ? '' : source);
  if (!label) return { mode, variableId: null };

  const named = variables.filter(v => v.label.trim() === label);
  if (header || named.length) {
    return { mode, variableId: named.length === 1 ? named[0].id : null };
  }
  const matching = variables.filter(v => v.defaultValue === selection.sourceText);
  return { mode, variableId: matching.length === 1 ? matching[0].id : null };
}
