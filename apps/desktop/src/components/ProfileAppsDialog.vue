<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { AppWindow, Cpu, Plus, Search, X } from "lucide-vue-next";
import AppPicker from "./editor/AppPicker.vue";
import { useEditor } from "../composables/useEditor";
import { appProgram, runningPrograms, type InstalledApp, type RunningPrograms } from "../commands";
import { isWindows } from "../editor/keys";
import type { ProfileApp, ProfileConfig } from "../generated/types";

// The applications that bring a profile to the tablets when they come to
// the front (#39): picked among the installed applications, the running
// programs, or typed (a game started by Steam: `eurotrucks2.exe`).
const props = defineProps<{ profile: ProfileConfig }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const { edit } = useEditor();

/** Same limits as the desktop (`validate.rs`). */
const MAX_APPS = 32;
const MAX_TEXT = 260;

const dialog = ref<HTMLDialogElement | null>(null);
const picking = ref(false);
const running = ref<RunningPrograms | null>(null);
const showRunning = ref(false);
const runningQuery = ref("");
const typed = ref("");
const error = ref("");

const apps = computed<ProfileApp[]>(() => props.profile.apps ?? []);

onMounted(async () => {
  dialog.value?.showModal();
  running.value = await runningPrograms().catch(() => null);
});

/** The file name of a program, lower case (as the desktop compares). */
const fileName = (path: string) => (path.split(/[\\/]/).pop() ?? path).trim().toLowerCase();
/** `eurotrucks2.exe` → `eurotrucks2`. */
const nameOf = (program: string) => fileName(program).replace(/\.(exe|desktop|lnk)$/, "");

async function save(next: ProfileApp[]) {
  error.value = "";
  const outcome = await edit({
    type: "setProfileApps",
    params: { profileId: props.profile.id, apps: next },
  });
  if (!outcome) error.value = t("profileApps.refused");
}

async function add(app: ProfileApp) {
  const same = apps.value.some(
    (a) =>
      (app.aumid && a.aumid?.toLowerCase() === app.aumid.toLowerCase()) ||
      (app.program && fileName(a.program ?? "") === fileName(app.program)),
  );
  if (same) return;
  await save([...apps.value, app]);
}

async function pickInstalled(app: InstalledApp) {
  picking.value = false;
  const found = await appProgram(app.target).catch(() => null);
  if (found && (found.program || found.aumid)) {
    await add({ ...found, name: app.name });
  } else {
    // Its program cannot be told (a Flatpak, a web link): typed instead.
    error.value = t("profileApps.unknownProgram", { name: app.name });
  }
}

async function browse() {
  picking.value = false;
  const path = await pickPath({
    title: t("profileApps.browseTitle"),
    multiple: false,
    filters: isWindows ? [{ name: t("actions.form.appFilter"), extensions: ["exe"] }] : [],
  });
  if (typeof path !== "string") return;
  await add({ name: nameOf(path), program: fileName(path) });
}

async function addTyped() {
  const program = fileName(typed.value);
  if (!program) return;
  typed.value = "";
  await add({ name: nameOf(program), program });
}

async function addRunning(program: string) {
  showRunning.value = false;
  await add({ name: nameOf(program), program });
}

const full = computed(() => apps.value.length >= MAX_APPS);

