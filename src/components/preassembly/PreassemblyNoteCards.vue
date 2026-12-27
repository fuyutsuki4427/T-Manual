<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Circle,
  Globe,
  MessageSquarePlus,
  MessageSquareText,
  Pencil,
  Trash2,
} from 'lucide-vue-next';
import type {
  NodeSummary,
  PreassemblyNoteDto,
  PreassemblyNoteStatus,
} from '../../types/api';

const props = defineProps<{
  globalNote: PreassemblyNoteDto | null;
  selectedNode: NodeSummary | null;
  chapterNotes: PreassemblyNoteDto[];
}>();

const emit = defineEmits<{
  (e: 'save-note', payload: {
    id?: string | null;
    kind: 'global' | 'chapter';
    nodeId?: number | null;
    body: string;
    reply?: string;
    status?: PreassemblyNoteStatus;
  }): void;
  (e: 'delete-note', noteId: string): void;
}>();

const globalExpanded = ref(true);
const editingGlobalBody = ref(false);
const globalBodyDraft = ref('');
const globalReplyDraft = ref('');

const chapterCollapsed = ref(false);
const addingChapterNote = ref(false);
const newChapterNoteBody = ref('');
const editingChapterBodyId = ref<string | null>(null);

const chapterBodyDrafts = reactive<Record<string, string>>({});
const chapterReplyDrafts = reactive<Record<string, string>>({});

interface PendingSave {
  timer: ReturnType<typeof setTimeout>;
  run: () => void;
}
const pendingSaves = new Map<string, PendingSave>();

function scheduleDebouncedSave(key: string, run: () => void, delayMs = 350) {
  const existing = pendingSaves.get(key);
  if (existing) clearTimeout(existing.timer);
  const timer = setTimeout(() => {
    pendingSaves.delete(key);
    run();
  }, delayMs);
  pendingSaves.set(key, { timer, run });
}

function flushPendingSave(key: string) {
  const existing = pendingSaves.get(key);
  if (!existing) return;
  clearTimeout(existing.timer);
  pendingSaves.delete(key);
  existing.run();
}

function flushPendingSaves(nodeId = props.selectedNode?.id) {
  if (addingChapterNote.value && nodeId != null) submitNewChapterNote(nodeId);
  const entries = Array.from(pendingSaves.entries());
  pendingSaves.clear();
  for (const [, entry] of entries) {
    clearTimeout(entry.timer);
    entry.run();
  }
}

watch(
  () => props.globalNote,
  (note) => {
    if (!pendingSaves.has('global')) {
      globalBodyDraft.value = note?.body ?? '';
      globalReplyDraft.value = note?.reply ?? '';
    }
  },
  { immediate: true }
);

watch(
  () => props.chapterNotes,
  (notes) => {
    for (const n of notes) {
      if (!pendingSaves.has(`chapter:${n.id}`)) {
        chapterBodyDrafts[n.id] = n.body;
        chapterReplyDrafts[n.id] = n.reply;
      }
    }
  },
  { immediate: true, deep: true }
);

watch(
  () => props.selectedNode?.id,
  (_, previousId) => {
    if (previousId != null) flushPendingSaves(previousId);
    addingChapterNote.value = false;
    newChapterNoteBody.value = '';
    editingChapterBodyId.value = null;
  }
);

onBeforeUnmount(() => {
  flushPendingSaves();
});

const pendingChapterNoteCount = computed(
  () => props.chapterNotes.filter((n) => n.status !== 'done').length
);

function queueGlobalSave() {
  const current = props.globalNote;
  const body = globalBodyDraft.value;
  const reply = globalReplyDraft.value;
  if (!current && !body.trim()) {
    clearTimeout(pendingSaves.get('global')?.timer);
    pendingSaves.delete('global');
    return;
  }
  scheduleDebouncedSave('global', () => {
    emit('save-note', {
      id: current?.id ?? null,
      kind: 'global',
      body: body.trim() || current?.body || '全局说明',
      reply,
      status: current?.status ?? 'pending',
    });
  });
}

function toggleGlobalStatus() {
  if (!props.globalNote) return;
  flushPendingSave('global');
  emit('save-note', {
    id: props.globalNote.id,
    kind: 'global',
    body: globalBodyDraft.value || props.globalNote.body,
    reply: globalReplyDraft.value,
    status: props.globalNote.status === 'done' ? 'pending' : 'done',
  });
}

function startAddGlobalNote() {
  globalExpanded.value = true;
  editingGlobalBody.value = true;
  globalBodyDraft.value = '';
  globalReplyDraft.value = '';
}

function queueChapterSave(note: PreassemblyNoteDto) {
  const key = `chapter:${note.id}`;
  const body = chapterBodyDrafts[note.id] ?? note.body;
  const reply = chapterReplyDrafts[note.id] ?? note.reply;
  scheduleDebouncedSave(key, () => {
    emit('save-note', {
      id: note.id,
      kind: 'chapter',
      nodeId: note.nodeId,
      body: body.trim() || note.body,
      reply,
      status: note.status,
    });
  });
}

