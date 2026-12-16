<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { formatError, preassemblyApi } from '../../services/tauri';
import type { PreassemblyPackageInspection, PreassemblyWorkspaceSummary } from '../../types/api';
import PreassemblyHomeView from './PreassemblyHomeView.vue';
import ConfirmModal from '../ConfirmModal.vue';

const emit = defineEmits<{
  open: [id: string];
  create: [];
  error: [message: string];
}>();
const projects = ref<PreassemblyWorkspaceSummary[]>([]);
const inspection = ref<PreassemblyPackageInspection | null>(null);
const removing = ref<PreassemblyWorkspaceSummary | null>(null);
const loading = ref(false);
const importing = ref(false);

async function refresh() {
  if (loading.value) return;
  loading.value = true;
  try {
    projects.value = await preassemblyApi.listWorkspaces();
  } catch (err) {
    emit('error', formatError(err));
  } finally {
    loading.value = false;
  }
}

async function receive(copy = false) {
  if (importing.value) return;
  importing.value = true;
  try {
    const path = copy ? inspection.value?.path : await preassemblyApi.pickPreassemblyOpenPath();
    if (!path) return;
    if (!copy) {
      const info = await preassemblyApi.inspectPackage(path);
      if (info.existingByPackage || info.existingByProject.length) {
        inspection.value = info;
        return;
      }
    }
    const project = await preassemblyApi.importPackage(path, copy);
    emit('open', project.workspaceId);
  } catch (err) {
    emit('error', formatError(err));
  } finally {
    importing.value = false;
  }
}

async function remove() {
  const project = removing.value;
  removing.value = null;
  if (!project) return;
  try {
    await preassemblyApi.deleteWorkspace(project.workspaceId);
    await refresh();
  } catch (err) {
    emit('error', formatError(err));
  }
}

onMounted(refresh);
defineExpose({ importing });
</script>

<template>
  <PreassemblyHomeView
    :workspaces="projects"
    :loading="loading"
    :importing="importing"
    :pending-inspection="inspection"
    @open-file="receive()"
    @confirm-import-copy="receive(true)"
    @cancel-inspection="inspection = null"
    @open-workspace="emit('open', $event)"
    @start-new-preassembly="emit('create')"
    @refresh="refresh"
    @delete-workspace="removing = $event"
  />
  <ConfirmModal
    v-if="removing"
    open
    title="删除本地预组项目"
    :message="`将永久删除「${removing.title}」的本地副本和编辑记录。${removing.hasUnpackagedChanges ? '还有修改未打包，删除后将丢失。' : ''}`"
    confirm-text="删除项目"
    cancel-text="取消"
    danger
    @confirm="remove"
    @cancel="removing = null"
  />
</template>
