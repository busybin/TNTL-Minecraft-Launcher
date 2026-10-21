<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import {
  api,
  events,
  formatBytes,
  type ContentFile,
  type InstanceConfig,
  type JavaView,
  type ModInfo,
  type ModProgress,
  type ModUpdate,
  type PackProgress,
  type PackTarget,
  type PackUpdate,
  type ProjectKind,
  type UnlistenFn,
} from "../api";
import Icon from "../components/Icon.vue";
import UpdateList from "../components/UpdateList.vue";
import ModrinthDialog from "./ModrinthDialog.vue";
import { t } from "../i18n";

const props = defineProps<{ name: string; modpack?: string | null }>();
const emit = defineEmits<{ close: []; saved: [] }>();

const config = ref<InstanceConfig | null>(null);
const java = ref<JavaView[]>([]);
const error = ref<string | null>(null);
const saving = ref(false);
const jvmArgs = ref("");
const gameArgs = ref("");
const name = ref("");
const mods = ref<ModInfo[]>([]);
const resourcePacks = ref<ContentFile[]>([]);
const shaders = ref<ContentFile[]>([]);
const shaderToggle = ref(false);
const browseKind = ref<ProjectKind>("mod");
const toggling = ref<string | null>(null);
const togglingContent = ref<string | null>(null);
const browsing = ref(false);
const modUpdates = ref<ModUpdate[]>([]);
const packUpdates = ref<ModUpdate[]>([]);
const shaderUpdates = ref<ModUpdate[]>([]);
const checking = ref<ProjectKind | null>(null);
const checkingPack = ref(false);
const updating = ref<string | null>(null);
const packUpdate = ref<PackUpdate | null>(null);
const packUpdating = ref<string | null>(null);
const modStatus = ref<string | null>(null);
const packStatus = ref<string | null>(null);
const shaderStatus = ref<string | null>(null);
const bundleStatus = ref<string | null>(null);
let unlisten: UnlistenFn[] = [];

onMounted(async () => {
  unlisten = [await events.onModProgress(onProgress), await events.onPackProgress(onPackProgress)];
  try {
    config.value = await api.loadInstance(props.name);
    name.value = config.value.name;
    jvmArgs.value = config.value.jvm_args.join("\n");
    gameArgs.value = config.value.game_args.join("\n");
    const boot = await api.bootstrap();
    java.value = boot.java;
    mods.value = await api.listMods(props.name);
    await reloadContent();
  } catch (cause) {
    error.value = String(cause);
  }
});

onBeforeUnmount(() => unlisten.forEach((off) => off()));

function onProgress(event: ModProgress) {
  if (event.stage === "downloading") {
    const size = event.total ? `${formatBytes(event.done)} / ${formatBytes(event.total)}` : formatBytes(event.done);
    modStatus.value = t("modrinth.progress", { name: event.project, size });
  } else if (event.stage === "resolving") {
    modStatus.value = t("modrinth.resolving", { name: event.project });
  }
}

function onPackProgress(event: PackProgress) {
  if (event.stage === "downloading") {
    const size = event.total ? `${formatBytes(event.done)} / ${formatBytes(event.total)}` : formatBytes(event.done);
    bundleStatus.value = t("editor.packDownloading", { size });
  } else if (event.stage === "extracting") {
    bundleStatus.value = t("editor.packOverrides", { prefix: event.prefix, count: event.entries });
  }
}

async function reloadMods() {
  try {
    mods.value = await api.listMods(config.value?.name ?? props.name);
  } catch (cause) {
    error.value = String(cause);
  }
}

async function reloadContent() {
  const instance = config.value?.name ?? props.name;
  try {
    const packs = await api.listContent(instance, "resourcepack");
    resourcePacks.value = packs.files;
    const shaderListing = await api.listContent(instance, "shader");
    shaders.value = shaderListing.files;
    shaderToggle.value = shaderListing.toggle_supported;
  } catch (cause) {
    error.value = String(cause);
  }
}

function openBrowse(kind: ProjectKind) {
  browseKind.value = kind;
  browsing.value = true;
}

async function onBrowsed() {
  await Promise.all([reloadMods(), reloadContent()]);
}

