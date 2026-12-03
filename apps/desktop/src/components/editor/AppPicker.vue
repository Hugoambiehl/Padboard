<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { AppWindow, FolderSearch, Search, X } from "lucide-vue-next";
import { installedApps, type InstalledApp } from "../../commands";

// "Application…" (#47): the PC's installed applications (Windows: the
// Start menu's, Microsoft Store apps included; Linux: the menu's
// `.desktop` entries), with their own icons. "Parcourir…" still picks any
// program file.
const emit = defineEmits<{ pick: [app: InstalledApp]; browse: []; close: [] }>();
const { t } = useI18n();

const dialog = ref<HTMLDialogElement | null>(null);
const query = ref("");
const apps = ref<InstalledApp[] | null>(cache.apps);
const failed = ref(false);

onMounted(async () => {
  dialog.value?.showModal();
  try {
    apps.value = cache.apps = await installedApps();
  } catch (e) {
    console.error("installed applications", e);
    failed.value = apps.value === null;
  }
});

/** Lower case, without accents: "Éditeur" matches "editeur". */
const plain = (text: string) =>
  text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

const shown = computed(() => {
  const q = plain(query.value.trim());
  const list = apps.value ?? [];
  return q ? list.filter((a) => plain(a.name).includes(q)) : list;
});
</script>

<script lang="ts">
import type { InstalledApp as App } from "../../commands";

/** Kept between openings (module scope): shown at once, then refreshed. */
const cache: { apps: App[] | null } = { apps: null };
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto flex h-[min(38rem,calc(100vh-4rem))] w-[min(40rem,calc(100vw-2rem))] flex-col rounded-2xl border border-line bg-surface p-0 text-fg backdrop:bg-black/60"
    :aria-label="t('actions.form.apps.title')"
    data-app-picker
    @cancel.prevent="emit('close')"
  >
    <header class="flex items-center gap-3 border-b border-line p-4">
      <label
        class="flex flex-1 items-center gap-2 rounded-[10px] border border-line-2 bg-bg px-3 focus-within:border-accent"
      >
        <Search :size="16" class="text-muted" aria-hidden="true" />
        <span class="sr-only">{{ t("actions.form.apps.search") }}</span>
        <input
          v-model="query"
          autofocus
          data-app-search
          :placeholder="t('actions.form.apps.search')"
          class="min-w-0 flex-1 bg-transparent py-2.5 text-sm outline-none"
        />
      </label>
      <button
        type="button"
        class="rounded-lg p-2 text-muted hover:bg-surface-active hover:text-fg"
        :aria-label="t('common.close')"
        @click="emit('close')"
      >
        <X :size="18" aria-hidden="true" />
      </button>
    </header>
    <div class="min-h-0 flex-1 overflow-y-auto p-3">
      <p v-if="failed" class="p-1 text-sm text-muted">{{ t("actions.form.apps.failed") }}</p>
      <p v-else-if="apps === null" class="p-1 text-sm text-muted">{{ t("app.loading") }}</p>
      <p v-else-if="shown.length === 0" class="p-1 text-sm text-muted">
        {{ t("actions.form.apps.none") }}
      </p>
      <div v-else class="grid grid-cols-2 gap-1">
        <button
          v-for="app in shown"
          :key="app.target"
          type="button"
          class="flex min-w-0 items-center gap-3 rounded-[10px] px-2.5 py-2 text-left text-sm hover:bg-surface-active"
          :title="app.target"
          data-app
          @click="emit('pick', app)"
        >
          <img
            v-if="app.icon"
            :src="app.icon"
            alt=""
            class="size-8 shrink-0 object-contain"
            draggable="false"
          />
          <span
            v-else
            class="flex size-8 shrink-0 items-center justify-center rounded-lg bg-bg text-muted-2"
          >
            <AppWindow :size="18" aria-hidden="true" />
          </span>
          <span class="truncate">{{ app.name }}</span>
        </button>
      </div>
    </div>
    <footer class="flex items-center justify-between gap-3 border-t border-line px-4 py-2.5">
      <span class="text-xs text-muted">{{ t("actions.form.apps.notListed") }}</span>
      <button
        type="button"
        class="flex shrink-0 items-center gap-1.5 rounded-[10px] border border-line-2 bg-surface-2 px-3 py-1.5 text-sm hover:bg-surface-active"
        data-app-browse
        @click="emit('browse')"
      >
        <FolderSearch :size="14" aria-hidden="true" />{{ t("actions.form.apps.browse") }}
      </button>
    </footer>
  </dialog>
</template>