function toggleChapterNoteStatus(note: PreassemblyNoteDto) {
  flushPendingSave(`chapter:${note.id}`);
  emit('save-note', {
    id: note.id,
    kind: 'chapter',
    nodeId: note.nodeId,
    body: chapterBodyDrafts[note.id] ?? note.body,
    reply: chapterReplyDrafts[note.id] ?? note.reply,
    status: note.status === 'done' ? 'pending' : 'done',
  });
}

function submitNewChapterNote(nodeId = props.selectedNode?.id) {
  if (nodeId == null) return;
  const body = newChapterNoteBody.value.trim();
  if (!body) return;
  emit('save-note', {
    kind: 'chapter',
    nodeId,
    body,
    reply: '',
    status: 'pending',
  });
  newChapterNoteBody.value = '';
  addingChapterNote.value = false;
  chapterCollapsed.value = false;
}

defineExpose({ flushPendingSaves });
</script>

<template>
  <div class="shrink-0 space-y-2 border-b border-slate-200 bg-slate-50/90 px-3 py-2">
    <!-- Collapsible Global Note Banner -->
    <div
      class="rounded-lg border transition-colors"
      :class="
        props.globalNote
          ? props.globalNote.status === 'done'
            ? 'border-emerald-200 bg-emerald-50/40'
            : 'border-amber-200 bg-amber-50/70'
          : 'border-slate-200 bg-white'
      "
    >
      <div class="flex items-center justify-between gap-2 px-3 py-1.5">
        <button
          type="button"
          class="flex min-w-0 flex-1 items-center gap-1.5 text-left text-xs font-semibold text-slate-800"
          @click="globalExpanded = !globalExpanded"
        >
          <ChevronDown v-if="globalExpanded" class="h-3.5 w-3.5 shrink-0 text-slate-400" />
          <ChevronRight v-else class="h-3.5 w-3.5 shrink-0 text-slate-400" />
          <Globe
            class="h-3.5 w-3.5 shrink-0"
            :class="props.globalNote?.status === 'done' ? 'text-emerald-600' : 'text-amber-600'"
          />
          <span class="shrink-0">全局备注说明</span>
          <span
            v-if="props.globalNote && !globalExpanded"
            class="truncate text-[11px] font-normal text-slate-500"
          >
            — {{ props.globalNote.body }}
          </span>
          <span v-else-if="!props.globalNote && !editingGlobalBody" class="text-[11px] font-normal text-slate-400">
            （暂无）
          </span>
        </button>

        <div class="flex shrink-0 items-center gap-1.5">
          <button
            v-if="!props.globalNote && !editingGlobalBody"
            type="button"
            class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium text-amber-700 hover:bg-amber-100/70"
            @click="startAddGlobalNote"
          >
            <MessageSquarePlus class="h-3 w-3" />
            添加全局备注
          </button>

          <template v-if="props.globalNote">
            <button
              type="button"
              class="rounded p-1 text-slate-400 hover:bg-white/80 hover:text-slate-700"
              title="编辑全局备注正文"
              @click="globalExpanded = true; editingGlobalBody = !editingGlobalBody"
            >
              <Pencil class="h-3 w-3" />
            </button>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold transition-colors"
              :class="
                props.globalNote.status === 'done'
                  ? 'bg-emerald-100 text-emerald-700 hover:bg-emerald-200'
                  : 'bg-amber-100 text-amber-800 hover:bg-amber-200'
              "
              @click="toggleGlobalStatus"
            >
              <CheckCircle2 v-if="props.globalNote.status === 'done'" class="h-3 w-3" />
              <Circle v-else class="h-3 w-3" />
              {{ props.globalNote.status === 'done' ? '已处理' : '待处理' }}
            </button>
          </template>
        </div>
      </div>

      <div v-if="globalExpanded && (props.globalNote || editingGlobalBody)" class="space-y-2 border-t border-amber-200/60 px-3 py-2">
        <textarea
          v-if="editingGlobalBody"
          v-model="globalBodyDraft"
          rows="2"
          placeholder="填写面向整本说明书的全局备注要求（自动保存）..."
          class="w-full rounded-md border border-amber-300 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-amber-500 focus:outline-none"
          @input="queueGlobalSave"
          @blur="flushPendingSave('global'); if (props.globalNote) editingGlobalBody = false"
        />
        <div
          v-else-if="props.globalNote"
          class="whitespace-pre-wrap text-xs leading-relaxed text-slate-700"
        >
          {{ props.globalNote.body }}
        </div>

        <div v-if="props.globalNote" class="flex items-center gap-2">
          <span class="shrink-0 text-[11px] font-medium text-slate-500">编写回复：</span>
          <input
            v-model="globalReplyDraft"
            type="text"
            placeholder="记录已处理说明或反馈（350ms 自动保存）..."
            class="min-w-0 flex-1 rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-700 focus:border-emerald-500 focus:outline-none"
            @input="queueGlobalSave"
            @blur="flushPendingSave('global')"
          />
        </div>
      </div>
    </div>

    <!-- Selected Chapter Note Cards -->
    <div v-if="props.selectedNode" class="rounded-lg border border-sky-200/80 bg-white">
      <div class="flex items-center justify-between gap-2 px-3 py-1.5">
        <button
          type="button"
          class="flex min-w-0 flex-1 items-center gap-1.5 text-left text-xs font-semibold text-slate-800"
          @click="chapterCollapsed = !chapterCollapsed"
        >
          <ChevronRight v-if="chapterCollapsed" class="h-3.5 w-3.5 shrink-0 text-slate-400" />
          <ChevronDown v-else class="h-3.5 w-3.5 shrink-0 text-slate-400" />
          <MessageSquareText class="h-3.5 w-3.5 shrink-0 text-sky-600" />
          <span class="truncate">本章备注 · {{ props.selectedNode.title }}</span>
          <span
            v-if="pendingChapterNoteCount > 0"
            class="shrink-0 rounded-full bg-sky-100 px-1.5 py-0.2 text-[10px] font-semibold text-sky-700"
          >
            {{ pendingChapterNoteCount }} 待办
          </span>
          <span
            v-else-if="props.chapterNotes.length > 0"
            class="shrink-0 rounded-full bg-emerald-100 px-1.5 py-0.2 text-[10px] font-semibold text-emerald-700"
          >
            全部已处理 ({{ props.chapterNotes.length }})
          </span>
          <span v-else class="text-[11px] font-normal text-slate-400">（无备注）</span>
        </button>

        <button
          type="button"
          class="inline-flex shrink-0 items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium text-sky-700 hover:bg-sky-50"
          @click="addingChapterNote = !addingChapterNote; newChapterNoteBody = ''; chapterCollapsed = false"
        >
          <MessageSquarePlus class="h-3 w-3" />
          {{ addingChapterNote ? '取消' : '加备注' }}
        </button>
      </div>

      <div v-if="!chapterCollapsed && (props.chapterNotes.length > 0 || addingChapterNote)" class="space-y-2 border-t border-slate-100 px-3 py-2">
        <div
          v-for="note in props.chapterNotes"
          :key="note.id"
          class="rounded-md border px-2.5 py-2 text-xs"
          :class="
            note.status === 'done'
              ? 'border-emerald-200/80 bg-emerald-50/35'
              : 'border-sky-200 bg-sky-50/50'
          "
        >
          <div class="flex items-start justify-between gap-2">
            <div class="min-w-0 flex-1">
              <textarea
                v-if="editingChapterBodyId === note.id"
                v-model="chapterBodyDrafts[note.id]"
                rows="2"
                class="w-full rounded border border-sky-300 bg-white px-2 py-1 text-xs text-slate-800 focus:border-sky-500 focus:outline-none"
                @input="queueChapterSave(note)"
                @blur="flushPendingSave(`chapter:${note.id}`); editingChapterBodyId = null"
              />
              <p v-else class="whitespace-pre-wrap leading-relaxed text-slate-800">
                {{ note.body }}
              </p>
            </div>

            <div class="flex shrink-0 items-center gap-1">
              <button
                type="button"
                class="rounded p-1 text-slate-400 hover:bg-white hover:text-slate-700"
                title="编辑备注"
                @click="editingChapterBodyId = editingChapterBodyId === note.id ? null : note.id"
              >
                <Pencil class="h-3 w-3" />
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold"
                :class="
                  note.status === 'done'
                    ? 'bg-emerald-100 text-emerald-700 hover:bg-emerald-200'
                    : 'bg-sky-100 text-sky-800 hover:bg-sky-200'
                "
                @click="toggleChapterNoteStatus(note)"
              >
                <CheckCircle2 v-if="note.status === 'done'" class="h-3 w-3" />
                <Circle v-else class="h-3 w-3" />
                {{ note.status === 'done' ? '已处理' : '待处理' }}
              </button>
              <button
                type="button"
                class="rounded p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                title="删除此条备注"
                @click="emit('delete-note', note.id)"
              >
                <Trash2 class="h-3 w-3" />
              </button>
            </div>
          </div>

          <div class="mt-1.5 flex items-center gap-2">
            <span class="shrink-0 text-[11px] text-slate-500">回复：</span>
            <input
              v-model="chapterReplyDrafts[note.id]"
              type="text"
              placeholder="输入编写反馈或修改记录（自动保存）..."
              class="min-w-0 flex-1 rounded border border-slate-200 bg-white px-2 py-0.5 text-[11px] text-slate-700 focus:border-emerald-500 focus:outline-none"
              @input="queueChapterSave(note)"
              @blur="flushPendingSave(`chapter:${note.id}`)"
            />
          </div>
        </div>

        <div v-if="addingChapterNote" class="flex items-start gap-2">
          <textarea
            v-model="newChapterNoteBody"
            rows="2"
            placeholder="输入本章新增备注说明..."
            class="min-w-0 flex-1 rounded-md border border-sky-300 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-sky-500 focus:outline-none"
          />
          <button
            type="button"
            class="shrink-0 rounded-md bg-sky-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-sky-700 disabled:opacity-50"
            :disabled="!newChapterNoteBody.trim()"
            @click="submitNewChapterNote()"
          >
            保存
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