function updatesOf(kind: ProjectKind): ModUpdate[] {
  return kind === "mod" ? modUpdates.value : kind === "resourcepack" ? packUpdates.value : shaderUpdates.value;
}

function setUpdates(kind: ProjectKind, list: ModUpdate[]) {
  if (kind === "mod") modUpdates.value = list;
  else if (kind === "resourcepack") packUpdates.value = list;
  else shaderUpdates.value = list;
}

function setStatus(kind: ProjectKind, text: string | null) {
  if (kind === "mod") modStatus.value = text;
  else if (kind === "resourcepack") packStatus.value = text;
  else shaderStatus.value = text;
}

async function checkKind(kind: ProjectKind) {
  checking.value = kind;
  error.value = null;
  setStatus(kind, t("editor.checkingModrinth"));
  try {
    const list = await api.checkUpdates(props.name, kind);
    setUpdates(kind, list);
    setStatus(kind, list.length ? null : t("editor.noUpdates"));
  } catch (cause) {
    error.value = String(cause);
    setStatus(kind, null);
  } finally {
    checking.value = null;
  }
}

async function applyUpdates(kind: ProjectKind, files: string[]) {
  updating.value = files.length === 1 ? files[0] : "*";
  error.value = null;
  try {
    const applied = await api.updateContent(props.name, kind, files);
    setStatus(kind, applied.length ? t("editor.updated", { count: applied.length }) : t("editor.nothingToUpdate"));
    setUpdates(kind, files.length ? updatesOf(kind).filter((update) => !files.includes(update.file)) : []);
    if (kind === "mod") await reloadMods();
    else await reloadContent();
  } catch (cause) {
    error.value = String(cause);
  } finally {
    updating.value = null;
  }
}

async function toggleMod(mod: ModInfo) {
  toggling.value = mod.file;
  error.value = null;
  try {
    mods.value = await api.setModEnabled(props.name, mod.file, !mod.enabled);
  } catch (cause) {
    error.value = String(cause);
  } finally {
    toggling.value = null;
  }
}

async function toggleContent(kind: "resourcepack" | "shader", file: ContentFile) {
  togglingContent.value = file.file;
  error.value = null;
  try {
    const listing = await api.setContentEnabled(props.name, kind, file.file, !file.enabled);
    if (kind === "resourcepack") resourcePacks.value = listing.files;
    else shaders.value = listing.files;
  } catch (cause) {
    error.value = String(cause);
  } finally {
    togglingContent.value = null;
  }
}

async function checkPackUpdate() {
  checkingPack.value = true;
  error.value = null;
  bundleStatus.value = t("editor.checkingModrinth");
  try {
    const update = await api.checkPackUpdate(props.name);
    packUpdate.value = update;
    bundleStatus.value = update.targets.length
      ? t("editor.packUpdateAvailable", { current: update.current_version })
      : t("editor.packUpToDate");
  } catch (cause) {
    error.value = String(cause);
    bundleStatus.value = null;
  } finally {
    checkingPack.value = false;
  }
}

async function applyPackUpdate(target: PackTarget) {
  packUpdating.value = target.version_id;
  error.value = null;
  bundleStatus.value = t("editor.packUpdating", { version: target.version_number });
  try {
    const report = await api.updatePack(props.name, target.version_id);
    bundleStatus.value = t("editor.packUpdated", { version: report.version_number });
    packUpdate.value = null;
    config.value = await api.loadInstance(props.name);
    await Promise.all([reloadMods(), reloadContent()]);
    emit("saved");
  } catch (cause) {
    error.value = String(cause);
    bundleStatus.value = null;
  } finally {
    packUpdating.value = null;
  }
}

