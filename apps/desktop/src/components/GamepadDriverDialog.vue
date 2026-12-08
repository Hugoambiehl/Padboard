<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { ExternalLink } from "lucide-vue-next";
import { installGamepadDriver, openHelp } from "../commands";
import type { GamepadDriverError, GamepadDriverInfo } from "../types/gamepadDriver";
import { asGamepadDriverError, gamepadDriverErrorText } from "../gamepadDriver";

/**
 * "Installer le pilote de manette" (Windows, #41): ViGEmBus is a separate
 * project, archived by its author, never shipped with Padboard. The user
 * reads what it is, what it installs and how to remove it before Padboard
 * downloads it and asks for the administrator prompt.
 */
const props = defineProps<{ version: string }>();
const emit = defineEmits<{ close: []; installed: [info: GamepadDriverInfo] }>();
const { t } = useI18n();
const dialog = ref<HTMLDialogElement | null>(null);
const installing = ref(false);
const failure = ref<GamepadDriverError | null>(null);

onMounted(() => dialog.value?.showModal());

const failureText = computed(() =>
  failure.value ? gamepadDriverErrorText(t, failure.value, props.version) : "",
);

function close() {
  if (!installing.value) emit("close");
}

async function install() {
  if (installing.value) return;
  installing.value = true;
  failure.value = null;
  try {
    emit("installed", await installGamepadDriver());
  } catch (e) {
    failure.value = asGamepadDriverError(e);
  } finally {
    installing.value = false;
  }
}
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto max-h-[calc(100vh-2rem)] w-[min(34rem,calc(100vw-2rem))] flex-col gap-4 overflow-y-auto rounded-2xl border border-line bg-surface p-6 text-fg open:flex backdrop:bg-black/60"
    aria-labelledby="gamepad-driver-title"
    data-gamepad-driver-dialog
    @cancel.prevent="close"
  >
    <h2 id="gamepad-driver-title" class="font-display text-lg font-semibold">
      {{ t("gamepadDriver.dialog.title") }}
    </h2>
    <p class="text-sm text-muted-2">{{ t("gamepadDriver.dialog.what", { version }) }}</p>
    <div class="flex flex-col gap-2 rounded-xl border border-line-2 bg-surface-2 p-3.5 text-sm">
      <ul class="flex list-disc flex-col gap-1.5 pl-5 text-muted-2">
        <li>{{ t("gamepadDriver.dialog.license") }}</li>
        <li class="text-fg" data-gamepad-driver-archived>
          {{ t("gamepadDriver.dialog.archived") }}
        </li>
        <li>{{ t("gamepadDriver.dialog.changes") }}</li>
        <li>{{ t("gamepadDriver.dialog.access") }}</li>
        <li>{{ t("gamepadDriver.dialog.next") }}</li>
        <li>{{ t("gamepadDriver.dialog.pad") }}</li>
        <li>{{ t("gamepadDriver.dialog.remove") }}</li>
      </ul>
      <div class="flex flex-wrap gap-3">
        <button
          type="button"
          class="flex items-center gap-1.5 text-accent hover:underline"
          @click="openHelp('vigemProject')"
        >
          <ExternalLink :size="14" aria-hidden="true" />
          {{ t("gamepadDriver.dialog.project") }}
        </button>
        <button
          type="button"
          class="flex items-center gap-1.5 text-accent hover:underline"
          @click="openHelp('vigemLicense')"
        >
          <ExternalLink :size="14" aria-hidden="true" />
          {{ t("gamepadDriver.dialog.readLicense") }}
        </button>
      </div>
    </div>
    <p class="text-xs text-muted">{{ t("gamepadDriver.dialog.checks") }}</p>
    <p
      v-if="failure"
      class="rounded-xl border border-cat-red/40 bg-cat-red/10 p-3 text-sm text-[#F5C2C2]"
      data-gamepad-driver-error
    >
      {{ failureText }}
    </p>
    <div class="flex flex-wrap justify-end gap-2.5">
      <button
        type="button"
        class="rounded-[10px] border border-line-2 bg-surface-2 px-3.5 py-2 text-sm transition-colors hover:bg-surface-active disabled:opacity-50"
        :disabled="installing"
        data-gamepad-driver-cancel
        @click="close"
      >
        {{ t("gamepadDriver.dialog.cancel") }}
      </button>
      <button
        type="button"
        class="rounded-[10px] bg-accent px-3.5 py-2 text-sm font-medium text-bg transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
        :disabled="installing"
        :aria-busy="installing"
        data-gamepad-driver-install
        @click="install"
      >
        {{ installing ? t("gamepadDriver.dialog.installing") : t("gamepadDriver.dialog.install") }}
      </button>
    </div>
  </dialog>
</template>
