import { computed, inject, provide, type ComputedRef, type InjectionKey } from 'vue';
import { masterWorkspaceApi, type WorkspaceApi } from '../services/tauri';

export const WORKSPACE_API_KEY: InjectionKey<ComputedRef<WorkspaceApi>> =
  Symbol('tmanual-workspace-api');

export function provideWorkspaceApi(apiRef: ComputedRef<WorkspaceApi>) {
  provide(WORKSPACE_API_KEY, apiRef);
}

export function useWorkspaceApi(): ComputedRef<WorkspaceApi> {
  return inject(
    WORKSPACE_API_KEY,
    computed(() => masterWorkspaceApi)
  );
}
