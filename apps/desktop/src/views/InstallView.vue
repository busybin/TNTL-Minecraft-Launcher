<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { api, events, formatBytes, type InstallEvent, type UnlistenFn, type VersionView } from "../api";

const props = defineProps<{ installed: string[] }>();
const emit = defineEmits<{ installed: []; console: [name: string] }>();

const versions = ref<VersionView[]>([]);
const loading = ref(false);
const loadError = ref<string | null>(null);
const search = ref("");
const snapshots = ref(false);

const selected = ref<string | null>(null);
const instanceName = ref("");
const withAssets = ref(true);
const installing = ref(false);
const stage = ref<InstallEvent | null>(null);
const progress = ref(0);
const result = ref<string | null>(null);
const installError = ref<string | null>(null);
const el = ref<HTMLElement | null>(null);

const unlisteners: UnlistenFn[] = [];

const filtered = computed(() => {
  const term = search.value.trim().toLowerCase();
  if (!term) return versions.value;
  return versions.value.filter((version) => version.id.toLowerCase().includes(term));
});

const installedSet = computed(() => new Set(props.installed));

const stageLabel = computed(() => {
  switch (stage.value?.stage) {
    case "manifest":
      return "Reading version manifest";
    case "metadata":
      return "Downloading version metadata";
    case "libraries":
      return "Downloading libraries and client jar";
    case "assets":
      return "Downloading assets";
    default:
      return "Preparing";
  }
});

async function load() {
  loading.value = true;
  loadError.value = null;
  try {
    versions.value = await api.listVersions(snapshots.value);
  } catch (cause) {
    loadError.value = String(cause);
  } finally {
    loading.value = false;
  }
}

function pick(version: VersionView) {
  selected.value = version.id;
  instanceName.value = version.id;
  result.value = null;
  installError.value = null;
  stage.value = null;
  progress.value = 0;
}

async function start() {
  if (!selected.value) return;
  installing.value = true;
  installError.value = null;
  result.value = null;
  progress.value = 0;
  el.value?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  try {
    await api.installVersion(selected.value, withAssets.value, instanceName.value.trim() || null);
  } catch (cause) {
    installError.value = String(cause);
    installing.value = false;
  }
}

onMounted(async () => {
  await load();
  unlisteners.push(
    await events.onInstallStart((payload) => {
      stage.value = null;
      progress.value = 0;
      result.value = null;
      installError.value = null;
      installing.value = true;
      if (!instanceName.value) instanceName.value = payload.instance ?? payload.version;
    }),
    await events.onInstallProgress((event) => {
      stage.value = event;
      const total = event.bytes_total && event.bytes_total > 0 ? event.bytes_total : event.total;
      const done = event.bytes_total && event.bytes_total > 0 ? event.bytes : event.done;
      if (total > 0) progress.value = Math.min(100, (done / total) * 100);
    }),
    await events.onInstallDone((done) => {
      installing.value = false;
      progress.value = 100;
      result.value = `Installed ${done.version} · ${done.downloaded} files downloaded (${formatBytes(done.bytes)}), ${done.skipped} already valid`;
      selected.value = null;
      emit("installed");
      load();
    }),
    await events.onInstallFailed((error) => {
      installing.value = false;
      installError.value = error;
    }),
  );
});

onUnmounted(() => unlisteners.forEach((unlisten) => unlisten()));
</script>

