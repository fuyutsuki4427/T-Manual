import { workspaceTargetKey } from '../utils/capture.ts';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import type {
  AppInfo,
  BackupResult,
  BatchCreateNodesInput,
  BatchCreateNodesResult,
  BatchUpdateCaptureItemsInput,
  CaptureItemPreviewDto,
  CaptureResult,
  CommitCaptureResult,
  CommitCaptureSessionInput,
  CompactResult,
  ContinuousCaptureStateDto,
  CopyResult,
  CreateBindingInput,
  CreateBindingResult,
  CreateNodeFromGapNoteResult,
  CreateNodeInput,
  CreatePlatformInput,
  DeletePlatformInput,
  ExportPreassemblyFromMasterInput,
  FragmentDetail,
  FragmentImageDto,
  LanguageDto,
  ManualAssemblyExportResult,
  ManualAssemblyPreviewResult,
  MatchHighlightDto,
  MoveNodeInput,
  NodeSummary,
  ParallelImageDto,
  PlatformDto,
  PmPreassemblyDraft,
  PreassemblyExportResult,
  PreassemblyNodeTaskMutationResult,
  PreassemblyNoteMutationResult,
  PreassemblyPackageInspection,
  PreassemblyWorkspaceState,
  PreassemblyWorkspaceSummary,
  PresetDto,
  QuickOpenWordResult,
  RenderPreviewResult,
  ReorderPlatformsInput,
  TocParseOptions,
  TocParseResult,
  UpdateBindingInput,
  UpdateBindingResult,
  UpdateCaptureItemInput,
  UpdateNodeInput,
  UpdatePlatformInput,
  UpdatePreassemblyMetaInput,
  UpsertLanguageInput,
  UpsertPreassemblyNoteInput,
  UpsertVariableInput,
  VariableBindingDto,
  VariableDefDto,
  WordExportResult,
  WorkspaceTarget,
  WordPageLayout,
} from '../types/api';

export function formatError(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object') {
    const e = err as { code?: string; message?: string };
    if (e.message) return e.code ? `[${e.code}] ${e.message}` : e.message;
  }
  return String(err);
}

export const MASTER_TARGET: WorkspaceTarget = { kind: 'master' };