/** The running programs not linked yet, by name, filtered by the search. */
const runningShown = computed(() => {
  const linked = new Set(apps.value.map((a) => fileName(a.program ?? "")));
  const query = runningQuery.value.trim().toLowerCase();
  return (running.value?.programs ?? [])
    .filter((p) => !linked.has(fileName(p)) && (!query || p.toLowerCase().includes(query)))
    .sort((a, b) => nameOf(a).localeCompare(nameOf(b)));
});
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto flex max-h-[calc(100vh-4rem)] w-[min(34rem,calc(100vw-2rem))] flex-col rounded-2xl border border-line bg-surface p-0 text-fg backdrop:bg-black/60"
    :aria-label="t('profileApps.title', { name: profile.name })"
    data-profile-apps
    @cancel.prevent="emit('close')"
  >
    <header class="flex items-start gap-3 border-b border-line p-5">
      <div class="flex flex-1 flex-col gap-1.5">
        <h2 class="font-display text-lg font-semibold">
          {{ t("profileApps.title", { name: profile.name }) }}
        </h2>
        <p class="text-sm leading-relaxed text-muted">{{ t("profileApps.intro") }}</p>
        <p
          v-if="running?.tracking === 'running'"
          class="text-xs leading-relaxed text-[#FFC59A]"
          data-wayland-note
        >
          {{ t("profileApps.wayland") }}
        </p>
      </div>
      <button
        type="button"
        class="rounded-lg p-2 text-muted hover:bg-surface-active hover:text-fg"
        :aria-label="t('common.close')"
        @click="emit('close')"
      >
        <X :size="18" aria-hidden="true" />
      </button>
    </header>

    <div class="flex min-h-0 shrink flex-col gap-4 overflow-y-auto p-5">
      <p v-if="apps.length === 0" class="text-sm text-muted-2">{{ t("profileApps.none") }}</p>
      <ul v-else class="flex flex-col gap-1.5">
        <li
          v-for="(app, i) in apps"
          :key="`${app.program}|${app.aumid ?? ''}`"
          class="flex items-center gap-3 rounded-[10px] border border-line-2 bg-bg px-3 py-2"
          data-profile-app
        >
          <AppWindow :size="16" class="shrink-0 text-muted-2" aria-hidden="true" />
          <span class="flex min-w-0 flex-1 flex-col">
            <span class="truncate text-sm">{{ app.name }}</span>
            <span class="truncate font-mono text-xs text-muted-2">
              {{ app.program || app.aumid }}
            </span>
          </span>
          <button
            type="button"
            class="rounded-lg p-1.5 text-muted-2 hover:bg-surface-active hover:text-fg"
            :title="t('profileApps.remove')"
            :aria-label="t('profileApps.remove')"
            @click="save(apps.filter((_, j) => j !== i))"
          >
            <X :size="14" aria-hidden="true" />
          </button>
        </li>
      </ul>

      <div class="flex flex-wrap gap-2">
        <button
          type="button"
          class="small"
          :disabled="full"
          data-add-installed
          @click="picking = true"
        >
          <AppWindow :size="14" aria-hidden="true" />{{ t("profileApps.installed") }}
        </button>
        <button
          type="button"
          class="small"
          :disabled="full || !running?.programs.length"
          :aria-expanded="showRunning"
          data-add-running
          @click="showRunning = !showRunning"
        >
          <Cpu :size="14" aria-hidden="true" />{{ t("profileApps.running") }}
        </button>
      </div>
      <div
        v-if="showRunning && running"
        class="flex flex-col gap-1 rounded-[10px] border border-line-2 bg-bg p-1"
      >
        <label
          class="flex items-center gap-2 rounded-lg border border-line-2 px-2.5 focus-within:border-accent"
        >
          <Search :size="14" class="text-muted" aria-hidden="true" />
          <span class="sr-only">{{ t("profileApps.searchRunning") }}</span>
          <input
            v-model="runningQuery"
            autofocus
            class="min-w-0 flex-1 bg-transparent py-1.5 text-sm outline-none"
            :placeholder="t('profileApps.searchRunning')"
            data-running-search
          />
        </label>
        <div class="flex max-h-48 flex-col overflow-y-auto">
          <p v-if="runningShown.length === 0" class="px-2.5 py-1.5 text-xs text-muted-2">
            {{ t("profileApps.noRunning") }}
          </p>
          <button
            v-for="program in runningShown"
            :key="program"
            type="button"
            class="rounded-lg px-2.5 py-1.5 text-left font-mono text-xs hover:bg-surface-active"
            data-running-program
            @click="addRunning(program)"
          >
            {{ program }}
          </button>
        </div>
      </div>

      <form class="flex flex-col gap-1.5" @submit.prevent="addTyped">
        <label class="text-xs text-muted" for="profile-app-program">
          {{ t("profileApps.typed") }}
        </label>
        <div class="flex gap-1.5">
          <input
            id="profile-app-program"
            v-model="typed"
            class="min-w-0 flex-1 rounded-[10px] border border-line-2 bg-bg px-3 py-2 font-mono text-sm outline-none focus:border-accent"
            :maxlength="MAX_TEXT"
            :placeholder="isWindows ? 'eurotrucks2.exe' : 'eurotrucks2'"
            data-typed-program
          />
          <button type="submit" class="small" :disabled="full || !typed.trim()" data-add-typed>
            <Plus :size="14" aria-hidden="true" />{{ t("profileApps.add") }}
          </button>
        </div>
      </form>
      <p v-if="error" class="text-xs text-[#FF8A8A]" role="alert">{{ error }}</p>
    </div>

    <AppPicker v-if="picking" @pick="pickInstalled" @browse="browse" @close="picking = false" />
  </dialog>
</template>

<style scoped>
@reference "../style.css";
.small {
  @apply flex items-center gap-1.5 rounded-[10px] border border-line-2 bg-surface-2 px-3 py-1.5 text-sm text-fg hover:bg-surface-active disabled:pointer-events-none disabled:opacity-40;
}
</style>
