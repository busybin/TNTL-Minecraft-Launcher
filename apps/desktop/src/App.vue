<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { api, events, type Bootstrap, type GameExit, type InstanceView, type UnlistenFn } from "./api";
import InstancesView from "./views/InstancesView.vue";
import InstallView from "./views/InstallView.vue";
import SettingsView from "./views/SettingsView.vue";
import GameConsole from "./views/GameConsole.vue";
import InstanceEditor from "./views/InstanceEditor.vue";

type Page = "instances" | "install" | "settings";

const page = ref<Page>("instances");
const bootstrap = ref<Bootstrap | null>(null);
const instances = ref<InstanceView[]>([]);
const running = ref<string | null>(null);
const busy = ref<string | null>(null);
const error = ref<string | null>(null);
const toast = ref<string | null>(null);

const consoleOpen = ref(false);
const consoleTitle = ref("");
const consoleLines = ref<string[]>([]);
const consoleExit = ref<GameExit | null>(null);
const logLoading = ref(false);

const editorOpen = ref(false);
const editorInstance = ref<string | null>(null);

const title = computed(() => {
  if (page.value === "install") return "Install versions";
  if (page.value === "settings") return "Settings";
  return "Instances";
});

async function refresh() {
  try {
    const data = await api.bootstrap();
    bootstrap.value = data;
    instances.value = data.instances;
    running.value = await api.runningInstance();
    error.value = null;
  } catch (cause) {
    error.value = String(cause);
  }
}

function notify(message: string) {
  toast.value = message;
  window.setTimeout(() => {
    if (toast.value === message) toast.value = null;
  }, 3200);
}

function pushLine(line: string) {
  consoleLines.value.push(line);
  if (consoleLines.value.length > 4000) {
    consoleLines.value.splice(0, consoleLines.value.length - 4000);
  }
}

async function launch(name: string) {
  busy.value = name;
  error.value = null;
  consoleLines.value = [];
  consoleExit.value = null;
  consoleTitle.value = name;
  try {
    await api.launchInstance(name);
    running.value = name;
    consoleOpen.value = true;
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = null;
  }
}

async function stop() {
  try {
    await api.stopGame();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function showLog(name: string) {
  consoleTitle.value = `${name} · last log`;
  consoleExit.value = null;
  logLoading.value = true;
  consoleOpen.value = true;
  try {
    const text = await api.readInstanceLog(name);
    consoleLines.value = text ? text.split("\n") : ["(no log yet)"];
  } catch (cause) {
    consoleLines.value = [String(cause)];
  } finally {
    logLoading.value = false;
  }
}

function edit(name: string) {
  editorInstance.value = name;
  editorOpen.value = true;
}

async function remove(name: string) {
  if (!window.confirm(`Delete instance "${name}" and its game directory?`)) return;
  try {
    await api.deleteInstance(name);
    notify(`Deleted ${name}`);
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

function onSaved() {
  editorOpen.value = false;
  notify("Instance saved");
  refresh();
}

const unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  await refresh();
  unlisteners.push(
    await events.onGameLine((line) => pushLine(line)),
    await events.onGameExit((exit) => {
      consoleExit.value = exit;
      if (running.value === exit.instance) running.value = null;
      refresh();
    }),
  );
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
});
</script>

<template>
  <div class="shell">
    <aside class="sidebar">
      <div class="brand">
        <span class="mark">⛏</span>
        <div>
          <strong>MC Launcher</strong>
          <small>Windows · Linux</small>
        </div>
      </div>
      <nav>
        <button :class="{ active: page === 'instances' }" @click="page = 'instances'">Instances</button>
        <button :class="{ active: page === 'install' }" @click="page = 'install'">Install</button>
        <button :class="{ active: page === 'settings' }" @click="page = 'settings'">Settings</button>
      </nav>
      <div class="sidebar-foot">
        <span class="mono">{{ bootstrap?.root ?? "…" }}</span>
        <button class="ghost small" @click="refresh">Refresh</button>
      </div>
    </aside>

    <main>
      <header>
        <h1>{{ title }}</h1>
        <p v-if="running" class="running" @click="consoleOpen = true">
          <span class="dot" /> {{ running }} is running
        </p>
        <p v-else-if="instances.length" class="muted">{{ instances.length }} instance(s)</p>
      </header>

      <p v-if="error" class="error" @click="error = null">{{ error }}</p>

      <InstancesView
        v-if="page === 'instances'"
        :instances="instances"
        :running="running"
        :busy="busy"
        @launch="launch"
        @stop="stop"
        @log="showLog"
        @edit="edit"
        @remove="remove"
        @new="page = 'install'"
        @refresh="refresh"
      />

      <InstallView
        v-else-if="page === 'install'"
        :installed="bootstrap?.installed_versions ?? []"
        @installed="refresh"
        @console="showLog"
      />

      <SettingsView v-else :root="bootstrap?.root ?? ''" :java="bootstrap?.java ?? []" :instances="instances" />
    </main>

    <GameConsole
      v-if="consoleOpen"
      :title="consoleTitle"
      :lines="consoleLines"
      :exit="consoleExit"
      :loading="logLoading"
      :running="running !== null"
      @close="consoleOpen = false"
      @stop="stop"
    />

    <InstanceEditor
      v-if="editorOpen && editorInstance"
      :name="editorInstance"
      @close="editorOpen = false"
      @saved="onSaved"
    />

    <div v-if="toast" class="toast">{{ toast }}</div>
  </div>
</template>

<style scoped>
.shell {
  display: grid;
  grid-template-columns: 220px 1fr;
  height: 100%;
}

.sidebar {
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--border);
  background: #12151b;
  padding: 18px 14px;
  gap: 18px;
}

.brand {
  display: flex;
  gap: 10px;
  align-items: center;
}

.mark {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 9px;
  background: var(--accent-weak);
  color: var(--accent);
  font-size: 18px;
}

.brand strong {
  display: block;
  font-size: 14px;
}

.brand small {
  color: var(--muted);
  font-size: 11px;
}

nav {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

nav button {
  text-align: left;
  background: transparent;
  border-color: transparent;
  color: var(--muted);
  padding: 9px 10px;
}

nav button.active {
  background: var(--panel-2);
  border-color: var(--border);
  color: var(--text);
}

.sidebar-foot {
  margin-top: auto;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.sidebar-foot .mono {
  font-size: 10px;
  color: var(--muted);
  word-break: break-all;
}

.small {
  font-size: 12px;
  padding: 5px 9px;
}

main {
  display: flex;
  flex-direction: column;
  padding: 22px 26px;
  min-width: 0;
  overflow: hidden;
}

header {
  display: flex;
  align-items: baseline;
  gap: 14px;
  margin-bottom: 18px;
}

h1 {
  font-size: 20px;
  margin: 0;
  font-weight: 600;
}

.muted {
  color: var(--muted);
  font-size: 12px;
  margin: 0;
}

.running {
  color: var(--accent);
  font-size: 12px;
  margin: 0;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 6px;
}

.dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--accent);
  box-shadow: 0 0 8px var(--accent);
}

.error {
  background: #2a1717;
  border: 1px solid #5a2a2a;
  color: #f0b4b0;
  padding: 9px 12px;
  border-radius: 8px;
  font-size: 12px;
  cursor: pointer;
  margin: 0 0 14px;
  white-space: pre-wrap;
}

.toast {
  position: fixed;
  right: 22px;
  bottom: 22px;
  background: var(--panel-2);
  border: 1px solid var(--border);
  padding: 10px 14px;
  border-radius: 8px;
  font-size: 12px;
}
</style>