function sanitizeFileName(raw: string, fallback: string): string {
  return (
    raw
      .replace(/[\\/:*?"<>|]/g, '_')
      .replace(/\s+/g, ' ')
      .replace(/[. ]+$/g, '')
      .trim() || fallback
  );
}

export function createWorkspaceApi(target: WorkspaceTarget) {
  const cacheKey = workspaceTargetKey(target);

  return {
    target,
    cacheKey,

    // Languages
    listLanguages: () => invoke<LanguageDto[]>('list_languages', { target }),
    upsertLanguage: (input: UpsertLanguageInput) =>
      invoke<LanguageDto[]>('upsert_language', { target, input }),
    deleteLanguage: (code: string) =>
      invoke<LanguageDto[]>('delete_language', { target, code }),

    // Platforms
    listPlatforms: () => invoke<PlatformDto[]>('list_platforms', { target }),
    createPlatform: (input: CreatePlatformInput) =>
      invoke<PlatformDto>('create_platform', { target, input }),
    updatePlatform: (input: UpdatePlatformInput) =>
      invoke<PlatformDto>('update_platform', { target, input }),
    reorderPlatforms: (input: ReorderPlatformsInput) =>
      invoke<PlatformDto[]>('reorder_platforms', { target, input }),
    deletePlatform: (input: DeletePlatformInput) =>
      invoke<PlatformDto[]>('delete_platform', { target, input }),

    // Nodes
    listNodes: (lang?: string | null) =>
      invoke<NodeSummary[]>('list_nodes', { target, lang: lang ?? null }),
    createNode: (input: CreateNodeInput) =>
      invoke<NodeSummary>('create_node', { target, input }),
    batchCreateNodes: (input: BatchCreateNodesInput) =>
      invoke<BatchCreateNodesResult>('batch_create_nodes', { target, input }),
    updateNode: (input: UpdateNodeInput) =>
      invoke<NodeSummary>('update_node', { target, input }),
    moveNode: (input: MoveNodeInput) =>
      invoke<NodeSummary[]>('move_node', { target, input }),
    duplicateNode: (id: number, includeChildren: boolean) =>
      invoke<NodeSummary[]>('duplicate_node', { target, id, includeChildren }),
    deleteNode: (id: number) => invoke<void>('delete_node', { target, id }),
    renameNodeTag: (oldTag: string, newTag: string) =>
      invoke<NodeSummary[]>('rename_node_tag', { target, oldTag, newTag }),
    deleteNodeTag: (tag: string) =>
      invoke<NodeSummary[]>('delete_node_tag', { target, tag }),

    // Fragments & Clipboard
    getFragment: (nodeId: number, lang?: string | null) =>
      invoke<FragmentDetail | null>('get_fragment', { target, nodeId, lang: lang ?? null }),
    listFragmentImages: (nodeId: number, lang?: string | null) =>
      invoke<FragmentImageDto[]>('list_fragment_images', { target, nodeId, lang: lang ?? null }),
    copyFragmentToLang: (nodeId: number, fromLang: string, toLang: string) =>
      invoke<FragmentDetail>('copy_fragment_to_lang', { target, nodeId, fromLang, toLang }),
    listParallelImages: (nodeId: number) =>
      invoke<ParallelImageDto[]>('list_parallel_images', { target, nodeId }),
    captureParallelImagesFromClipboard: (nodeId: number, note?: string | null) =>
      invoke<ParallelImageDto[]>('capture_parallel_images_from_clipboard', {
        target,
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
      invoke<ParallelImageDto[]>('add_parallel_images_from_files', {
        target,
        nodeId,
        paths,
      }),
    addParallelImageBase64: (nodeId: number, dataBase64: string, note?: string | null) =>
      invoke<ParallelImageDto>('add_parallel_image_base64', {
        target,
        nodeId,
        dataBase64,
        note: note ?? null,
      }),
    updateParallelImageNote: (imageId: number, note: string, nodeId?: number | null) =>
      invoke<ParallelImageDto>('update_parallel_image_note', {
        target,
        imageId,
        note,
        nodeId: nodeId ?? null,
      }),
    deleteParallelImage: (imageId: number, nodeId?: number | null) =>
      invoke<void>('delete_parallel_image', {
        target,
        imageId,
        nodeId: nodeId ?? null,
      }),
    copyParallelImageToClipboard: (imageId: number) =>
      invoke<void>('copy_parallel_image_to_clipboard', { target, imageId }),
    captureFragmentFromClipboard: (nodeId: number, lang?: string | null) =>
      invoke<CaptureResult>('capture_fragment_from_clipboard', {
        target,
        nodeId,
        lang: lang ?? null,
      }),
    deleteFragment: (nodeId: number, lang?: string | null) =>
      invoke<void>('delete_fragment', { target, nodeId, lang: lang ?? null }),
    previewRenderedFragment: (
      nodeId: number,
      presetId: number | null,
      overrides: Record<string, string> | null,
      lang?: string | null
    ) =>
      invoke<RenderPreviewResult>('preview_rendered_fragment', {
        target,
        nodeId,
        lang: lang ?? null,
        presetId,
        overrides,
      }),
    copyRenderedFragmentToClipboard: (
      nodeId: number,
      presetId: number | null,
      overrides: Record<string, string> | null,
      allowUnresolved = false,
      lang?: string | null
    ) =>
      invoke<CopyResult>('copy_rendered_fragment_to_clipboard', {
        target,
        nodeId,
        lang: lang ?? null,
        presetId,
        overrides,
        allowUnresolved,
      }),
    copyRawFragmentToClipboard: (nodeId: number, lang?: string | null) =>
      invoke<CopyResult>('copy_raw_fragment_to_clipboard', {
        target,
        nodeId,
        lang: lang ?? null,
      }),
    pickWordSavePath: async (defaultBaseName: string): Promise<string | null> => {
      const safeName = sanitizeFileName(defaultBaseName, '说明书成品');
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
      allowUnresolved = false,
      lang?: string | null,
      pageLayout?: WordPageLayout | null
    ) =>
      invoke<WordExportResult>('export_rendered_fragment_to_word', {
        target,
        nodeId,
        lang: lang ?? null,
        presetId,
        overrides,
        targetPath,
        allowUnresolved,
        pageLayout: pageLayout ?? null,
      }),
    quickOpenFragmentInWord: (
      nodeId: number,
      presetId: number | null,
      overrides: Record<string, string> | null,
      allowUnresolved = false,
      lang?: string | null,
      pageLayout?: WordPageLayout | null
    ) =>
      invoke<QuickOpenWordResult>('quick_open_fragment_in_word', {
        target,
        nodeId,
        lang: lang ?? null,
        presetId,
        overrides,
        allowUnresolved,
        pageLayout: pageLayout ?? null,
      }),

    // Manual Assembly
    previewManualAssembly: (
      nodeIds: number[],
      presetId: number | null,
      overrides: Record<string, string> | null,
      lang?: string | null,
      fallbackToDefaultLang = false
    ) =>
      invoke<ManualAssemblyPreviewResult>('preview_manual_assembly', {
        target,
        nodeIds,
        lang: lang ?? null,
        fallbackToDefaultLang,
        presetId,
        overrides,
      }),
    pickAssemblyWordSavePath: async (defaultBaseName: string): Promise<string | null> => {
      const safeName = sanitizeFileName(defaultBaseName, '整份说明书成品');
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
      allowUnresolved = false,
      lang?: string | null,
      fallbackToDefaultLang = false,
      pageLayout?: WordPageLayout | null
    ) =>
      invoke<ManualAssemblyExportResult>('export_assembled_manual_to_word', {
        target,
        nodeIds,
        lang: lang ?? null,
        fallbackToDefaultLang,
        presetId,
        overrides,
        targetPath,
        allowUnresolved,
        pageLayout: pageLayout ?? null,
      }),

    // Variables & Bindings
    listVariables: () => invoke<VariableDefDto[]>('list_variables', { target }),
    upsertVariable: (input: UpsertVariableInput) =>
      invoke<VariableDefDto>('upsert_variable', { target, input }),
    updateVariableDescription: (id: number, description: string) =>
      invoke<VariableDefDto>('update_variable_description', { target, id, description }),
    deleteVariable: (id: number) => invoke<void>('delete_variable', { target, id }),
    createBinding: (input: CreateBindingInput) =>
      invoke<CreateBindingResult>('create_binding', { target, input }),
    updateBinding: (input: UpdateBindingInput) =>
      invoke<UpdateBindingResult>('update_binding', { target, input }),
    deleteBinding: (bindingId: number) =>
      invoke<void>('delete_binding', { target, bindingId }),
    setFragmentGlobalDecoupled: (nodeId: number, decoupled: boolean, lang?: string | null) =>
      invoke<FragmentDetail>('set_fragment_global_decoupled', {
        target,
        nodeId,
        lang: lang ?? null,
        decoupled,
      }),
    setFragmentBindingExcluded: (fragmentId: number, bindingId: number, excluded: boolean) =>
      invoke<void>('set_fragment_binding_excluded', {
        target,
        fragmentId,
        bindingId,
        excluded,
      }),
    rebindStaleBinding: (
      bindingId: number,
      segmentId: number,
      charStart: number,
      charEnd: number,
      expectedContentHash: string
    ) =>
      invoke<VariableBindingDto>('rebind_stale_binding', {
        target,
        bindingId,
        segmentId,
        charStart,
        charEnd,
        expectedContentHash,
      }),
    locateVariableMatches: (
      nodeId: number,
      variableId?: number | null,
      bindingId?: number | null,
      lang?: string | null
    ) =>
      invoke<MatchHighlightDto[]>('locate_variable_matches', {
        target,
        nodeId,
        lang: lang ?? null,
        variableId: variableId ?? null,
        bindingId: bindingId ?? null,
      }),

    // Presets
    listPresets: () => invoke<PresetDto[]>('list_presets', { target }),
    createPreset: (name: string, description?: string, cloneFromPresetId?: number | null) =>
      invoke<PresetDto>('create_preset', {
        target,
        name,
        description: description ?? null,
        cloneFromPresetId: cloneFromPresetId ?? null,
      }),
    updatePreset: (id: number, name: string, description?: string) =>
      invoke<PresetDto>('update_preset', {
        target,
        id,
        name,
        description: description ?? null,
      }),
    patchPresetValues: (presetId: number, values: Record<string, string>) =>
      invoke<PresetDto>('patch_preset_values', { target, presetId, values }),
    setPresetValues: (presetId: number, values: Record<string, string>) =>
      invoke<PresetDto>('set_preset_values', { target, presetId, values }),
    deletePreset: (id: number) => invoke<void>('delete_preset', { target, id }),
  };
}

export type WorkspaceApi = ReturnType<typeof createWorkspaceApi>;

export const masterWorkspaceApi = createWorkspaceApi(MASTER_TARGET);

export const preassemblyApi = {
  pickPreassemblySavePath: async (defaultBaseName: string): Promise<string | null> => {
    const safeName = sanitizeFileName(defaultBaseName, '说明书预组包');
    const chosen = await save({
      title: '保存说明书预组文件 (.tmpre)',
      defaultPath: `${safeName}.tmpre`,
      filters: [{ name: 'T-Manual 说明书预组文件 (*.tmpre)', extensions: ['tmpre'] }],
    });
    return typeof chosen === 'string' ? chosen : null;
  },
  pickPreassemblyOpenPath: async (): Promise<string | null> => {
    const chosen = await open({
      title: '接收 / 打开说明书预组文件 (.tmpre)',
      multiple: false,
      filters: [{ name: 'T-Manual 说明书预组文件 (*.tmpre)', extensions: ['tmpre'] }],
    });
    return typeof chosen === 'string' ? chosen : null;
  },
  savePmDraft: (draft: PmPreassemblyDraft) =>
    invoke<PmPreassemblyDraft>('save_pm_preassembly_draft', { draft }),
  loadPmDraft: () => invoke<PmPreassemblyDraft | null>('load_pm_preassembly_draft'),
  clearPmDraft: () => invoke<void>('clear_pm_preassembly_draft'),
  exportFromMaster: (input: ExportPreassemblyFromMasterInput) =>
    invoke<PreassemblyExportResult>('export_preassembly_from_master', { input }),
  inspectPackage: (filePath: string) =>
    invoke<PreassemblyPackageInspection>('inspect_preassembly_package', { filePath }),
  importPackage: (filePath: string, forceNewCopy = false) =>
    invoke<PreassemblyWorkspaceSummary>('import_preassembly_package', {
      filePath,
      forceNewCopy,
    }),
  listWorkspaces: () =>
    invoke<PreassemblyWorkspaceSummary[]>('list_preassembly_workspaces'),
  getWorkspaceState: (
    workspaceId: string,
    options: { lang?: string; includeNodes?: boolean; touchOpened?: boolean } = {}
  ) => invoke<PreassemblyWorkspaceState>('get_preassembly_workspace_state', { workspaceId, ...options }),
  updateMeta: (workspaceId: string, input: UpdatePreassemblyMetaInput) =>
    invoke<PreassemblyWorkspaceSummary>('update_preassembly_meta', { workspaceId, input }),
  setOverrides: (workspaceId: string, overrides: Record<string, string>) =>
    invoke<PreassemblyWorkspaceSummary>('set_preassembly_overrides', {
      workspaceId,
      overrides,
    }),
  upsertNote: (workspaceId: string, input: UpsertPreassemblyNoteInput) =>
    invoke<PreassemblyNoteMutationResult>('upsert_preassembly_note', {
      workspaceId,
      input,
    }),
  deleteNote: (workspaceId: string, noteId: string) =>
    invoke<PreassemblyWorkspaceSummary>('delete_preassembly_note', {
      workspaceId,
      noteId,
    }),
  createNodeFromGapNote: (workspaceId: string, noteId: string, title: string) =>
    invoke<CreateNodeFromGapNoteResult>('create_node_from_gap_note', {
      workspaceId,
      noteId,
      title,
    }),
  setNodeTask: (
    workspaceId: string,
    nodeId: number,
    included?: boolean | null,
    status?: 'pending' | 'done' | null
  ) =>
    invoke<PreassemblyNodeTaskMutationResult>('set_preassembly_node_task', {
      workspaceId,
      nodeId,
      included: included ?? null,
      status: status ?? null,
    }),
  exportWorkspace: (workspaceId: string, targetPath?: string | null) =>
    invoke<PreassemblyExportResult>('export_preassembly_workspace', {
      workspaceId,
      targetPath: targetPath ?? null,
    }),
  deleteWorkspace: (workspaceId: string) =>
    invoke<void>('delete_preassembly_workspace', { workspaceId }),
};

export const api = {
  ...masterWorkspaceApi,
  getAppInfo: () => invoke<AppInfo>('get_app_info'),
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

export const continuousCaptureApi = {
  getState: (target: WorkspaceTarget) =>
    invoke<ContinuousCaptureStateDto>('get_continuous_capture_state', { target }),
  start: (target: WorkspaceTarget, captureImages?: boolean | null, openFloating?: boolean | null) =>
    invoke<ContinuousCaptureStateDto>('start_continuous_capture', {
      target,
      captureImages: captureImages ?? null,
      openFloating: openFloating ?? null,
    }),
  pause: () => invoke<ContinuousCaptureStateDto>('pause_continuous_capture'),
  resume: () => invoke<ContinuousCaptureStateDto>('resume_continuous_capture'),
  stop: (opts?: { closeFloating?: boolean; focusMain?: boolean; openWorkbench?: boolean }) =>
    invoke<ContinuousCaptureStateDto>('stop_continuous_capture', {
      closeFloating: opts?.closeFloating ?? null,
      focusMain: opts?.focusMain ?? null,
      openWorkbench: opts?.openWorkbench ?? null,
    }),
  setOptions: (captureImages: boolean) =>
    invoke<ContinuousCaptureStateDto>('set_continuous_capture_options', { captureImages }),
  toggleFloatingWindow: (open: boolean) =>
    invoke<ContinuousCaptureStateDto>('toggle_capture_floating_window', { open }),
  undoLast: () => invoke<ContinuousCaptureStateDto>('undo_last_capture_item'),
  deleteItems: (ids: string[]) =>
    invoke<ContinuousCaptureStateDto>('delete_capture_items', { ids }),
  clearSession: () => invoke<ContinuousCaptureStateDto>('clear_capture_session'),
  updateItem: (input: UpdateCaptureItemInput) =>
    invoke<ContinuousCaptureStateDto>('update_capture_item', { input }),
  batchUpdateItems: (input: BatchUpdateCaptureItemsInput) =>
    invoke<ContinuousCaptureStateDto>('batch_update_capture_items', { input }),
  reorderItems: (ids: string[]) =>
    invoke<ContinuousCaptureStateDto>('reorder_capture_items', { ids }),
  autoInferHierarchy: () =>
    invoke<ContinuousCaptureStateDto>('auto_infer_capture_hierarchy'),
  getItemPreview: (id: string) =>
    invoke<CaptureItemPreviewDto>('get_capture_item_preview', { id }),
  commitSession: (input: CommitCaptureSessionInput) =>
    invoke<CommitCaptureResult>('commit_capture_session', { input }),
  onUpdated: (handler: (state: ContinuousCaptureStateDto) => void): Promise<UnlistenFn> =>
    listen<ContinuousCaptureStateDto>('continuous-capture://updated', (event) => {
      handler(event.payload);
    }),
  onOpenWorkbench: (handler: (state: ContinuousCaptureStateDto) => void): Promise<UnlistenFn> =>
    listen<ContinuousCaptureStateDto>('continuous-capture://open-workbench', (event) => {
      handler(event.payload);
    }),
};

export const tocImportApi = {
  readClipboardText: () => invoke<string>('read_clipboard_text'),
  parseOutline: (rawText: string, options?: TocParseOptions) =>
    invoke<TocParseResult>('parse_toc_outline', {
      rawText,
      options: options ?? null,
    }),
  batchCreateNodes: (target: WorkspaceTarget, input: BatchCreateNodesInput) =>
    invoke<BatchCreateNodesResult>('batch_create_nodes', { target, input }),
};
