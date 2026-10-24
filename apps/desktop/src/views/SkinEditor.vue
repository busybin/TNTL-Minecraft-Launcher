<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { api, type AccountView, type SkinSource } from "../api";
import SkinHead from "../components/SkinHead.vue";
import SkinPreview from "../components/SkinPreview.vue";
import SkinBrowser from "./SkinBrowser.vue";
import { t } from "../i18n";

const props = defineProps<{ account: AccountView }>();
const emit = defineEmits<{ close: []; changed: [] }>();

const current = ref<AccountView>({ ...props.account });
const skin = ref<ArrayBuffer | null>(null);
const cape = ref<ArrayBuffer | null>(null);
const skinUrl = ref<string | null>(null);
const capeUrl = ref<string | null>(null);
const busy = ref(false);
const error = ref<string | null>(null);
const status = ref<string | null>(null);
const defaults = ref<Array<{ key: string; bytes: ArrayBuffer | null }>>([]);
const elyNickname = ref("");
const elyBusy = ref(false);
const elyError = ref<string | null>(null);
const elyFound = ref<{ nickname: string; slim: boolean; bytes: ArrayBuffer } | null>(null);
const source = ref<SkinSource>("auto");
const browserOpen = ref(false);
const SOURCE_LABELS: Record<SkinSource, string> = {
  auto: "skin.sourceAuto",
  mojang: "skin.sourceMojang",
  ely: "skin.sourceEly",
};
const sources: SkinSource[] = ["auto", "mojang", "ely"];

async function loadDefaults() {
  try {
    const keys = await api.defaultSkins();
    defaults.value = await Promise.all(
      keys.map(async (key) => {
        try {
          return { key, bytes: await api.defaultSkinImage(key) };
        } catch {
          return { key, bytes: null };
        }
      }),
    );
  } catch {
    defaults.value = [];
  }
}

async function loadImages() {
  if (skinUrl.value) URL.revokeObjectURL(skinUrl.value);
  if (capeUrl.value) URL.revokeObjectURL(capeUrl.value);
  skinUrl.value = null;
  capeUrl.value = null;
  try {
    const bytes = await api.accountSkin(current.value.id);
    skin.value = bytes.byteLength ? bytes : null;
    skinUrl.value = skin.value ? URL.createObjectURL(new Blob([skin.value], { type: "image/png" })) : null;
  } catch {
    skin.value = null;
  }
  try {
    const bytes = await api.accountCape(current.value.id);
    cape.value = bytes.byteLength ? bytes : null;
    capeUrl.value = cape.value ? URL.createObjectURL(new Blob([cape.value], { type: "image/png" })) : null;
  } catch {
    cape.value = null;
  }
}

