<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { isTauri } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import App from './App.vue';

const restoredPath = ref('');
const masterGeneration = ref(0);
const workspaceId = ref<string | null>(null);
const master = ref<InstanceType<typeof App> | null>(null);
const editor = ref<InstanceType<typeof App> | null>(null);
let unlisten: (() => void) | undefined;
onMounted(async () => {
  if (!isTauri()) return;
  unlisten = await getCurrentWindow().onCloseRequested(async event => {
    if (await (editor.value ?? master.value)?.flushEdits() === false) event.preventDefault();
  });
});
onBeforeUnmount(() => unlisten?.());
</script>

<template>
  <App
    ref="master"
    v-show="!workspaceId"
    :key="masterGeneration"
    :restored-path="restoredPath"
    :suspended="!!workspaceId"
    @restored="restoredPath = $event; masterGeneration++"
    @open-workspace="workspaceId = $event"
  />
  <App
    v-if="workspaceId"
    ref="editor"
    :key="workspaceId"
    :workspace-id="workspaceId"
    @close-workspace="workspaceId = null"
  />
</template>
