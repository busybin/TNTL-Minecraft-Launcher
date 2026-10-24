<script setup lang="ts">
/**
 * Online skins: nickname lookup (Mojang first, ely.by as the fallback) and the
 * newest public uploads. Picking only hands the texture to the editor.
 */
import { onMounted, ref } from "vue";
import { api, type SkinSource } from "../api";
import SkinHead from "../components/SkinHead.vue";
import { t } from "../i18n";

const emit = defineEmits<{
  close: [];
  picked: [{ nickname: string | null; skin: ArrayBuffer; slim: boolean; source: string }];
}>();

interface Tile {
  id: number;
  time: number;
  bytes: ArrayBuffer;
}

interface Found extends Tile {
  name: string;
  nickname: string;
  slim: boolean;
  source: string;
}

const nickname = ref("");
const source = ref<SkinSource>("auto");
const lookupBusy = ref(false);
const lookupError = ref<string | null>(null);
const found = ref<Found | null>(null);

const page = ref(0);
const tiles = ref<Tile[]>([]);
const galleryBusy = ref(false);
const galleryError = ref<string | null>(null);
const selected = ref<Tile | null>(null);
const model = ref<"wide" | "slim">("wide");

const sources: SkinSource[] = ["auto", "mojang", "ely"];
const SOURCE_LABELS: Record<SkinSource, string> = {
  auto: "skin.sourceAuto",
  mojang: "skin.sourceMojang",
  ely: "skin.sourceEly",
};

function toBuffer(bytes: number[]): ArrayBuffer {
  return new Uint8Array(bytes).buffer as ArrayBuffer;
}

async function lookup() {
  const name = nickname.value.trim();
  if (!name) return;
  lookupBusy.value = true;
  lookupError.value = null;
  found.value = null;
  try {
    const result = await api.previewOnlineSkin(name, source.value);
    found.value = {
      id: 0,
      time: 0,
      name: result.name,
      nickname: result.nickname,
      slim: result.slim,
      source: result.source,
      bytes: toBuffer(result.skin),
    };
    selected.value = null;
    model.value = result.slim ? "slim" : "wide";
  } catch (cause) {
    lookupError.value = String(cause);
  } finally {
    lookupBusy.value = false;
  }
}

async function load(target: number) {
  galleryBusy.value = true;
  galleryError.value = null;
  try {
    const list = await api.skinGallery(target, 12);
    page.value = target;
    tiles.value = list.map((entry) => ({ id: entry.id, time: entry.time, bytes: toBuffer(entry.skin) }));
    if (!list.length) galleryError.value = t("skin.galleryEmpty");
  } catch (cause) {
    galleryError.value = String(cause);
  } finally {
    galleryBusy.value = false;
  }
}

function shuffle() {
  void load(Math.floor(Math.random() * 60));
}

function previous() {
  if (page.value > 0) void load(page.value - 1);
}

function next() {
  void load(page.value + 1);
}

function pickTile(tile: Tile) {
  selected.value = tile;
  found.value = null;
}

function useFound() {
  if (!found.value) return;
  const item = found.value;
  emit("picked", {
    nickname: item.nickname,
    skin: item.bytes,
    slim: item.slim,
    source: item.source,
  });
}

function useSelected() {
  if (!selected.value) return;
  emit("picked", {
    nickname: null,
    skin: selected.value.bytes,
    slim: model.value === "slim",
    source: "MineSkin",
  });
}

onMounted(() => void load(0));
</script>

