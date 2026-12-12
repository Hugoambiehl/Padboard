<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Flag } from "lucide-vue-next";
import BaseCard from "./BaseCard.vue";
import { getF1, openHelp, setF1 } from "../commands";
import { F1_GAME_PORT, F1_POLL_MS, dot, parsePort, parsePorts, statusKey } from "../f1";
import type { F1SettingsError, F1View } from "../types/f1";

const { t } = useI18n();
const view = ref<F1View | null>(null);
const port = ref(String(F1_GAME_PORT));
const forward = ref("");
const broadcast = ref(false);
const busy = ref(false);
const error = ref<string | null>(null);

let unlisten: UnlistenFn | undefined;
let timer: ReturnType<typeof setInterval> | undefined;
onMounted(async () => {
  unlisten = await listen("f1", () => void refresh());
  timer = setInterval(() => void refresh(), F1_POLL_MS);
  window.addEventListener("focus", onFocus);
  await refresh();
  reset();
});
onUnmounted(() => {
  unlisten?.();
  clearInterval(timer);
  window.removeEventListener("focus", onFocus);
});
const onFocus = () => void refresh();

async function refresh() {
  try {
    view.value = await getF1();
  } catch (e) {
    console.error("cannot read the F1 telemetry status", e);
  }
}

/** The fields back to the saved settings, without the last error. */
function reset() {
  error.value = null;
  if (!view.value) return;
  port.value = String(view.value.port);
  forward.value = view.value.forward.join(", ");
  broadcast.value = view.value.broadcast;
}

// The error is about what was typed: typing again clears it (test plan 41,
// rc.4: it stayed after « Annuler »).
watch([port, forward, broadcast], () => {
  error.value = null;
});

const parsedPort = computed(() => parsePort(port.value));
const parsedForward = computed(() => parsePorts(forward.value));
const changed = computed(
  () =>
    view.value !== null &&
    // Something unreadable counts as a change: saving says what is wrong.
    (parsedPort.value !== view.value.port ||
      broadcast.value !== view.value.broadcast ||
      parsedForward.value === null ||
      parsedForward.value.join(",") !== view.value.forward.join(",")),
);

async function save(enabled: boolean) {
  if (!view.value) return;
  if (parsedPort.value === null || parsedForward.value === null) {
    error.value = t("f1.errors.port");
    return;
  }
  busy.value = true;
  error.value = null;
  try {
    view.value = await setF1({
      enabled,
      port: parsedPort.value,
      forward: parsedForward.value,
      broadcast: broadcast.value,
    });
    reset();
  } catch (e) {
    error.value = t(`f1.errors.${e as F1SettingsError}`);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <BaseCard :title="t('f1.title')" :icon="Flag">
    <p class="text-xs leading-relaxed text-muted">{{ t("f1.intro") }}</p>
    <template v-if="view">
      <div class="flex items-center gap-2 text-sm">
        <span class="size-2 shrink-0 rounded-full" :class="dot(view.status)" />
        <span data-f1-status>{{
          t(`f1.status.${statusKey(view.status)}`, {
            port: view.port,
            format: view.status.state === "receiving" ? view.status.format : "",
          })
        }}</span>
      </div>
      <p v-if="!view.live" class="text-xs text-muted">{{ t("f1.simulated") }}</p>

      <label class="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          class="accent-accent"
          :checked="view.enabled"
          :disabled="busy"
          data-f1-enabled
          @change="save(($event.target as HTMLInputElement).checked)"
        />
        {{ t("f1.enabled") }}
      </label>

      <form class="flex flex-col gap-3" @submit.prevent="save(view.enabled)">
        <label class="flex flex-col gap-1.5 text-xs text-muted">
          {{ t("f1.port") }}
          <input
            v-model="port"
            class="field w-32"
            inputmode="numeric"
            maxlength="5"
            autocomplete="off"
            data-f1-port
          />
        </label>
        <label class="flex flex-col gap-1.5 text-xs text-muted">
          {{ t("f1.forward") }}
          <input
            v-model="forward"
            class="field"
            :placeholder="t('f1.forwardPlaceholder')"
            autocomplete="off"
            data-f1-forward
          />
        </label>
        <p class="text-xs leading-relaxed text-muted-2">{{ t("f1.forwardHint") }}</p>
        <label class="flex items-start gap-2 text-sm">
          <input
            v-model="broadcast"
            type="checkbox"
            class="mt-0.5 accent-accent"
            data-f1-broadcast
          />
          <span class="flex flex-col gap-0.5">
            {{ t("f1.broadcast") }}
            <span class="text-xs leading-relaxed text-muted-2">{{ t("f1.broadcastHint") }}</span>
          </span>
        </label>
        <div v-if="changed" class="flex flex-wrap items-center gap-2">
          <button
            type="submit"
            class="rounded-[10px] bg-accent px-3.5 py-2 text-sm font-semibold text-bg hover:opacity-90 disabled:opacity-50"
            :disabled="busy"
            data-f1-save
          >
            {{ t("f1.save") }}
          </button>
          <button
            type="button"
            class="rounded-[10px] border border-line-2 px-3 py-2 text-sm hover:bg-surface-active"
            data-f1-cancel
            @click="reset"
          >
            {{ t("f1.cancel") }}
          </button>
        </div>
        <!-- Right under the buttons: further down it was out of view, and
             « Enregistrer » looked like it did nothing (test plan 41). -->
        <p v-if="error" class="text-xs text-cat-red" role="alert" data-f1-error>{{ error }}</p>
      </form>
      <p class="text-xs leading-relaxed text-muted" data-f1-game-settings>
        {{ t("f1.gameSettings", { port: view.port }) }}
      </p>
      <p class="text-xs leading-relaxed text-muted" data-f1-aeternum>
        {{ t("f1.aeternum") }}
      </p>
      <button
        type="button"
        class="self-start text-xs text-accent hover:underline"
        @click="openHelp('f1')"
      >
        {{ t("f1.guide") }}
      </button>
    </template>
  </BaseCard>
</template>

<style scoped>
@reference "../style.css";
.field {
  @apply rounded-[10px] border border-[#2A2D36] bg-bg px-3 py-2 text-sm text-fg outline-none focus:border-accent;
}
</style>
