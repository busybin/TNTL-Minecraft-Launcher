<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import {
  api,
  events,
  formatBytes,
  type InstallEvent,
  type ModpackInfo,
  type PackProgress,
  type UnlistenFn,
} from "../api";
import Icon from "../components/Icon.vue";
import { t } from "../i18n";

const emit = defineEmits<{ close: []; installed: [name: string] }>();

const props = defineProps<{ initialPath?: string | null }>();

const path = ref(props.initialPath ?? "");
const name = ref("");
const info = ref<ModpackInfo | null>(null);
const inspecting = ref(false);
const installing = ref(false);
const error = ref<string | null>(null);
const stage = ref<InstallEvent | null>(null);
const phase = ref<"idle" | "version" | "pack">("idle");
const packFile = ref<string | null>(null);
const packDone = ref(0);
const packBytes = ref(0);
const packFileTotal = ref<number | null>(null);
const packOverrides = ref(0);

const unlisteners: UnlistenFn[] = [];

const packCount = computed(() => info.value?.files ?? 0);

const versionPercent = computed(() => {
  const event = stage.value;
  if (!event) return 0;
  const total = event.bytes_total && event.bytes_total > 0 ? event.bytes_total : event.total;
  const done = event.bytes_total && event.bytes_total > 0 ? event.bytes : event.done;
  return total > 0 ? Math.min(100, (done / total) * 100) : 0;
});

const percent = computed(() => {
  if (phase.value === "pack") {
    if (!packCount.value) return 100;
    const partial = packFileTotal.value ? Math.min(1, packBytes.value / packFileTotal.value) : 0;
    return Math.min(100, ((packDone.value + partial) / packCount.value) * 100);
  }
  return versionPercent.value;
});

const phaseLabel = computed(() => {
  if (phase.value === "pack") return t("modpack.phasePack");
  if (phase.value === "version") {
    const stageName = stage.value?.stage;
    if (stageName && ["manifest", "metadata", "libraries", "assets", "installer", "processors"].includes(stageName)) {
      return t(`install.stage.${stageName}`);
    }
    return t("modpack.phaseVersion");
  }
  return t("install.stage.preparing");
});

const loaderLabel = computed(() => {
  const value = info.value;
  if (!value) return "";
  if (!value.loader) return t("modpack.vanilla");
  return value.loader_version ? `${value.loader} ${value.loader_version}` : value.loader;
});

async function inspect() {
  const target = path.value.trim();
  if (!target) {
    error.value = t("modpack.pointAt");
    return;
  }
  inspecting.value = true;
  error.value = null;
  info.value = null;
  try {
    info.value = await api.modpackInfo(target);
  } catch (cause) {
    error.value = String(cause);
  } finally {
    inspecting.value = false;
  }
}

async function run() {
  const target = path.value.trim();
  if (!target) {
    error.value = t("modpack.pointAt");
    return;
  }
  if (!info.value) await inspect();
  if (!info.value) return;
  installing.value = true;
  error.value = null;
  phase.value = "idle";
  stage.value = null;
  packDone.value = 0;
  packBytes.value = 0;
  packFileTotal.value = null;
  try {
    const report = await api.installModpack(target, name.value.trim() || null);
    emit("installed", report.instance);
  } catch (cause) {
    error.value = String(cause);
    installing.value = false;
  }
}

function onPack(event: PackProgress) {
  phase.value = "pack";
  switch (event.stage) {
    case "downloading":
      packFile.value = event.path;
      packBytes.value = event.done;
      packFileTotal.value = event.total;
      break;
    case "installed":
      packFile.value = event.path;
      packDone.value += 1;
      packBytes.value = 0;
      packFileTotal.value = null;
      break;
    case "skipped":
      packFile.value = event.path;
      packDone.value += 1;
      packBytes.value = 0;
      packFileTotal.value = null;
      break;
    case "extracting":
      packOverrides.value += event.entries;
      packFile.value = `${event.prefix}/ · ${event.entries}`;
      break;
  }
}

onMounted(async () => {
  for (const listen of [
    () =>
      events.onInstallProgress((event) => {
        if (phase.value === "idle") phase.value = "version";
        stage.value = event;
      }),
    () => events.onPackProgress(onPack),
  ]) {
    try {
      unlisteners.push(await listen());
    } catch (cause) {
      error.value = String(cause);
    }
  }
  if (props.initialPath) await inspect();
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
});
</script>