<template>
  <div class="page scroll" ref="el">
    <section class="filters">
      <input v-model="search" placeholder="Search versions…" spellcheck="false" />
      <label class="toggle">
        <input v-model="snapshots" type="checkbox" @change="load" />
        Show snapshots
      </label>
      <button class="ghost" :disabled="loading" @click="load">{{ loading ? "Loading…" : "Reload" }}</button>
      <span class="muted">{{ versions.length }} versions</span>
    </section>

    <p v-if="loadError" class="error">{{ loadError }}</p>
    <p v-if="result" class="ok banner">{{ result }}</p>

    <section v-if="selected" class="install-card">
      <div class="install-head">
        <div>
          <strong>{{ selected }}</strong>
          <span class="badge">official Mojang</span>
        </div>
        <button class="ghost" :disabled="installing" @click="selected = null">Cancel</button>
      </div>

      <div class="install-form">
        <label>
          <span>Instance name</span>
          <input v-model="instanceName" spellcheck="false" :disabled="installing" />
        </label>
        <label class="toggle">
          <input v-model="withAssets" type="checkbox" :disabled="installing" />
          Download assets (~700 MB, needed for sound and languages)
        </label>
        <button class="primary" :disabled="installing" @click="start">Install</button>
      </div>

      <div v-if="installing || progress" class="progress-block">
        <div class="progress-head">
          <span>{{ stageLabel }}</span>
          <span class="mono">
            {{ stage ? `${stage.done}/${stage.total} files · ${formatBytes(stage.bytes)}` : "" }}
          </span>
        </div>
        <div class="bar"><div class="fill" :style="{ width: `${progress}%` }" /></div>
      </div>

      <p v-if="installError" class="error">{{ installError }}</p>
    </section>

    <div class="versions">
      <button
        v-for="version in filtered"
        :key="version.id"
        class="row"
        :class="{ selected: selected === version.id }"
        @click="pick(version)"
      >
        <span class="id mono">{{ version.id }}</span>
        <span class="badge" :class="{ warn: version.version_type !== 'release' }">{{ version.version_type }}</span>
        <span class="date">{{ version.release_time.slice(0, 10) }}</span>
        <span v-if="installedSet.has(version.id) || version.installed" class="badge ok">installed</span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.page {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.filters {
  display: flex;
  align-items: center;
  gap: 12px;
}

.filters input[type="text"],
.filters > input {
  width: 260px;
}

.toggle {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12px;
  color: var(--muted);
}

.toggle input {
  accent-color: var(--accent);
}

.muted {
  color: var(--muted);
  font-size: 12px;
  margin-left: auto;
}

.install-card {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.install-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
}

.install-head strong {
  font-size: 15px;
  margin-right: 8px;
}

.install-form {
  display: flex;
  align-items: flex-end;
  gap: 16px;
  flex-wrap: wrap;
}

.install-form > label:first-child {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 12px;
  color: var(--muted);
}

.install-form input[type="text"],
.install-form > label > input:not([type]) {
  width: 220px;
}

.progress-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.progress-head {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--muted);
}

.bar {
  height: 6px;
  border-radius: 999px;
  background: #232833;
  overflow: hidden;
}

.fill {
  height: 100%;
  background: linear-gradient(90deg, #4fae63, var(--accent));
  transition: width 160ms ease;
}

.ok {
  color: var(--accent);
  font-size: 12px;
  margin: 0;
}

.ok.banner {
  background: #16241a;
  border: 1px solid var(--accent-weak);
  border-radius: 8px;
  padding: 8px 12px;
}

.error {
  background: #2a1717;
  border: 1px solid #5a2a2a;
  color: #f0b4b0;
  padding: 8px 10px;
  border-radius: 8px;
  font-size: 12px;
  margin: 0;
  white-space: pre-wrap;
}

.versions {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  overflow: hidden;
}

.row {
  display: grid;
  grid-template-columns: 1fr auto 110px 90px;
  align-items: center;
  gap: 14px;
  padding: 9px 14px;
  background: transparent;
  border: 0;
  border-bottom: 1px solid #1e222b;
  border-radius: 0;
  text-align: left;
}

.row:last-child {
  border-bottom: 0;
}

.row:hover {
  background: var(--panel);
}

.row.selected {
  background: #1c2a20;
  box-shadow: inset 2px 0 0 var(--accent);
}

.row .id {
  font-size: 12.5px;
}

.row .date {
  color: var(--muted);
  font-size: 11px;
  text-align: right;
}
</style>
