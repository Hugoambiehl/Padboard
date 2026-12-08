<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { CircleQuestionMark, Gamepad2 } from "lucide-vue-next";
import BaseCard from "./BaseCard.vue";
import GamepadDriverDialog from "./GamepadDriverDialog.vue";
import { gamepadDriverInfo, openHelp, removeGamepadDriver } from "../commands";
import { reloadLibrary } from "../composables/useLibrary";
import type { GamepadDriverInfo } from "../types/gamepadDriver";
import {
  asGamepadDriverError,
  DRIVER_POLL_MS,
  driverChanged,
  gamepadDriverErrorText,
} from "../gamepadDriver";

/**
 * The virtual game controller on Windows (#41): ViGEmBus installed on
 * request, removed only when Padboard installed it. Shown only where it
 * is offered.
 */
const { t } = useI18n();
const info = ref<GamepadDriverInfo | null>(null);
const installing = ref(false);
const removing = ref(false);
const error = ref<string | null>(null);
/** « Le pilote de manette a été retiré. » after a removal. */
const removed = ref(false);

/** Reads the state again; the library follows a change (another program
 * installing ViGEmBus, a restart pending). Not during our own action. */
async function refresh() {
  if (installing.value || removing.value) return;
  try {
    const next = await gamepadDriverInfo();
    if (installing.value || removing.value) return;
    // The first read too: the library may be older than this view.
    const changed = driverChanged(info.value, next);
    info.value = next;
    if (changed && next.offered) void reloadLibrary();
  } catch {
    // Keep what is shown.
  }
}

let timer: ReturnType<typeof setInterval> | undefined;
onMounted(() => {
  void refresh();
  timer = setInterval(() => void refresh(), DRIVER_POLL_MS);
  window.addEventListener("focus", refresh);
});
onUnmounted(() => {
  clearInterval(timer);
  window.removeEventListener("focus", refresh);
});

async function remove() {
  if (removing.value || !info.value) return;
  removing.value = true;
  error.value = null;
  removed.value = false;
  try {
    info.value = await removeGamepadDriver();
    removed.value = true;
    void reloadLibrary();
  } catch (e) {
    const failure = asGamepadDriverError(e);
    error.value =
      failure.code === "refused"
        ? t("gamepadDriver.error.removeRefused")
        : gamepadDriverErrorText(t, failure, info.value.version);
  } finally {
    removing.value = false;
  }
}

function installed(next: GamepadDriverInfo) {
  info.value = next;
  removed.value = false;
  installing.value = false;
  void reloadLibrary();
}
</script>

<template>
  <BaseCard
    v-if="info?.offered"
    :title="t('gamepadDriver.title')"
    :icon="Gamepad2"
    data-gamepad-driver
  >
    <p class="text-sm text-muted-2" data-gamepad-driver-state>
      <template v-if="info.restartPending">{{ t("gamepadDriver.restartPending") }}</template>
      <template v-else-if="!info.installed">{{ t("gamepadDriver.notInstalled") }}</template>
      <template v-else-if="info.byPadboard">{{ t("gamepadDriver.installed") }}</template>
      <template v-else>{{ t("gamepadDriver.installedElsewhere") }}</template>
    </p>
    <template v-if="!info.installed && !info.restartPending">
      <p class="text-xs text-muted">{{ t("gamepadDriver.intro") }}</p>
      <button
        type="button"
        class="self-start rounded-[10px] bg-accent px-3.5 py-2 text-sm font-medium text-bg transition-opacity hover:opacity-90"
        data-gamepad-driver-open
        @click="installing = true"
      >
        {{ t("gamepadDriver.install") }}
      </button>
    </template>
    <div class="flex flex-wrap items-center gap-2">
      <button
        v-if="info.installed && info.byPadboard"
        type="button"
        class="rounded-lg border border-line-2 bg-surface px-2.5 py-1.5 text-xs text-muted-2 transition-colors hover:bg-surface-active hover:text-fg disabled:opacity-50"
        :disabled="removing"
        :aria-busy="removing"
        data-gamepad-driver-remove
        @click="remove"
      >
        {{ removing ? t("gamepadDriver.removing") : t("gamepadDriver.remove") }}
      </button>
      <button
        type="button"
        class="flex items-center gap-1.5 text-xs text-accent hover:underline"
        @click="openHelp('gamepadDriver')"
      >
        <CircleQuestionMark :size="13" aria-hidden="true" />
        {{ t("gamepadDriver.help") }}
      </button>
    </div>
    <p v-if="info.installed && info.byPadboard" class="text-xs text-muted">
      {{ t("gamepadDriver.removeHint") }}
    </p>
    <p
      v-if="removed && !info.installed && !info.restartPending"
      class="text-sm text-cat-teal"
      data-gamepad-driver-removed
    >
      {{ t("gamepadDriver.removed") }}
    </p>
    <p v-if="error" class="text-sm text-cat-red" data-gamepad-driver-card-error>{{ error }}</p>
    <GamepadDriverDialog
      v-if="installing"
      :version="info.version"
      @close="installing = false"
      @installed="installed"
    />
  </BaseCard>
</template>