<template>
  <div class="dialog-overlay" @click.self="emit('close')">
    <section class="browser">
      <header class="browser-head">
        <div>
          <h3>{{ t("skin.browserTitle") }}</h3>
          <p class="hint">{{ t("skin.browserSubtitle") }}</p>
        </div>
        <button class="icon" :title="t('action.close')" @click="emit('close')">✕</button>
      </header>

      <div class="lookup">
        <input
          v-model="nickname"
          maxlength="16"
          spellcheck="false"
          :placeholder="t('skin.onlinePlaceholder')"
          @keyup.enter="lookup"
        />
        <select v-model="source" :title="t('skin.source')">
          <option v-for="entry in sources" :key="entry" :value="entry">{{ t(SOURCE_LABELS[entry]) }}</option>
        </select>
        <button class="primary small" :disabled="lookupBusy || !nickname.trim()" @click="lookup">
          {{ lookupBusy ? t("skin.galleryLoading") : t("skin.onlineLookup") }}
        </button>
      </div>
      <p class="hint">{{ t("skin.onlineHint") }}</p>
      <p v-if="lookupError" class="error">{{ lookupError }}</p>

      <div v-if="found" class="found">
        <SkinHead :bytes="found.bytes" :size="40" />
        <div class="found-meta">
          <strong>{{ found.name }}</strong>
          <span class="hint">
            {{ t("skin.fromSource", { source: found.source }) }} ·
            {{ t("skin.onlineModel", { model: found.slim ? t("skin.slim") : t("skin.wide") }) }}
          </span>
        </div>
        <button class="primary small" @click="useFound">{{ t("skin.onlineUse") }}</button>
      </div>

      <section class="gallery">
        <header class="gallery-head">
          <span class="label">{{ t("skin.gallery") }}</span>
          <span class="hint">{{ t("skin.galleryPage", { page: page + 1 }) }}</span>
          <div class="gallery-actions">
            <button class="ghost small" :disabled="galleryBusy || page === 0" @click="previous">
              {{ t("skin.galleryPrev") }}
            </button>
            <button class="ghost small" :disabled="galleryBusy" @click="next">{{ t("skin.galleryNext") }}</button>
            <button class="ghost small" :disabled="galleryBusy" @click="shuffle">{{ t("skin.galleryShuffle") }}</button>
          </div>
        </header>
        <p v-if="galleryError" class="error">{{ galleryError }}</p>
        <div class="tiles" :class="{ busy: galleryBusy }">
          <button
            v-for="tile in tiles"
            :key="tile.id"
            class="tile"
            :class="{ active: selected?.id === tile.id }"
            @click="pickTile(tile)"
          >
            <SkinHead :bytes="tile.bytes" :size="52" />
          </button>
        </div>
        <p class="hint">{{ t("skin.galleryHint") }}</p>
      </section>

      <footer class="browser-foot">
        <div class="segmented">
          <button :class="{ active: model === 'wide' }" @click="model = 'wide'">{{ t("skin.wide") }}</button>
          <button :class="{ active: model === 'slim' }" @click="model = 'slim'">{{ t("skin.slim") }}</button>
        </div>
        <button class="primary small" :disabled="!selected" @click="useSelected">
          {{ t("skin.galleryApply") }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.dialog-overlay {
  position: fixed;
  inset: 0;
  z-index: 27;
  display: grid;
  place-items: center;
  padding: 28px;
  background: var(--overlay);
  backdrop-filter: blur(6px);
}

.browser {
  width: min(820px, 100%);
  max-height: 90vh;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 20px;
  border-radius: 20px;
  border: 1px solid var(--border-strong);
  background: var(--dialog-bg);
}

.browser-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.browser-head h3 {
  margin: 0 0 4px;
  font-size: 18px;
}

.lookup {
  display: flex;
  gap: 8px;
}

.lookup input {
  flex: 1;
  min-width: 0;
}

.found {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  border-radius: 12px;
  border: 1px solid rgba(92, 224, 140, 0.3);
  background: var(--accent-soft);
}

.found-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  min-width: 0;
}

.gallery-head {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.gallery-actions {
  margin-inline-start: auto;
  display: flex;
  gap: 6px;
}

.tiles {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(64px, 1fr));
  gap: 8px;
  padding: 10px;
  border-radius: 12px;
  border: 1px solid var(--border);
  background: var(--field-soft);
}

.tiles.busy {
  opacity: 0.5;
}

.tile {
  display: grid;
  place-items: center;
  padding: 6px;
  border-radius: 10px;
  border: 1px solid transparent;
  background: var(--surface-3);
}

.tile:hover {
  border-color: var(--border-strong);
}

.tile.active {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.browser-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  border-top: 1px solid var(--surface-3);
  padding-top: 12px;
}
</style>