async function apply(next: Promise<AccountView>, message?: string) {
  busy.value = true;
  error.value = null;
  status.value = null;
  try {
    current.value = await next;
    await loadImages();
    emit("changed");
    if (message) status.value = message;
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}

async function chooseSkin() {
  const path = await api.pickFile(t("skin.chooseFile"), ["png"]);
  if (!path) return;
  await apply(api.setAccountSkin(current.value.id, path, current.value.skin_model), t("skin.uploaded"));
}

async function chooseDefault(key: string) {
  await apply(api.setDefaultSkin(current.value.id, key), t("skin.defaultApplied"));
}

async function lookupEly() {
  const nickname = elyNickname.value.trim();
  if (!nickname) return;
  elyBusy.value = true;
  elyError.value = null;
  elyFound.value = null;
  try {
    const found = await api.previewOnlineSkin(nickname, source.value);
    elyFound.value = {
      nickname: found.name,
      slim: found.slim,
      bytes: new Uint8Array(found.skin).buffer as ArrayBuffer,
    };
  } catch (cause) {
    elyError.value = String(cause);
  } finally {
    elyBusy.value = false;
  }
}

async function useEly() {
  if (!elyFound.value) return;
  await apply(api.applyOnlineSkin(current.value.id, elyFound.value.nickname, source.value), t("skin.onlineApplied"));
}

async function onBrowserPick(payload: { nickname: string | null; skin: ArrayBuffer; slim: boolean; source: string }) {
  browserOpen.value = false;
  if (payload.nickname) {
    await apply(api.applyOnlineSkin(current.value.id, payload.nickname, "auto"), t("skin.onlineApplied"));
    return;
  }
  await apply(
    api.applyGallerySkin(current.value.id, Array.from(new Uint8Array(payload.skin)), payload.slim),
    t("skin.onlineApplied"),
  );
}

async function chooseModel(model: "wide" | "slim") {
  if (model === current.value.skin_model) return;
  await apply(api.updateAccount(current.value.id, model, null));
}

async function toggleApply() {
  await apply(api.updateAccount(current.value.id, null, !current.value.apply_skin));
}

async function clearSkin() {
  if (!window.confirm(t("skin.clearConfirm", { name: current.value.name }))) return;
  await apply(api.clearAccountSkin(current.value.id), t("skin.cleared"));
}

async function refresh() {
  await apply(api.refreshAccount(current.value.id), t("skin.refreshed"));
}

async function chooseCape(id: string | null) {
  await apply(api.setAccountCape(current.value.id, id));
}

const kindLabel = computed(() =>
  current.value.microsoft ? t("accounts.microsoft") : t("accounts.offline"),
);

onMounted(() => {
  void loadImages();
  void loadDefaults();
});
onUnmounted(() => {
  if (skinUrl.value) URL.revokeObjectURL(skinUrl.value);
  if (capeUrl.value) URL.revokeObjectURL(capeUrl.value);
});
</script>

<template>
  <div class="dialog-overlay" @click.self="emit('close')">
    <section class="skin-dialog">
      <header class="skin-head">
        <div>
          <h3>{{ t("skin.title", { name: current.name }) }}</h3>
          <p class="hint">{{ kindLabel }}</p>
        </div>
        <button class="icon" :title="t('action.close')" @click="emit('close')">✕</button>
      </header>

      <div class="skin-body">
        <div class="skin-preview">
          <SkinPreview :skin="skinUrl" :cape="capeUrl" :model="current.skin_model" />
        </div>

        <div class="skin-controls">
          <div class="skin-row">
            <span class="label">{{ t("skin.file") }}</span>
            <div class="row-actions">
              <button class="ghost small" :disabled="busy" @click="chooseSkin">
                {{ current.has_skin ? t("skin.replace") : t("skin.upload") }}
              </button>
              <button v-if="current.has_skin" class="ghost small danger" :disabled="busy" @click="clearSkin">
                {{ t("skin.clear") }}
              </button>
            </div>
          </div>

          <div v-if="!current.microsoft && defaults.length" class="skin-row column">
            <span class="label">{{ t("skin.defaults") }}</span>
            <div class="default-grid">
              <button
                v-for="entry in defaults"
                :key="entry.key"
                class="default-chip"
                :disabled="busy"
                :title="t(`skin.default.${entry.key}`)"
                @click="chooseDefault(entry.key)"
              >
                <SkinHead :bytes="entry.bytes" :size="34" />
                <span>{{ t(`skin.default.${entry.key}`) }}</span>
              </button>
            </div>
            <p class="hint">{{ t("skin.defaultsHint") }}</p>
          </div>

          <div v-if="!current.microsoft" class="skin-row column">
            <span class="label">{{ t("skin.online") }}</span>
            <div class="online-row">
              <input
                v-model="elyNickname"
                maxlength="16"
                spellcheck="false"
                :placeholder="t('skin.onlinePlaceholder')"
                @keyup.enter="lookupEly"
              />
              <select v-model="source" class="online-source" :title="t('skin.source')">
                <option v-for="entry in sources" :key="entry" :value="entry">{{ t(SOURCE_LABELS[entry]) }}</option>
              </select>
              <button class="ghost small" :disabled="elyBusy || !elyNickname.trim()" @click="lookupEly">
                {{ elyBusy ? t("editor.working") : t("skin.onlineLookup") }}
              </button>
            </div>
            <p class="hint">{{ t("skin.onlineHint") }}</p>
            <button class="ghost small browse" @click="browserOpen = true">
              {{ t("skin.browse") }}
            </button>
            <p v-if="elyError" class="error">{{ elyError }}</p>
            <div v-if="elyFound" class="online-found">
              <SkinHead :bytes="elyFound.bytes" :size="40" />
              <div class="online-meta">
                <strong>{{ elyFound.nickname }}</strong>
                <span class="hint">
                  {{ t("skin.onlineModel", { model: elyFound.slim ? t("skin.slim") : t("skin.wide") }) }}
                </span>
              </div>
              <button class="primary small" :disabled="busy" @click="useEly">{{ t("skin.onlineUse") }}</button>
            </div>
          </div>

          <div class="skin-row">
            <span class="label">{{ t("skin.model") }}</span>
            <div class="segmented">
              <button :class="{ active: current.skin_model === 'wide' }" @click="chooseModel('wide')">
                {{ t("skin.wide") }}
              </button>
              <button :class="{ active: current.skin_model === 'slim' }" @click="chooseModel('slim')">
                {{ t("skin.slim") }}
              </button>
            </div>
          </div>

          <div v-if="!current.microsoft" class="skin-row column">
            <div class="toggle-line">
              <div>
                <span class="label">{{ t("skin.applyOffline") }}</span>
                <p class="hint">{{ t("skin.applyOfflineHint") }}</p>
              </div>
              <button class="toggle-btn" :class="{ on: current.apply_skin }" @click="toggleApply">
                {{ current.apply_skin ? t("editor.enabled") : t("editor.disabled") }}
              </button>
            </div>
          </div>

          <div v-if="current.microsoft" class="skin-row column">
            <span class="label">{{ t("skin.cape") }}</span>
            <div class="cape-list">
              <button class="cape-chip" :class="{ active: !current.cape }" @click="chooseCape(null)">
                {{ t("skin.noCape") }}
              </button>
              <button
                v-for="entry in current.capes"
                :key="entry.id"
                class="cape-chip"
                :class="{ active: entry.active }"
                @click="chooseCape(entry.id)"
              >
                {{ entry.alias || entry.id.slice(0, 8) }}
              </button>
              <span v-if="!current.capes.length" class="hint">{{ t("skin.noCapes") }}</span>
            </div>
          </div>

          <div v-if="current.microsoft" class="skin-row">
            <span class="label">{{ t("skin.account") }}</span>
            <button class="ghost small" :disabled="busy" @click="refresh">{{ t("skin.refresh") }}</button>
          </div>

          <p v-if="error" class="error">{{ error }}</p>
          <p v-if="status" class="hint">{{ status }}</p>
        </div>
      </div>
    </section>
    <SkinBrowser v-if="browserOpen" @close="browserOpen = false" @picked="onBrowserPick" />
  </div>
</template>

<style scoped>
.dialog-overlay {
  position: fixed;
  inset: 0;
  z-index: 26;
  display: grid;
  place-items: center;
  padding: 32px;
  background: var(--overlay);
  backdrop-filter: blur(6px);
}

.skin-dialog {
  width: min(760px, 100%);
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 20px;
  border-radius: 20px;
  border: 1px solid var(--border-strong);
  background: linear-gradient(180deg, var(--dialog-a), var(--dialog-b));
  box-shadow: 0 30px 80px rgba(0, 0, 0, 0.6);
}

.skin-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.skin-head h3 {
  margin: 0;
  font-size: 15px;
}

.skin-body {
  display: grid;
  grid-template-columns: 1.05fr 1fr;
  gap: 18px;
}

.skin-preview {
  border-radius: 16px;
  border: 1px solid var(--border);
  background:
    radial-gradient(circle at 50% 20%, var(--surface-4), transparent 70%),
    var(--field-soft);
  overflow: hidden;
}

.skin-controls {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.skin-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.skin-row.column {
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
}

.toggle-line {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.label {
  font-size: 12px;
  color: var(--muted);
}

.row-actions {
  display: flex;
  gap: 8px;
}

.segmented {
  display: inline-flex;
  padding: 3px;
  gap: 3px;
  border-radius: 10px;
  background: var(--field);
  border: 1px solid var(--border);
}

.segmented button {
  border: 0;
  background: transparent;
  padding: 5px 12px;
  border-radius: 7px;
  font-size: 12px;
}

.segmented button.active {
  background: var(--accent-soft);
  color: var(--accent);
}

.cape-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.default-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(78px, 1fr));
  gap: 6px;
}

.default-chip {
  flex-direction: column;
  gap: 5px;
  padding: 7px 4px;
  border-radius: 12px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--muted);
  font-size: 10.5px;
  line-height: 1.2;
}

