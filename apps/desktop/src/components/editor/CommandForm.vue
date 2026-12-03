<script setup lang="ts">
import { useI18n } from "vue-i18n";
import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { FileText, FolderOpen, Plus, X } from "lucide-vue-next";
import DraftInput from "./DraftInput.vue";
import type { CommandAction } from "../../generated/types";

// A program with its arguments (#37): no shell, one field per argument (no
// quoting to get right). It runs only once approved on this PC (the
// inspector asks); its output goes to Padboard's log.
const props = defineProps<{ params: CommandAction }>();
const emit = defineEmits<{ change: [params: CommandAction, commit: boolean] }>();
const { t } = useI18n();

function set(patch: Partial<CommandAction>, commit = true) {
  emit("change", { ...props.params, ...patch }, commit);
}
const args = () => props.params.args ?? [];
function setArg(index: number, value: string) {
  set({ args: args().map((a, i) => (i === index ? value : a)) }, false);
}

async function browse(directory: boolean) {
  const path = await pickPath({
    title: t(directory ? "actions.form.command.pickCwd" : "actions.form.command.pickProgram"),
    directory,
    multiple: false,
  });
  if (typeof path !== "string") return;
  if (directory) set({ cwd: path });
  else set({ program: path });
}

function setTimeout(text: string) {
  const seconds = Number(text.replace(",", "."));
  const timeoutMs =
    text.trim() === "" || !Number.isFinite(seconds) ? undefined : Math.round(seconds * 1000);
  set({ timeoutMs }, false);
}
</script>

<template>
  <div class="flex flex-col gap-3" data-command-form>
    <label class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.command.program") }}
      <div class="flex gap-1.5">
        <DraftInput
          class="control min-w-0 flex-1"
          data-field="program"
          :value="params.program"
          :maxlength="4096"
          :placeholder="t('actions.form.command.programPlaceholder')"
          @input="(program) => set({ program }, false)"
        />
        <button
          type="button"
          class="icon"
          :title="t('actions.form.command.pickProgram')"
          :aria-label="t('actions.form.command.pickProgram')"
          @click="browse(false)"
        >
          <FileText :size="14" aria-hidden="true" />
        </button>
      </div>
    </label>

    <div class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.command.args") }}
      <div v-for="(arg, i) in params.args ?? []" :key="i" class="flex items-center gap-1.5">
        <DraftInput
          class="control min-w-0 flex-1 font-mono text-xs"
          data-field="arg"
          :value="arg"
          :maxlength="4096"
          @input="(value) => setArg(i, value)"
        />
        <button
          type="button"
          class="icon"
          :title="t('actions.form.command.removeArg')"
          :aria-label="t('actions.form.command.removeArg')"
          @click="set({ args: args().filter((_, j) => j !== i) })"
        >
          <X :size="14" aria-hidden="true" />
        </button>
      </div>
      <button
        v-if="args().length < 64"
        type="button"
        class="small self-start"
        data-add-arg
        @click="set({ args: [...args(), ''] })"
      >
        <Plus :size="14" aria-hidden="true" />{{ t("actions.form.command.addArg") }}
      </button>
    </div>

    <label class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.command.cwd") }}
      <div class="flex gap-1.5">
        <DraftInput
          class="control min-w-0 flex-1"
          data-field="cwd"
          :value="params.cwd ?? ''"
          :maxlength="4096"
          :placeholder="t('actions.form.command.cwdPlaceholder')"
          @input="(cwd) => set({ cwd: cwd || undefined }, false)"
        />
        <button
          type="button"
          class="icon"
          :title="t('actions.form.command.pickCwd')"
          :aria-label="t('actions.form.command.pickCwd')"
          @click="browse(true)"
        >
          <FolderOpen :size="14" aria-hidden="true" />
        </button>
      </div>
    </label>

    <label class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.command.timeout") }}
      <DraftInput
        class="control w-24"
        data-field="timeout"
        :value="params.timeoutMs === undefined ? '' : String(params.timeoutMs / 1000)"
        placeholder="30"
        @input="setTimeout"
      />
    </label>
    <p class="text-xs leading-relaxed text-muted-2">{{ t("actions.form.command.hint") }}</p>
  </div>
</template>

<style scoped>
@reference "../../style.css";
/* Same as ActionForm's fields (scoped styles do not reach this component). */
.control {
  @apply rounded-[10px] border border-line-2 bg-bg px-3 py-2 text-sm text-fg outline-none focus:border-accent;
}
.small {
  @apply flex items-center gap-1.5 rounded-[10px] border border-line-2 bg-surface-2 px-3 py-1.5 text-sm text-fg hover:bg-surface-active disabled:opacity-40;
}
.icon {
  @apply flex size-9 shrink-0 items-center justify-center rounded-lg border border-line-2 text-muted-2 hover:bg-surface-active;
}
</style>