<template>
  <div class="overlay" @click.self="!installing && $emit('close')">
    <section class="dialog">
      <header>
        <span class="chip"><Icon name="package" :size="16" /></span>
        <div class="head-text">
          <h2>{{ t("modpack.title") }}</h2>
          <p>{{ t("modpack.subtitle") }}</p>
        </div>
        <button class="icon" :title="t('action.close')" :disabled="installing" @click="$emit('close')">
          <Icon name="close" />
        </button>
      </header>

      <p v-if="error" class="error">{{ error }}</p>

      <div class="body">
        <label>
          <span>{{ t("modpack.path") }}</span>
          <div class="row">
            <input
              v-model="path"
              class="mono"
              spellcheck="false"
              :placeholder="t('modpack.pathPlaceholder')"
              :disabled="installing"
              @change="inspect"
            />
            <button class="ghost" :disabled="inspecting || installing" @click="inspect">
              {{ inspecting ? t("modpack.checking") : t("modpack.check") }}
            </button>
          </div>
        </label>

        <div v-if="info" class="summary">
          <div class="summary-head">
            <strong>{{ info.name }}</strong>
            <span class="badge version mono">{{ t("modpack.gameVersion", { version: info.game_version }) }}</span>
            <span class="badge mono">{{ loaderLabel }}</span>
          </div>
          <p v-if="info.summary">{{ info.summary }}</p>
          <small class="mono">{{ t("modpack.files", { count: info.files, size: formatBytes(info.bytes) }) }}</small>
        </div>

        <label>
          <span>{{ t("modpack.name") }} <small>{{ t("modpack.nameHint") }}</small></span>
          <input v-model="name" spellcheck="false" :placeholder="t('modpack.optional')" :disabled="installing" />
        </label>

        <div v-if="installing || percent" class="progress-block">
          <div class="progress-head">
            <span>{{ phaseLabel }}</span>
            <span class="mono">{{ Math.round(percent) }}%</span>
          </div>
          <div class="bar"><div class="fill" :style="{ width: `${percent}%` }" /></div>
          <div class="progress-foot mono">
            <span>{{ packFile ?? (stage ? `${stage.done}/${stage.total}` : "") }}</span>
            <span v-if="phase === 'pack'">{{ packDone }}/{{ packCount }}</span>
            <span v-else-if="stage">{{ formatBytes(stage.bytes) }}</span>
          </div>
        </div>
      </div>

      <footer>
        <button class="ghost" :disabled="installing" @click="$emit('close')">{{ t("action.cancel") }}</button>
        <button class="primary" :disabled="installing || inspecting" @click="run">
          <Icon name="download" :size="15" />
          {{ installing ? t("modpack.installing") : t("modpack.install") }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  z-index: 40;
  display: grid;
  place-items: center;
  padding: 28px;
  background: rgba(3, 6, 9, 0.68);
  backdrop-filter: blur(2px);
}

.dialog {
  width: min(560px, 100%);
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px 20px 16px;
  border: 1px solid var(--border);
  border-radius: 16px;
  background: linear-gradient(180deg, rgba(17, 23, 30, 0.98), rgba(10, 14, 19, 0.98));
  box-shadow: 0 30px 70px rgba(0, 0, 0, 0.55);
}

header {
  display: flex;
  align-items: center;
  gap: 12px;
}

.chip {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  border-radius: 10px;
  color: var(--accent);
  background: rgba(92, 224, 140, 0.12);
  border: 1px solid rgba(92, 224, 140, 0.24);
}

.head-text h2 {
  font-size: 16px;
  margin: 0;
}

.head-text p {
  margin: 2px 0 0;
  font-size: 12px;
  color: var(--muted);
}

header .icon {
  margin-left: auto;
}

.body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.body label {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 11.5px;
  color: var(--muted);
}

.body label small {
  color: var(--muted-2);
}

.row {
  display: flex;
  gap: 8px;
}

.row input {
  flex: 1;
  min-width: 0;
}

.summary {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid var(--border);
  background: rgba(6, 9, 13, 0.5);
}

.summary-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.summary p {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--muted);
}

.summary small {
  color: var(--muted-2);
  font-size: 11px;
}

.progress-block {
  display: flex;
  flex-direction: column;
  gap: 7px;
  padding: 12px;
  border-radius: 12px;
  border: 1px solid var(--border);
  background: rgba(6, 9, 13, 0.5);
}

.progress-head {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  font-size: 11.5px;
  color: var(--muted);
}

.bar {
  height: 6px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.08);
  overflow: hidden;
}

.fill {
  height: 100%;
  border-radius: 999px;
  background: linear-gradient(90deg, var(--teal), var(--accent));
  box-shadow: 0 0 14px rgba(92, 224, 140, 0.5);
  transition: width 160ms ease;
}

.progress-foot {
  display: flex;
  justify-content: space-between;
  gap: 10px;
  font-size: 10.5px;
  color: var(--muted-2);
  overflow: hidden;
}

.progress-foot span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

footer {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding-top: 4px;
}
</style>
