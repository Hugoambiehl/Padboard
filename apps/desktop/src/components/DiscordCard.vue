<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Headset } from "lucide-vue-next";
import BaseCard from "./BaseCard.vue";
import CopyField from "./CopyField.vue";
import { authorizeDiscord, forgetDiscord, getDiscord, openHelp, setDiscord } from "../commands";
import { DISCORD_POLL_MS, DISCORD_REDIRECT, dot, step, validClientId } from "../discord";
import type { DiscordView } from "../types/discord";

const { t } = useI18n();
const view = ref<DiscordView | null>(null);
const clientId = ref("");
const secret = ref("");
const busy = ref(false);
const error = ref<string | null>(null);
/** The application form, shown until set up, then on demand. */
const editing = ref(false);

let unlisten: UnlistenFn | undefined;
let timer: ReturnType<typeof setInterval> | undefined;
onMounted(async () => {
  unlisten = await listen("discord", () => void refresh());
  timer = setInterval(() => void refresh(), DISCORD_POLL_MS);
  window.addEventListener("focus", onFocus);
  await refresh();
  clientId.value = view.value?.clientId ?? "";
});
onUnmounted(() => {
  unlisten?.();
  clearInterval(timer);
  window.removeEventListener("focus", onFocus);
});
const onFocus = () => void refresh();

async function refresh() {
  try {
    view.value = await getDiscord();
  } catch (e) {
    console.error("cannot read the Discord status", e);
  }
}

const current = computed(() => (view.value ? step(view.value) : null));
const showForm = computed(() => current.value === "application" || editing.value);
const canSave = computed(
  () =>
    validClientId(clientId.value) &&
    (secret.value.trim() !== "" ||
      (view.value?.hasSecret === true && clientId.value.trim() === view.value.clientId)),
);
const problem = computed(() =>
  view.value?.status.state === "needsAuthorization" ? view.value.status.problem : null,
);

async function save() {
  busy.value = true;
  error.value = null;
  try {
    view.value = await setDiscord(clientId.value.trim(), secret.value.trim() || undefined);
    secret.value = "";
    editing.value = false;
  } catch (e) {
    error.value = t(String(e).includes("secret") ? "discord.badSecret" : "discord.badId");
  } finally {
    busy.value = false;
  }
}

async function forget() {
  busy.value = true;
  try {
    view.value = await forgetDiscord();
    clientId.value = "";
    secret.value = "";
    editing.value = false;
  } finally {
    busy.value = false;
  }
}

async function authorize() {
  error.value = null;
  await authorizeDiscord();
  await refresh();
}
</script>

<template>
  <BaseCard :title="t('discord.title')" :icon="Headset">
    <p class="text-xs leading-relaxed text-muted">{{ t("discord.intro") }}</p>
    <template v-if="view">
      <div class="flex items-center gap-2 text-sm">
        <span class="size-2 shrink-0 rounded-full" :class="dot(view)" />
        <span data-discord-status>{{ t(`discord.status.${view.status.state}`) }}</span>
      </div>

      <form v-if="showForm" class="flex flex-col gap-3" @submit.prevent="save">
        <ol class="flex list-decimal flex-col gap-2 pl-5 text-xs leading-relaxed text-muted">
          <li>
            {{ t("discord.steps.create") }}
            <button
              type="button"
              class="ml-1 text-accent hover:underline"
              @click="openHelp('discordPortal')"
            >
              {{ t("discord.steps.portal") }}
            </button>
          </li>
          <li>
            <div class="flex flex-col gap-1.5">
              {{ t("discord.steps.redirect") }}
              <CopyField :value="DISCORD_REDIRECT" />
            </div>
          </li>
          <li>{{ t("discord.steps.copy") }}</li>
        </ol>
        <label class="flex flex-col gap-1.5 text-xs text-muted">
          {{ t("discord.clientId") }}
          <input
            v-model="clientId"
            class="field"
            inputmode="numeric"
            maxlength="25"
            autocomplete="off"
            data-discord-client-id
          />
        </label>
        <label class="flex flex-col gap-1.5 text-xs text-muted">
          {{ t("discord.secret") }}
          <input
            v-model="secret"
            class="field"
            type="password"
            maxlength="128"
            autocomplete="off"
            :placeholder="view.hasSecret ? t('discord.secretSaved') : ''"
            data-discord-secret
          />
        </label>
        <p class="text-xs leading-relaxed text-muted-2">{{ t("discord.secretNote") }}</p>
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="submit"
            class="rounded-[10px] bg-accent px-3.5 py-2 text-sm font-semibold text-bg hover:opacity-90 disabled:opacity-50"
            :disabled="busy || !canSave"
            data-discord-save
          >
            {{ t("discord.save") }}
          </button>
          <button
            v-if="editing"
            type="button"
            class="rounded-[10px] border border-line-2 px-3 py-2 text-sm hover:bg-surface-active"
            @click="editing = false"
          >
            {{ t("discord.cancel") }}
          </button>
        </div>
      </form>

      <template v-if="!showForm">
        <template v-if="current === 'authorize'">
          <p class="text-xs leading-relaxed text-muted">{{ t("discord.authorizeHint") }}</p>
          <p v-if="problem" class="text-xs text-cat-red" data-discord-problem>
            {{ t(`discord.problems.${problem}`) }}
          </p>
          <button
            type="button"
            class="self-start rounded-[10px] bg-accent px-3.5 py-2 text-sm font-semibold text-bg hover:opacity-90 disabled:opacity-50"
            :disabled="view.status.state === 'authorizing'"
            data-discord-authorize
            @click="authorize"
          >
            {{ t("discord.authorize") }}
          </button>
        </template>
        <p v-else-if="current === 'closed'" class="text-xs leading-relaxed text-muted">
          {{ view.live ? t("discord.closedHint") : t("discord.simulated") }}
        </p>
        <p v-else-if="current === 'ready'" class="text-xs leading-relaxed text-muted">
          {{ t("discord.readyHint") }}
        </p>
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            class="rounded-[10px] border border-line-2 px-3 py-1.5 text-sm hover:bg-surface-active disabled:opacity-50"
            :disabled="busy"
            data-discord-edit
            @click="
              clientId = view.clientId;
              editing = true;
            "
          >
            {{ t("discord.edit") }}
          </button>
          <button
            type="button"
            class="rounded-[10px] px-3 py-1.5 text-sm text-muted-2 hover:bg-surface-active disabled:opacity-50"
            :disabled="busy"
            data-discord-forget
            @click="forget"
          >
            {{ t("discord.forget") }}
          </button>
        </div>
      </template>
      <span v-if="error" class="text-xs text-cat-red" data-discord-error>{{ error }}</span>
      <button
        type="button"
        class="self-start text-xs text-accent hover:underline"
        @click="openHelp('discord')"
      >
        {{ t("discord.guide") }}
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
