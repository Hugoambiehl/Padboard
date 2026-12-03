<script setup lang="ts">
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { KeyRound, Plus, X } from "lucide-vue-next";
import DraftInput from "./DraftInput.vue";
import { storeSecret } from "../../commands";
import { HttpMethod, type HttpAction, type HttpHeader } from "../../generated/types";

// An HTTP request (#37). A secret header value (a token) is sent once to
// the PC, which keeps it apart and never gives it back: the action only
// holds its id.
const props = defineProps<{ params: HttpAction }>();
const emit = defineEmits<{ change: [params: HttpAction, commit: boolean] }>();
const { t } = useI18n();

const METHODS = Object.values(HttpMethod);
/** A GET request has no body. */
const hasBody = computed(() => props.params.method !== HttpMethod.Get);

function set(patch: Partial<HttpAction>, commit = true) {
  emit("change", { ...props.params, ...patch }, commit);
}
function setHeaders(headers: HttpHeader[], commit = true) {
  set({ headers }, commit);
}
function setHeader(index: number, header: HttpHeader, commit = true) {
  setHeaders(
    (props.params.headers ?? []).map((h, i) => (i === index ? header : h)),
    commit,
  );
}
const headers = () => props.params.headers ?? [];

/** Headers whose secret is being typed (again). */
const typing = ref<Record<number, string>>({});
function makeSecret(index: number, secret: boolean) {
  const header = headers()[index]!;
  if (secret) {
    typing.value[index] = header.value ?? "";
    setHeader(index, { name: header.name });
  } else {
    delete typing.value[index];
    setHeader(index, { name: header.name, value: "" });
  }
}
async function saveSecret(index: number) {
  const value = typing.value[index];
  if (value === undefined || value === "") return;
  const secretId = await storeSecret(value);
  delete typing.value[index];
  setHeader(index, { name: headers()[index]!.name, secretId });
}

/** The timeout in seconds, as typed. */
function setTimeout(text: string) {
  const seconds = Number(text.replace(",", "."));
  const timeoutMs =
    text.trim() === "" || !Number.isFinite(seconds) ? undefined : Math.round(seconds * 1000);
  set({ timeoutMs }, false);
}
</script>

<template>
  <div class="flex flex-col gap-3" data-http-form>
    <div class="flex gap-2">
      <label class="flex flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.http.method") }}
        <select
          class="control"
          :value="params.method"
          data-field="method"
          @change="
            set({ method: ($event.target as HTMLSelectElement).value as HttpAction['method'] })
          "
        >
          <option v-for="m in METHODS" :key="m" :value="m">{{ m }}</option>
        </select>
      </label>
      <label class="flex min-w-0 flex-1 flex-col gap-1.5 text-xs text-muted">
        {{ t("actions.form.http.url") }}
        <DraftInput
          class="control"
          data-field="url"
          :value="params.url"
          :maxlength="2048"
          placeholder="http://homeassistant.local:8123/api/…"
          @input="(url: string) => set({ url }, false)"
        />
      </label>
    </div>

    <div class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.http.headers") }}
      <div
        v-for="(header, i) in params.headers ?? []"
        :key="i"
        class="flex flex-col gap-1.5 rounded-[10px] border border-line-2 p-2"
        :data-header="i"
      >
        <div class="flex items-center gap-1.5">
          <DraftInput
            class="control min-w-0 flex-1"
            data-field="headerName"
            :value="header.name"
            :maxlength="256"
            placeholder="Authorization"
            @input="(name: string) => setHeader(i, { ...header, name }, false)"
          />
          <button
            type="button"
            class="icon"
            :class="header.secretId || typing[i] !== undefined ? 'text-accent' : 'text-muted-2'"
            :aria-pressed="!!header.secretId || typing[i] !== undefined"
            :title="t('actions.form.http.secret')"
            :aria-label="t('actions.form.http.secret')"
            data-secret-toggle
            @click="makeSecret(i, !(header.secretId || typing[i] !== undefined))"
          >
            <KeyRound :size="14" aria-hidden="true" />
          </button>
          <button
            type="button"
            class="icon text-muted-2"
            :title="t('actions.form.http.removeHeader')"
            :aria-label="t('actions.form.http.removeHeader')"
            @click="
              typing = {};
              setHeaders(headers().filter((_, j) => j !== i));
            "
          >
            <X :size="14" aria-hidden="true" />
          </button>
        </div>
        <DraftInput
          v-if="typing[i] !== undefined"
          class="control"
          type="password"
          data-field="headerSecret"
          :value="typing[i] ?? ''"
          :maxlength="4096"
          :placeholder="t('actions.form.http.secretPlaceholder')"
          @input="(v: string) => (typing[i] = v)"
          @commit="saveSecret(i)"
        />
        <span
          v-else-if="header.secretId"
          class="control flex items-center justify-between gap-2 text-muted"
          data-secret-saved
        >
          <span class="truncate">{{ t("actions.form.http.secretSaved") }}</span>
          <button type="button" class="shrink-0 text-xs text-accent" @click="typing[i] = ''">
            {{ t("actions.form.http.replace") }}
          </button>
        </span>
        <DraftInput
          v-else
          class="control"
          data-field="headerValue"
          :value="header.value ?? ''"
          :maxlength="4096"
          :placeholder="t('actions.form.http.valuePlaceholder')"
          @input="(value: string) => setHeader(i, { ...header, value }, false)"
        />
      </div>
      <button
        v-if="headers().length < 16"
        type="button"
        class="small self-start"
        data-add-header
        @click="setHeaders([...headers(), { name: '', value: '' }])"
      >
        <Plus :size="14" aria-hidden="true" />{{ t("actions.form.http.addHeader") }}
      </button>
      <p class="text-xs leading-relaxed text-muted-2">{{ t("actions.form.http.secretHint") }}</p>
    </div>

    <label v-if="hasBody" class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.http.body") }}
      <DraftInput
        multiline
        class="control font-mono text-xs"
        data-field="body"
        :value="params.body ?? ''"
        :maxlength="65536"
        placeholder='{"entity_id": "light.bureau"}'
        @input="(body) => set({ body: body || undefined }, false)"
      />
    </label>

    <label class="flex flex-col gap-1.5 text-xs text-muted">
      {{ t("actions.form.timeout") }}
      <DraftInput
        class="control w-24"
        data-field="timeout"
        :value="params.timeoutMs === undefined ? '' : String(params.timeoutMs / 1000)"
        placeholder="5"
        @input="setTimeout"
      />
    </label>
    <p class="text-xs leading-relaxed text-muted-2">{{ t("actions.form.http.hint") }}</p>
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
  @apply flex size-7 shrink-0 items-center justify-center rounded-lg border border-line-2 hover:bg-surface-active disabled:pointer-events-none disabled:opacity-35;
}
</style>