function splitArgs(text: string): string[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

async function save() {
  if (!config.value) return;
  saving.value = true;
  error.value = null;
  try {
    const nextName = name.value.trim() || props.name;
    if (nextName !== props.name) {
      await api.renameInstance(props.name, nextName);
      config.value.name = nextName;
    }
    await api.saveInstance({
      ...config.value,
      java: config.value.java?.trim() || null,
      jvm_args: splitArgs(jvmArgs.value),
      game_args: splitArgs(gameArgs.value),
      max_memory_mb: Math.max(512, Math.round(config.value.max_memory_mb)),
    });
    emit("saved");
  } catch (cause) {
    error.value = String(cause);
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div class="overlay" @click.self="$emit('close')">
    <section class="dialog">
      <header>
        <span class="chip"><Icon name="edit" :size="16" /></span>
        <div class="head-text">
          <h2>{{ name }}</h2>
          <p>{{ t("editor.instanceSettings") }}</p>
        </div>
        <button class="icon" :title="t('action.close')" @click="$emit('close')"><Icon name="close" /></button>
      </header>

      <p v-if="error" class="error">{{ error }}</p>

      <div v-if="config" class="body scroll">
        <div v-if="modpack" class="group">
          <div class="group-head">
            <h3>
              {{ t("editor.modpack") }}
              <span class="count">{{ modpack }}</span>
            </h3>
            <button class="ghost small" :disabled="checkingPack || packUpdating !== null" @click="checkPackUpdate">
              <Icon name="refresh" :size="13" /> {{ checkingPack ? t("editor.checking") : t("editor.checkPackUpdate") }}
            </button>
          </div>
          <div v-if="packUpdate?.targets.length" class="updates">
            <div class="updates-head">
              <span>{{ t("editor.packUpdateAvailable", { current: packUpdate.current_version }) }}</span>
            </div>
            <ul>
              <li v-for="target in packUpdate.targets" :key="target.version_id">
                <div class="mod-text">
                  <strong>{{ target.version_number }}</strong>
                  <small class="mono">
                    {{ t("modpack.gameVersion", { version: target.game_version }) }} · {{ target.version_type }} ·
                    {{ formatBytes(target.size) }}
                  </small>
                  <small v-if="!target.in_place">{{ t("editor.packNewGame") }}</small>
                </div>
                <button
                  class="ghost small"
                  :disabled="packUpdating !== null"
                  @click="applyPackUpdate(target)"
                >
                  {{ packUpdating === target.version_id ? t("editor.updating") : t("editor.update") }}
                </button>
              </li>
            </ul>
          </div>
          <p v-else-if="bundleStatus" class="hint">{{ bundleStatus }}</p>
        </div>

        <div class="group">
          <h3>{{ t("editor.game") }}</h3>
          <div class="grid">
            <label>
              <span>{{ t("editor.instanceName") }}</span>
              <input v-model="name" spellcheck="false" />
            </label>
            <label>
              <span>{{ t("editor.version") }}</span>
              <input v-model="config.version_id" class="mono" spellcheck="false" />
            </label>
            <label>
              <span>{{ t("editor.playerName") }}</span>
              <input v-model="config.username" spellcheck="false" maxlength="16" />
            </label>
            <label>
              <span>{{ t("editor.memory") }}</span>
              <input v-model.number="config.max_memory_mb" type="number" min="512" step="512" />
            </label>
            <label>
              <span>{{ t("editor.javaRuntime") }}</span>
              <select v-model="config.java">
                <option :value="null">{{ t("editor.automatic") }}</option>
                <option v-for="runtime in java" :key="runtime.path" :value="runtime.path">
                  {{ t("editor.javaOption", { major: runtime.major, path: runtime.path }) }}
                </option>
              </select>
            </label>
          </div>
        </div>

        <div class="group">
          <h3>{{ t("editor.arguments") }}</h3>
          <label>
            <span>{{ t("editor.jvmArgs") }} <small>{{ t("editor.onePerLine") }}</small></span>
            <textarea v-model="jvmArgs" rows="3" spellcheck="false" placeholder="-XX:+UseG1GC" />
          </label>
          <label>
            <span>{{ t("editor.gameArgs") }} <small>{{ t("editor.onePerLine") }}</small></span>
            <textarea v-model="gameArgs" rows="2" spellcheck="false" placeholder="--fullscreen" />
          </label>
        </div>

        <div class="group">
          <div class="group-head">
            <h3>{{ t("editor.mods") }} <span v-if="mods.length" class="count">{{ mods.length }}</span></h3>
            <button class="ghost small" :disabled="checking !== null || !mods.length" @click="checkKind('mod')">
              <Icon name="refresh" :size="13" /> {{ checking === "mod" ? t("editor.checking") : t("editor.checkUpdates") }}
            </button>
            <button class="ghost small" :disabled="!config || updating !== null" @click="browsing = true">
              <Icon name="spark" :size="13" /> {{ t("editor.browseModrinth") }}
            </button>
          </div>
          <UpdateList
            :updates="modUpdates"
            :busy="updating"
            @apply="(files) => applyUpdates('mod', files)"
          />
          <p v-if="!modUpdates.length && modStatus" class="hint">{{ modStatus }}</p>
          <p v-if="!mods.length" class="mods-empty">
            {{ t("editor.noMods") }}
          </p>
          <ul v-else class="mods">
            <li v-for="mod in mods" :key="mod.file" :class="{ off: !mod.enabled }">
              <div class="mod-text">
                <strong>{{ mod.name }}</strong>
                <small class="mono">{{ mod.version }} · {{ mod.loader }} · {{ formatBytes(mod.size) }}</small>
              </div>
              <button
                class="toggle"
                :class="{ on: mod.enabled }"
                :disabled="toggling === mod.file"
                @click="toggleMod(mod)"
              >
                {{ mod.enabled ? t("editor.enabled") : t("editor.disabled") }}
              </button>
            </li>
          </ul>
        </div>

        <div class="group">
          <div class="group-head">
            <h3>
              {{ t("editor.resourcePacks") }}
              <span v-if="resourcePacks.length" class="count">{{ resourcePacks.length }}</span>
            </h3>
            <button
              class="ghost small"
              :disabled="checking !== null || !resourcePacks.length"
              @click="checkKind('resourcepack')"
            >
              <Icon name="refresh" :size="13" />
              {{ checking === "resourcepack" ? t("editor.checking") : t("editor.checkUpdates") }}
            </button>
            <button class="ghost small" @click="openBrowse('resourcepack')">
              <Icon name="spark" :size="13" /> {{ t("editor.browseModrinth") }}
            </button>
          </div>
          <UpdateList
            :updates="packUpdates"
            :busy="updating"
            @apply="(files) => applyUpdates('resourcepack', files)"
          />
          <p v-if="!packUpdates.length && packStatus" class="hint">{{ packStatus }}</p>
          <p v-if="!resourcePacks.length" class="mods-empty">{{ t("editor.noResourcePacks") }}</p>
          <ul v-else class="mods">
            <li v-for="pack in resourcePacks" :key="pack.file" :class="{ off: !pack.enabled }">
              <div class="mod-text">
                <strong>{{ pack.file }}</strong>
                <small class="mono">{{ formatBytes(pack.bytes) }}</small>
              </div>
              <button
                class="toggle"
                :class="{ on: pack.enabled }"
                :disabled="togglingContent === pack.file"
                @click="toggleContent('resourcepack', pack)"
              >
                {{ pack.enabled ? t("editor.enabled") : t("editor.disabled") }}
              </button>
            </li>
          </ul>
        </div>

        <div class="group">
          <div class="group-head">
            <h3>
              {{ t("editor.shaders") }}
              <span v-if="shaders.length" class="count">{{ shaders.length }}</span>
            </h3>
            <button class="ghost small" :disabled="checking !== null || !shaders.length" @click="checkKind('shader')">
              <Icon name="refresh" :size="13" />
              {{ checking === "shader" ? t("editor.checking") : t("editor.checkUpdates") }}
            </button>
            <button class="ghost small" @click="openBrowse('shader')">
              <Icon name="spark" :size="13" /> {{ t("editor.browseModrinth") }}
            </button>
          </div>
          <UpdateList
            :updates="shaderUpdates"
            :busy="updating"
            @apply="(files) => applyUpdates('shader', files)"
          />
          <p v-if="!shaderUpdates.length && shaderStatus" class="hint">{{ shaderStatus }}</p>
          <p v-if="!shaders.length" class="mods-empty">{{ t("editor.noShaders") }}</p>
          <ul v-else class="mods">
            <li v-for="shader in shaders" :key="shader.file" :class="{ off: !shader.enabled }">
              <div class="mod-text">
                <strong>{{ shader.file }}</strong>
                <small class="mono">{{ formatBytes(shader.bytes) }}</small>
              </div>
              <button
                v-if="shaderToggle"
                class="toggle"
                :class="{ on: shader.enabled }"
                :disabled="togglingContent === shader.file"
                @click="toggleContent('shader', shader)"
              >
                {{ shader.enabled ? t("editor.enabled") : t("editor.disabled") }}
              </button>
            </li>
          </ul>
          <p v-if="shaders.length && !shaderToggle" class="hint">{{ t("editor.shadersNeedIris") }}</p>
        </div>

        <p v-if="config.game_dir" class="hint">
          <Icon name="folder" :size="13" /><span class="mono">{{ config.game_dir }}</span>
        </p>
      </div>

      <footer>
        <button class="ghost" @click="$emit('close')">{{ t("action.cancel") }}</button>
        <button class="primary" :disabled="saving || !config" @click="save">
          {{ saving ? t("editor.saving") : t("editor.save") }}
        </button>
      </footer>
    </section>

    <ModrinthDialog
      v-if="browsing"
      :instance="config?.name ?? name"
      :kind="browseKind"
      @close="browsing = false"
      @installed="onBrowsed"
    />
  </div>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  background: rgba(4, 6, 9, 0.66);
  backdrop-filter: blur(6px);
  display: grid;
  place-items: center;
  padding: 36px;
  z-index: 21;
}

.dialog {
  width: min(640px, 100%);
  max-height: 100%;
  display: flex;
  flex-direction: column;
  background: linear-gradient(180deg, rgba(24, 32, 42, 0.98), rgba(15, 21, 29, 0.98));
  border: 1px solid var(--border-strong);
  border-radius: 18px;
  box-shadow: 0 30px 80px rgba(0, 0, 0, 0.6);
  overflow: hidden;
  animation: rise 180ms ease both;
}

header {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px 18px;
  border-bottom: 1px solid var(--border);
}

.chip {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  color: var(--accent);
  background: rgba(92, 224, 140, 0.1);
  border: 1px solid rgba(92, 224, 140, 0.2);
}

.head-text {
  flex: 1;
  min-width: 0;
}

h2 {
  margin: 0;
  font-size: 15px;
  word-break: break-all;
}

.head-text p {
  margin: 2px 0 0;
  font-size: 11px;
  color: var(--muted);
}

.body {
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 18px;
  min-height: 0;
}

.group {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

h3 {
  margin: 0;
  font-size: 11px;
  font-weight: 650;
  letter-spacing: 0.09em;
  text-transform: uppercase;
  color: var(--muted);
}

.grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

label {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 11.5px;
  color: var(--muted);
}

label small {
  color: var(--muted-2);
  font-size: 10.5px;
  margin-left: 4px;
}

textarea {
  font-family: var(--mono);
  font-size: 12px;
  resize: vertical;
}

.hint {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 11px;
  color: var(--muted-2);
  word-break: break-all;
}

.count {
  margin-left: 6px;
  font-size: 10.5px;
  color: var(--muted-2);
}

.group-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.group-head h3 {
  margin-right: auto;
}

.group-head .ghost {
  padding: 4px 10px;
  font-size: 11px;
}

.updates {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 12px;
  border: 1px solid rgba(92, 224, 140, 0.32);
  border-radius: 12px;
  background: rgba(92, 224, 140, 0.06);
}

.updates-head {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 11.5px;
  color: var(--accent);
}

.updates ul {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.updates li {
  display: flex;
  align-items: center;
  gap: 12px;
}

.updates li .ghost {
  margin-left: auto;
  padding: 4px 10px;
  font-size: 11px;
}

.mods-empty {
  margin: 0;
  font-size: 11.5px;
  color: var(--muted-2);
  line-height: 1.5;
}

.mods {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 190px;
  overflow-y: auto;
}

.mods li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: rgba(8, 12, 17, 0.55);
}

.mods li.off {
  opacity: 0.62;
}

.mod-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.mod-text strong {
  font-size: 12.5px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.mod-text small {
  font-size: 10.5px;
  color: var(--muted-2);
}

.toggle {
  margin-left: auto;
  flex: none;
  border: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.04);
  color: var(--muted);
  border-radius: 999px;
  font-size: 11px;
  padding: 5px 12px;
}

.toggle.on {
  color: var(--accent);
  border-color: rgba(92, 224, 140, 0.4);
  background: rgba(92, 224, 140, 0.12);
}

footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 14px 18px;
  border-top: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.015);
}
</style>
