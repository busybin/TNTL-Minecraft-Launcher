<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { api, events, type Bootstrap, type GameExit, type InstanceView, type UnlistenFn } from "./api";
import Icon from "./components/Icon.vue";
import InstancesView from "./views/InstancesView.vue";
import InstallView from "./views/InstallView.vue";
import SettingsView from "./views/SettingsView.vue";
import GameConsole from "./views/GameConsole.vue";
import InstanceEditor from "./views/InstanceEditor.vue";
import ImportDialog from "./views/ImportDialog.vue";
import ModpackDialog from "./views/ModpackDialog.vue";
import { t } from "./i18n";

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
const editorModpack = computed(
  () => instances.value.find((instance) => instance.name === editorInstance.value)?.modpack ?? null,
);

const importOpen = ref(false);
const modpackOpen = ref(false);

const nav = computed(() => [
  { id: "instances" as Page, label: t("nav.instances"), icon: "grid" },
  { id: "install" as Page, label: t("nav.install"), icon: "download" },
  { id: "settings" as Page, label: t("nav.settings"), icon: "settings" },
]);

const heading = computed<{ title: string; subtitle: string }>(() => {
  switch (page.value) {
    case "install":
      return { title: t("app.install"), subtitle: t("app.installSubtitle") };
    case "settings":
      return { title: t("app.settings"), subtitle: t("app.settingsSubtitle") };
    default:
      return { title: t("app.library"), subtitle: t("app.librarySubtitle") };
  }
});
const root = computed(() => bootstrap.value?.root ?? "…");
const shortRoot = computed(() => {
  const value = root.value;
  return value.length > 34 ? `…${value.slice(-33)}` : value;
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
  consoleTitle.value = t("app.lastLog", { name });
  consoleExit.value = null;
  logLoading.value = true;
  consoleOpen.value = true;
  try {
    const text = await api.readInstanceLog(name);
    consoleLines.value = text ? text.split("\n") : [t("app.noLog")];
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
  if (!window.confirm(t("app.deleteConfirm", { name }))) return;
  try {
    await api.deleteInstance(name);
    notify(t("app.deleted", { name }));
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

function onSaved() {
  editorOpen.value = false;
  notify(t("app.saved"));
  refresh();
}

function onDuplicated(name: string) {
  editorOpen.value = false;
  notify(t("app.duplicated", { name }));
  refresh();
}

function onImported(name: string) {
  importOpen.value = false;
  notify(t("app.imported", { name }));
  refresh();
}

function onModpackInstalled(name: string) {
  modpackOpen.value = false;
  notify(t("app.modpackInstalled", { name }));
  refresh();
}

const unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  await refresh();
  for (const listen of [
    () => events.onGameLine((line) => pushLine(line)),
    () =>
      events.onGameExit((exit) => {
        consoleExit.value = exit;
        if (running.value === exit.instance) running.value = null;
        refresh();
      }),
  ]) {
    try {
      unlisteners.push(await listen());
    } catch (cause) {
      error.value = String(cause);
    }
  }
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
});
</script>

<template>
  <div class="shell">
    <aside class="rail">
      <div class="logo" title="MC Launcher">
        <Icon name="cube" :size="22" />
      </div>

      <nav>
        <button
          v-for="item in nav"
          :key="item.id"
          class="nav-item"
          :class="{ active: page === item.id }"
          :title="item.label"
          @click="page = item.id"
        >
          <Icon :name="item.icon" :size="20" />
          <span>{{ item.label }}</span>
        </button>
      </nav>

      <div class="rail-foot">
        <button class="icon" :title="t('app.refresh')" @click="refresh">
          <Icon name="refresh" />
        </button>
      </div>
    </aside>

    <main>
      <header class="topbar">
        <div class="titles">
          <h1>{{ heading.title }}</h1>
          <p class="sub">{{ heading.subtitle }}</p>
        </div>
        <div class="top-actions">
          <span class="root mono" :title="root"><Icon name="folder" :size="13" />{{ shortRoot }}</span>
          <button v-if="running" class="running-pill" @click="consoleOpen = true">
            <i class="dot" />
            {{ running }}
          </button>
        </div>
      </header>

      <p v-if="error" class="error" @click="error = null">{{ error }}</p>

      <Transition name="page" mode="out-in">
        <InstancesView
          v-if="page === 'instances'"
          key="instances"
          :instances="instances"
          :running="running"
          :busy="busy"
          @launch="launch"
          @stop="stop"
          @log="showLog"
          @edit="edit"
          @remove="remove"
          @new="page = 'install'"
          @import-mc="importOpen = true"
          @modpack="modpackOpen = true"
          @refresh="refresh"
        />

        <InstallView
          v-else-if="page === 'install'"
          key="install"
          :installed="bootstrap?.installed_versions ?? []"
          @installed="refresh"
          @console="showLog"
        />

        <SettingsView
          v-else
          key="settings"
          :root="root"
          :java="bootstrap?.java ?? []"
          :instances="instances"
          @refresh="refresh"
        />
      </Transition>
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

    <ImportDialog v-if="importOpen" @close="importOpen = false" @imported="onImported" />

    <ModpackDialog v-if="modpackOpen" @close="modpackOpen = false" @installed="onModpackInstalled" />

    <InstanceEditor
      v-if="editorOpen && editorInstance"
      :name="editorInstance"
      :modpack="editorModpack"
      @close="editorOpen = false"
      @saved="onSaved"
      @duplicated="onDuplicated"
    />

    <Transition name="toast">
      <div v-if="toast" class="toast">{{ toast }}</div>
    </Transition>
  </div>
</template>

<style scoped>
.shell {
  display: grid;
  grid-template-columns: 88px 1fr;
  height: 100%;
  position: relative;
  z-index: 1;
}

.rail {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 18px;
  padding: 18px 0 16px;
  border-right: 1px solid var(--border);
  background: rgba(9, 13, 18, 0.72);
  backdrop-filter: blur(16px);
}

.logo {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  border-radius: 14px;
  color: #06210f;
  background: linear-gradient(145deg, #7cf0a5, #43cf7c);
  box-shadow: 0 10px 26px rgba(92, 224, 140, 0.3);
}

nav {
  display: flex;
  flex-direction: column;
  gap: 6px;
  width: 100%;
  padding: 0 10px;
}

.nav-item {
  flex-direction: column;
  gap: 5px;
  width: 100%;
  padding: 10px 4px 8px;
  border-color: transparent;
  background: transparent;
  color: var(--muted);
  font-size: 10.5px;
  letter-spacing: 0.02em;
  border-radius: 12px;
}

.nav-item:hover:not(:disabled) {
  color: var(--text);
  background: rgba(255, 255, 255, 0.045);
  border-color: transparent;
}

.nav-item.active {
  color: var(--text);
  background: linear-gradient(180deg, rgba(92, 224, 140, 0.16), rgba(92, 224, 140, 0.05));
  border-color: rgba(92, 224, 140, 0.22);
  box-shadow: inset 0 0 0 1px rgba(92, 224, 140, 0.05);
}

.nav-item.active svg {
  color: var(--accent);
  filter: drop-shadow(0 0 8px rgba(92, 224, 140, 0.5));
}

.rail-foot {
  margin-top: auto;
}

.rail-foot .icon {
  width: 38px;
  height: 38px;
}

main {
  display: flex;
  flex-direction: column;
  padding: 26px 30px 22px;
  min-width: 0;
  overflow: hidden;
}

.topbar {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 18px;
  margin-bottom: 18px;
}

h1 {
  font-size: 26px;
  line-height: 1.1;
  margin: 0;
  font-weight: 680;
  letter-spacing: -0.02em;
}

.sub {
  margin: 5px 0 0;
  font-size: 12.5px;
  color: var(--muted);
}

.top-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-top: 4px;
}

.root {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  max-width: 330px;
  font-size: 11px;
  color: var(--muted-2);
  background: rgba(255, 255, 255, 0.03);
  border: 1px solid var(--border);
  padding: 6px 10px;
  border-radius: 999px;
  overflow: hidden;
  white-space: nowrap;
}

.root svg {
  flex: none;
  color: var(--muted);
}

.running-pill {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 11.5px;
  color: var(--accent);
  background: var(--accent-soft);
  border: 1px solid rgba(92, 224, 140, 0.3);
  border-radius: 999px;
  padding: 6px 12px;
}

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent);
  box-shadow: 0 0 10px var(--accent);
  animation: pulse 2s ease-in-out infinite;
}

.toast {
  position: fixed;
  left: 50%;
  bottom: 26px;
  transform: translateX(-50%);
  background: rgba(22, 30, 40, 0.96);
  border: 1px solid var(--border-strong);
  color: var(--text);
  padding: 10px 18px;
  border-radius: 999px;
  font-size: 12.5px;
  box-shadow: var(--shadow);
  z-index: 30;
}

.page-enter-active,
.page-leave-active {
  transition: opacity 160ms ease, transform 160ms ease;
}

.page-enter-from {
  opacity: 0;
  transform: translateY(6px);
}

.page-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}

.toast-enter-active,
.toast-leave-active {
  transition: opacity 180ms ease, transform 180ms ease;
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translate(-50%, 8px);
}
</style>
