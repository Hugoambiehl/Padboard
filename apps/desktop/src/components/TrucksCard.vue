<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Truck } from "lucide-vue-next";
import BaseCard from "./BaseCard.vue";
import {
  addTrucksFolder,
  forgetTrucksFolder,
  getTrucks,
  installTrucksModule,
  removeTrucksModule,
} from "../commands";
import { pickFolder } from "../editor/fileDialog";
import type { GameView, InstallError, TrucksView } from "../types/trucks";
import { errorStillHolds, TRUCKS_POLL_MS } from "../trucks";

const { t } = useI18n();
const view = ref<TrucksView | null>(null);
const busy = ref<string | null>(null);
const error = ref<string | null>(null);
/** The code of `error`, to drop it when it no longer holds. */
const errorCode = ref<InstallError["code"] | null>(null);

// The game's coming and going is an event; the card also reads the state
// again while shown and on focus, so it never keeps an old one (section
// 38: « Connecté » stayed 40 s after the game closed on Windows).
let unlisten: UnlistenFn | undefined;
let timer: ReturnType<typeof setInterval> | undefined;
onMounted(async () => {
  unlisten = await listen("trucks", () => void refresh(true));
  timer = setInterval(() => void refresh(), TRUCKS_POLL_MS);
  window.addEventListener("focus", onFocus);
  await refresh();
});
onUnmounted(() => {
  unlisten?.();
  clearInterval(timer);
  window.removeEventListener("focus", onFocus);
});

const onFocus = () => void refresh();

async function refresh(fromEvent = false) {
  if (busy.value !== null) return;
  try {
    const next = await getTrucks(fromEvent === true);
    if (busy.value !== null) return;
    view.value = next;
    if (!errorStillHolds(errorCode.value, next)) {
      error.value = null;
      errorCode.value = null;
    }
  } catch (e) {
    console.error("cannot read the ETS2 / ATS games", e);
  }
}

function message(e: unknown): string {
  const err = e as InstallError;
  switch (err?.code) {
    case "notAGame":
    case "inUse":
      return t(`trucks.errors.${err.code}`);
    case "permission":
    case "io":
      return t(`trucks.errors.${err.code}`, { detail: err.detail });
    case "download": {
      const r = err.reason;
      return r.code === "noKey" || r.code === "notPublished"
        ? t(`trucks.errors.download.${r.code}`)
        : t(`trucks.errors.download.${r.code}`, { detail: r.detail });
    }
    default:
      return String(e);
  }
}

async function run(key: string, work: () => Promise<TrucksView>) {
  busy.value = key;
  error.value = null;
  errorCode.value = null;
  try {
    view.value = await work();
  } catch (e) {
    error.value = message(e);
    errorCode.value = (e as InstallError)?.code ?? null;
  } finally {
    busy.value = null;
  }
}

async function chooseFolder() {
  const folder = await pickFolder({ title: t("trucks.chooseTitle") });
  if (folder) await run("add", () => addTrucksFolder(folder));
}

function moduleText(g: GameView): string {
  if (g.module.kind === "absent") return t("trucks.module.absent");
  if (g.module.version === null) return t("trucks.module.installed");
  return g.current
    ? t("trucks.module.current", { version: g.module.version })
    : t("trucks.module.other", { version: g.module.version });
}

const connected = computed(() => view.value?.connected ?? null);
const anyModule = computed(() => view.value?.games.some((g) => g.module.kind !== "absent"));
</script>

<template>
  <BaseCard :title="t('trucks.title')" :icon="Truck">
    <p class="text-xs leading-relaxed text-muted">{{ t("trucks.intro") }}</p>
    <template v-if="view">
      <p v-if="view.games.length === 0" class="text-sm text-muted" data-trucks-none>
        {{ t("trucks.none") }}
      </p>
      <ul class="flex flex-col gap-2">
        <li
          v-for="g in view.games"
          :key="g.folder"
          class="flex flex-col gap-2 rounded-xl border border-line-2 p-3"
          :data-trucks-game="g.game"
        >
          <div class="flex items-center justify-between gap-2">
            <span class="flex items-center gap-2 text-sm font-medium">
              <span
                class="size-2 shrink-0 rounded-full"
                :class="
                  connected?.folder === g.folder
                    ? 'bg-cat-teal'
                    : g.module.kind === 'absent'
                      ? 'bg-[#3A3D47]'
                      : 'bg-cat-orange'
                "
              />
              {{ t(`trucks.games.${g.game}`) }}
            </span>
            <span class="text-xs text-muted">
              {{ g.steam ? t("trucks.steam") : t("trucks.chosen") }}
            </span>
          </div>
          <p class="truncate text-xs text-muted" :title="g.folder">{{ g.folder }}</p>
          <p
            class="text-xs"
            :class="g.current ? 'text-cat-teal' : 'text-muted-2'"
            data-trucks-module
          >
            {{ moduleText(g) }}
          </p>
          <div class="flex flex-wrap gap-2">
            <button
              v-if="!g.current"
              type="button"
              class="rounded-[10px] bg-accent px-3 py-1.5 text-sm font-semibold text-bg hover:opacity-90 disabled:opacity-50"
              :disabled="busy !== null"
              data-trucks-install
              @click="run(`install:${g.folder}`, () => installTrucksModule(g.folder))"
            >
              {{ g.module.kind === "absent" ? t("trucks.install") : t("trucks.update") }}
            </button>
            <button
              v-if="g.module.kind !== 'absent'"
              type="button"
              class="rounded-[10px] border border-line-2 px-3 py-1.5 text-sm hover:bg-surface-active disabled:opacity-50"
              :disabled="busy !== null"
              data-trucks-remove
              @click="run(`remove:${g.folder}`, () => removeTrucksModule(g.folder))"
            >
              {{ t("trucks.remove") }}
            </button>
            <button
              v-if="!g.steam && g.module.kind === 'absent'"
              type="button"
              class="rounded-[10px] px-3 py-1.5 text-sm text-muted-2 hover:bg-surface-active disabled:opacity-50"
              :disabled="busy !== null"
              data-trucks-forget
              @click="run(`forget:${g.folder}`, () => forgetTrucksFolder(g.folder))"
            >
              {{ t("trucks.forget") }}
            </button>
          </div>
        </li>
      </ul>
      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          class="rounded-[10px] border border-line-2 px-3 py-1.5 text-sm hover:bg-surface-active disabled:opacity-50"
          :disabled="busy !== null"
          data-trucks-choose
          @click="chooseFolder"
        >
          {{ t("trucks.choose") }}
        </button>
        <span v-if="error" class="text-xs text-cat-red" data-trucks-error>{{ error }}</span>
      </div>
      <template v-if="connected">
        <p class="text-sm text-cat-teal" data-trucks-connected>
          {{ t("trucks.connected", { game: t(`trucks.games.${connected.game}`) }) }}
        </p>
        <p class="text-xs leading-relaxed text-muted">{{ t("trucks.inFront") }}</p>
      </template>
      <p v-else-if="anyModule" class="text-xs leading-relaxed text-muted">
        {{ t("trucks.waiting") }}
      </p>
    </template>
  </BaseCard>
</template>
