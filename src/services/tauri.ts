import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import type {
  AppInfo,
  BackupResult,
  CaptureResult,
  CompactResult,
  CopyResult,
  CreateBindingInput,
  CreateBindingResult,
  CreateNodeInput,
  FragmentDetail,
  FragmentImageDto,
  ManualAssemblyExportResult,
  ManualAssemblyPreviewResult,
  MatchHighlightDto,
  MoveNodeInput,
  NodeSummary,
  ParallelImageDto,
  PresetDto,
  QuickOpenWordResult,
  RenderPreviewResult,
  UpdateBindingInput,
  UpdateBindingResult,
  UpdateNodeInput,
  UpsertVariableInput,
  VariableBindingDto,
  VariableDefDto,
  WordExportResult,
} from '../types/api';

export function formatError(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object') {
    const e = err as { code?: string; message?: string };
    if (e.message) return e.code ? `[${e.code}] ${e.message}` : e.message;
  }
  return String(err);
}

export const api = {
  getAppInfo: () => invoke<AppInfo>('get_app_info'),

  // Nodes
  listNodes: () => invoke<NodeSummary[]>('list_nodes'),
  createNode: (input: CreateNodeInput) => invoke<NodeSummary>('create_node', { input }),
  updateNode: (input: UpdateNodeInput) => invoke<NodeSummary>('update_node', { input }),
  moveNode: (input: MoveNodeInput) => invoke<NodeSummary[]>('move_node', { input }),
  duplicateNode: (id: number, includeChildren: boolean) =>
    invoke<NodeSummary[]>('duplicate_node', { id, includeChildren }),
  deleteNode: (id: number) => invoke<void>('delete_node', { id }),
  renameNodeTag: (oldTag: string, newTag: string) =>
    invoke<NodeSummary[]>('rename_node_tag', { oldTag, newTag }),
  deleteNodeTag: (tag: string) =>
    invoke<NodeSummary[]>('delete_node_tag', { tag }),

  // Fragments & Clipboard
  getFragment: (nodeId: number) => invoke<FragmentDetail | null>('get_fragment', { nodeId }),
  listFragmentImages: (nodeId: number) =>
    invoke<FragmentImageDto[]>('list_fragment_images', { nodeId }),
  listParallelImages: (nodeId: number) =>
    invoke<ParallelImageDto[]>('list_parallel_images', { nodeId }),
  captureParallelImagesFromClipboard: (nodeId: number, note?: string | null) =>
    invoke<ParallelImageDto[]>('capture_parallel_images_from_clipboard', {
      nodeId,
      note: note ?? null,
    }),
  pickParallelImageFiles: async (): Promise<string[]> => {
    const chosen = await open({
      title: '选择要添加到本章并行图片的图片文件',
      multiple: true,
      filters: [
        { name: '图片文件', extensions: ['png', 'jpg', 'jpeg', 'bmp', 'webp', 'gif'] },
      ],
    });
    if (Array.isArray(chosen)) return chosen.filter((p): p is string => typeof p === 'string');
    if (typeof chosen === 'string') return [chosen];
    return [];
  },
  addParallelImagesFromFiles: (nodeId: number, paths: string[]) =>
    invoke<ParallelImageDto[]>('add_parallel_images_from_files', { nodeId, paths }),
  addParallelImageBase64: (nodeId: number, dataBase64: string, note?: string | null) =>
    invoke<ParallelImageDto>('add_parallel_image_base64', {
      nodeId,
      dataBase64,
      note: note ?? null,
    }),
  updateParallelImageNote: (imageId: number, note: string, nodeId?: number | null) =>
    invoke<ParallelImageDto>('update_parallel_image_note', {
      imageId,
      note,
      nodeId: nodeId ?? null,
    }),
  deleteParallelImage: (imageId: number, nodeId?: number | null) =>
    invoke<void>('delete_parallel_image', { imageId, nodeId: nodeId ?? null }),
  copyParallelImageToClipboard: (imageId: number) =>
    invoke<void>('copy_parallel_image_to_clipboard', { imageId }),
  captureFragmentFromClipboard: (nodeId: number) =>
    invoke<CaptureResult>('capture_fragment_from_clipboard', { nodeId }),
  deleteFragment: (nodeId: number) => invoke<void>('delete_fragment', { nodeId }),
  previewRenderedFragment: (
    nodeId: number,
    presetId: number | null,
    overrides: Record<string, string> | null
  ) =>
    invoke<RenderPreviewResult>('preview_rendered_fragment', {
      nodeId,
      presetId,
      overrides,
    }),
  copyRenderedFragmentToClipboard: (
    nodeId: number,
    presetId: number | null,
    overrides: Record<string, string> | null,
    allowUnresolved = false
  ) =>
    invoke<CopyResult>('copy_rendered_fragment_to_clipboard', {
      nodeId,
      presetId,
      overrides,
      allowUnresolved,
    }),
  copyRawFragmentToClipboard: (nodeId: number) =>
    invoke<CopyResult>('copy_raw_fragment_to_clipboard', { nodeId }),
  pickWordSavePath: async (defaultBaseName: string): Promise<string | null> => {
    const safeName =
      defaultBaseName
        .replace(/[\\/:*?"<>|]/g, '_')
        .replace(/\s+/g, ' ')
        .replace(/[. ]+$/g, '')
        .trim() || '说明书成品';
    const chosen = await save({
      title: '导出成品为 Word 文档',
      defaultPath: `${safeName}.docx`,
      filters: [
        { name: 'Word 文档 (*.docx)', extensions: ['docx'] },
        { name: 'RTF 富文本文档 (*.rtf)', extensions: ['rtf'] },
      ],
    });
    return typeof chosen === 'string' ? chosen : null;
  },
  exportRenderedFragmentToWord: (
    nodeId: number,
    presetId: number | null,
    overrides: Record<string, string> | null,
    targetPath: string,
    allowUnresolved = false
  ) =>
    invoke<WordExportResult>('export_rendered_fragment_to_word', {
      nodeId,
      presetId,
      overrides,
      targetPath,
      allowUnresolved,
    }),
  quickOpenFragmentInWord: (
    nodeId: number,
    presetId: number | null,
    overrides: Record<string, string> | null,
    allowUnresolved = false
  ) =>
    invoke<QuickOpenWordResult>('quick_open_fragment_in_word', {
      nodeId,
      presetId,
      overrides,
      allowUnresolved,
    }),

  // Manual Assembly
  previewManualAssembly: (
    nodeIds: number[],
    presetId: number | null,
    overrides: Record<string, string> | null
  ) =>
    invoke<ManualAssemblyPreviewResult>('preview_manual_assembly', {
      nodeIds,
      presetId,
      overrides,
    }),
  pickAssemblyWordSavePath: async (defaultBaseName: string): Promise<string | null> => {
    const safeName =
      defaultBaseName
        .replace(/[\\/:*?"<>|]/g, '_')
        .replace(/\s+/g, ' ')
        .replace(/[. ]+$/g, '')
        .trim() || '整份说明书成品';
    const chosen = await save({
      title: '导出组装后的整份说明书',
      defaultPath: `${safeName}.docx`,
      filters: [
        { name: 'Word 文档 (*.docx)', extensions: ['docx'] },
        { name: 'Word 97-2003 文档 (*.doc)', extensions: ['doc'] },
      ],
    });
    return typeof chosen === 'string' ? chosen : null;
  },
  exportAssembledManualToWord: (
    nodeIds: number[],
    presetId: number | null,
    overrides: Record<string, string> | null,
    targetPath: string,
    allowUnresolved = false
  ) =>
    invoke<ManualAssemblyExportResult>('export_assembled_manual_to_word', {
      nodeIds,
      presetId,
      overrides,
      targetPath,
      allowUnresolved,
    }),

  // Variables & Bindings
  listVariables: () => invoke<VariableDefDto[]>('list_variables'),
  upsertVariable: (input: UpsertVariableInput) =>
    invoke<VariableDefDto>('upsert_variable', { input }),
  updateVariableDescription: (id: number, description: string) =>
    invoke<VariableDefDto>('update_variable_description', { id, description }),
  deleteVariable: (id: number) => invoke<void>('delete_variable', { id }),
  createBinding: (input: CreateBindingInput) =>
    invoke<CreateBindingResult>('create_binding', { input }),
  updateBinding: (input: UpdateBindingInput) =>
    invoke<UpdateBindingResult>('update_binding', { input }),
  deleteBinding: (bindingId: number) => invoke<void>('delete_binding', { bindingId }),
  setFragmentGlobalDecoupled: (nodeId: number, decoupled: boolean) =>
    invoke<FragmentDetail>('set_fragment_global_decoupled', { nodeId, decoupled }),
  setFragmentBindingExcluded: (fragmentId: number, bindingId: number, excluded: boolean) =>
    invoke<void>('set_fragment_binding_excluded', { fragmentId, bindingId, excluded }),
  rebindStaleBinding: (
    bindingId: number,
    segmentId: number,
    charStart: number,
    charEnd: number
  ) =>
    invoke<VariableBindingDto>('rebind_stale_binding', {
      bindingId,
      segmentId,
      charStart,
      charEnd,
    }),
  locateVariableMatches: (
    nodeId: number,
    variableId?: number | null,
    bindingId?: number | null
  ) =>
    invoke<MatchHighlightDto[]>('locate_variable_matches', {
      nodeId,
      variableId: variableId ?? null,
      bindingId: bindingId ?? null,
    }),

  // Presets
  listPresets: () => invoke<PresetDto[]>('list_presets'),
  createPreset: (name: string, description?: string, cloneFromPresetId?: number | null) =>
    invoke<PresetDto>('create_preset', {
      name,
      description: description ?? null,
      cloneFromPresetId: cloneFromPresetId ?? null,
    }),
  updatePreset: (id: number, name: string, description?: string) =>
    invoke<PresetDto>('update_preset', {
      id,
      name,
      description: description ?? null,
    }),
  setPresetValues: (presetId: number, values: Record<string, string>) =>
    invoke<PresetDto>('set_preset_values', { presetId, values }),
  deletePreset: (id: number) => invoke<void>('delete_preset', { id }),

  // Backup / Restore
  pickBackupSavePath: async (): Promise<string | null> => {
    const today = new Date().toISOString().slice(0, 10);
    const chosen = await save({
      title: '导出 T-Manual 模板库备份包',
      defaultPath: `T-Manual-backup-${today}.zip`,
      filters: [{ name: 'ZIP 备份包', extensions: ['zip'] }],
    });
    return typeof chosen === 'string' ? chosen : null;
  },
  pickBackupOpenPath: async (): Promise<string | null> => {
    const chosen = await open({
      title: '选择要导入的 T-Manual 备份包 (.zip)',
      multiple: false,
      filters: [{ name: 'ZIP 备份包', extensions: ['zip'] }],
    });
    return typeof chosen === 'string' ? chosen : null;
  },
  exportBackupZip: (targetPath: string) =>
    invoke<BackupResult>('export_backup_zip', { targetPath }),
  importBackupZip: (zipPath: string) =>
    invoke<BackupResult>('import_backup_zip', { zipPath }),
  compactDatabase: () => invoke<CompactResult>('compact_database'),
};