.online-row {
  display: flex;
  gap: 8px;
}

.online-row input {
  flex: 1;
  min-width: 0;
  padding: 7px 10px;
  font-size: 12px;
}

.online-found {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px;
  border-radius: 12px;
  border: 1px solid rgba(92, 224, 140, 0.3);
  background: var(--accent-soft);
}

.online-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  min-width: 0;
  font-size: 12px;
}

.online-meta .hint {
  font-size: 10.5px;
}

.cape-chip {
  font-size: 11.5px;
  padding: 5px 10px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--muted);
}

.hint {
  margin: 0;
  font-size: 11.5px;
  color: var(--muted-2);
  line-height: 1.6;
}

.toggle-btn {
  flex: none;
  padding: 5px 12px;
  border-radius: 999px;
  font-size: 11px;
  color: var(--muted);
  background: var(--surface-3);
}

.toggle-btn.on {
  color: var(--accent);
  border-color: rgba(92, 224, 140, 0.4);
  background: rgba(92, 224, 140, 0.12);
}

.cape-chip.active {
  border-color: rgba(92, 224, 140, 0.4);
  color: var(--accent);
  background: var(--accent-soft);
}

@media (max-width: 760px) {
  .skin-body {
    grid-template-columns: 1fr;
  }
}
.online-source {
  max-width: 132px;
  font-size: 11.5px;
}

.browse {
  align-self: flex-start;
}
</style>
