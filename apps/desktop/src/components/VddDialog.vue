<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { ExternalLink } from "lucide-vue-next";
import { installVdd, openHelp } from "../commands";
import type { VddError, VddInfo } from "../types/vdd";
import { asVddError, rescueKey, vddErrorText } from "../vdd";

/**
 * "Installer l'écran virtuel" (Windows): Virtual Display Driver is a
 * separate project, never shipped with Padboard. The user reads what it
 * is, what it changes and how to remove it before Padboard downloads it
 * and asks for the administrator prompt (docs/design/second-screen.md,
 * section 7, step 2).
 */
const props = defineProps<{ version: string; physicalMonitors: number | null }>();
const emit = defineEmits<{ close: []; installed: [info: VddInfo] }>();
const { t } = useI18n();
const dialog = ref<HTMLDialogElement | null>(null);
const installing = ref(false);
const failure = ref<VddError | null>(null);

onMounted(() => dialog.value?.showModal());

const failureText = computed(() =>
  failure.value ? vddErrorText(t, failure.value, props.version) : "",
);

function close() {
  if (!installing.value) emit("close");
}

async function install() {
  if (installing.value) return;
  installing.value = true;
  failure.value = null;
  try {
    emit("installed", await installVdd());
  } catch (e) {
    failure.value = asVddError(e);
  } finally {
    installing.value = false;
  }
}
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto max-h-[calc(100vh-2rem)] w-[min(34rem,calc(100vw-2rem))] flex-col gap-4 overflow-y-auto rounded-2xl border border-line bg-surface p-6 text-fg open:flex backdrop:bg-black/60"
    aria-labelledby="vdd-title"
    data-vdd-dialog
    @cancel.prevent="close"
  >
    <h2 id="vdd-title" class="font-display text-lg font-semibold">
      {{ t("extendedScreen.dialog.title") }}
    </h2>
    <p class="text-sm text-muted-2">{{ t("extendedScreen.dialog.what", { version }) }}</p>
    <div class="flex flex-col gap-2 rounded-xl border border-line-2 bg-surface-2 p-3.5 text-sm">
      <ul class="flex list-disc flex-col gap-1.5 pl-5 text-muted-2">
        <li>{{ t("extendedScreen.dialog.license") }}</li>
        <li>{{ t("extendedScreen.dialog.changes") }}</li>
        <li>{{ t("extendedScreen.dialog.channel") }}</li>
        <li>{{ t("extendedScreen.dialog.next") }}</li>
        <li>{{ t("extendedScreen.dialog.blank") }}</li>
        <li class="text-fg" data-vdd-dialog-rescue>{{ t(rescueKey(physicalMonitors)) }}</li>
        <li>{{ t("extendedScreen.dialog.remove") }}</li>
        <li>{{ t("extendedScreen.dialog.without") }}</li>
      </ul>
      <div class="flex flex-wrap gap-3">
        <button
          type="button"
          class="flex items-center gap-1.5 text-accent hover:underline"
          @click="openHelp('vddProject')"
        >
          <ExternalLink :size="14" aria-hidden="true" />
          {{ t("extendedScreen.dialog.project") }}
        </button>
        <button
          type="button"
          class="flex items-center gap-1.5 text-accent hover:underline"
          @click="openHelp('vddLicense')"
        >
          <ExternalLink :size="14" aria-hidden="true" />
          {{ t("extendedScreen.dialog.readLicense") }}
        </button>
      </div>
    </div>
    <p class="text-xs text-muted">{{ t("extendedScreen.dialog.checks") }}</p>
    <p
      v-if="failure"
      class="rounded-xl border border-cat-red/40 bg-cat-red/10 p-3 text-sm text-[#F5C2C2]"
      data-vdd-error
    >
      {{ failureText }}
    </p>
    <div class="flex flex-wrap justify-end gap-2.5">
      <button
        type="button"
        class="rounded-[10px] border border-line-2 bg-surface-2 px-3.5 py-2 text-sm transition-colors hover:bg-surface-active disabled:opacity-50"
        :disabled="installing"
        data-vdd-cancel
        @click="close"
      >
        {{ t("extendedScreen.dialog.cancel") }}
      </button>
      <button
        type="button"
        class="rounded-[10px] bg-accent px-3.5 py-2 text-sm font-medium text-bg transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
        :disabled="installing"
        :aria-busy="installing"
        data-vdd-install
        @click="install"
      >
        {{
          installing ? t("extendedScreen.dialog.installing") : t("extendedScreen.dialog.install")
        }}
      </button>
    </div>
  </dialog>
</template>
