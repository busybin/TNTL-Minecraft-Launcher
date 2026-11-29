<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  api,
  events,
  type Bootstrap,
  type BrokenInstance,
  type GameExit,
  type InstanceView,
  imageUrl,
  type LauncherSettings,
  type InstanceLocation,
  type RemovedInstance,
  type RootsState,
  type SessionState,
  type SourceView,
  type UnlistenFn,
} from "./api";
import Icon from "./components/Icon.vue";
import SkinHead from "./components/SkinHead.vue";
import JavaPrompt from "./components/JavaPrompt.vue";
import InstancesView from "./views/InstancesView.vue";
import InstallView from "./views/InstallView.vue";
import SettingsView from "./views/SettingsView.vue";
import AccountsView from "./views/AccountsView.vue";
import GameConsole from "./views/GameConsole.vue";
import InstanceDetail from "./views/InstanceDetail.vue";
import ImportDialog from "./views/ImportDialog.vue";
import ModpackDialog from "./views/ModpackDialog.vue";
import OnboardingDialog from "./views/OnboardingDialog.vue";
import FirstRunView from "./views/FirstRunView.vue";
import { t } from "./i18n";
import { maybePromptJava } from "./javaPrompt";
import { startInstallListeners } from "./installState";

type Page = "instances" | "install" | "accounts" | "settings";

const page = ref<Page>("instances");
const bootstrap = ref<Bootstrap | null>(null);
const instances = ref<InstanceView[]>([]);
/** Instance folders the library cannot load, and entries the user removed. */
const brokenInstances = ref<BrokenInstance[]>([]);
const removedInstances = ref<RemovedInstance[]>([]);
const running = ref<string | null>(null);
/** Second close request while a game runs always closes; see onCloseRequested. */
let closeArmed = false;
const busy = ref<string | null>(null);
const error = ref<string | null>(null);
const toast = ref<string | null>(null);
let toastTimer: number | null = null;
/** Instance just removed from the list; files stay until the user deletes them. */
const removedFolder = ref<InstanceLocation | null>(null);

const consoleOpen = ref(false);
const consoleTitle = ref("");
const consoleInstance = ref<string | null>(null);
const consoleLines = ref<string[]>([]);
const consoleExit = ref<GameExit | null>(null);
const logLoading = ref(false);
let logRequest = 0;

const detailInstance = ref<string | null>(null);
const detailKey = ref(0);
const reloadTick = ref(0);
const detailModpack = computed(
  () => instances.value.find((instance) => instance.name === detailInstance.value)?.modpack ?? null,
);

const importOpen = ref(false);
const importPath = ref("");
const accountOpen = ref(false);
const accountName = ref("");
const accountError = ref<string | null>(null);
const accountBusy = ref(false);
const pendingLaunch = ref<string | null>(null);
/** Instance that refused to start because it has no maximum memory yet. */
const memoryPrompt = ref<string | null>(null);

/** Avatar of the account that will launch games, shown in the rail's foot. */
const currentAccount = computed(
  () => bootstrap.value?.accounts.accounts.find((entry) => entry.id === bootstrap.value?.accounts.current) ?? null,
);
const currentAccountSkin = ref<ArrayBuffer | null>(null);
watch(
  currentAccount,
  async (account) => {
    if (!account?.has_skin) {
      currentAccountSkin.value = null;
      return;
    }
    try {
      currentAccountSkin.value = await api.accountSkin(account.id);
    } catch {
      currentAccountSkin.value = null;
    }
  },
  { immediate: true },
);
const modpackOpen = ref(false);
const modpackPath = ref<string | null>(null);
const settings = ref<LauncherSettings>({
  concurrency: 8,
  hide_on_launch: false,
  quit_on_launch: false,
  theme: "dark",
  background: null,
  proxy_mode: "none",
  proxy_url: null,
  proxy_username: null,
  proxy_password: null,
  onboarded: true,
  msa_client_id: null,
  curseforge_api_key: null,
});
const backgroundUrl = ref<string | null>(null);
const onboardingOpen = ref(false);
/** Shown until the user picks a data directory; nothing is created for them. */
const firstRun = ref(false);
const session = ref<SessionState | null>(null);
let themeMedia: MediaQueryList | null = null;

const archiveOpen = ref(false);
const archivePath = ref<string | null>(null);
const archiveName = ref("");
const archiveBusy = ref(false);
const archiveError = ref<string | null>(null);

const nav = computed(() => [
  { id: "instances" as Page, label: t("nav.instances"), icon: "grid" },
  { id: "install" as Page, label: t("nav.install"), icon: "download" },
  { id: "accounts" as Page, label: t("nav.accounts"), icon: "user" },
  { id: "settings" as Page, label: t("nav.settings"), icon: "settings" },
]);

const heading = computed<{ title: string; subtitle: string }>(() => {
  switch (page.value) {
    case "install":
      return { title: t("app.install"), subtitle: t("app.installSubtitle") };
    case "accounts":
      return { title: t("app.accounts"), subtitle: t("app.accountsSubtitle") };
    case "settings":
      return { title: t("app.settings"), subtitle: t("app.settingsSubtitle") };
    default:
      return { title: t("app.library"), subtitle: t("app.librarySubtitle") };
  }
});
const root = computed(() => bootstrap.value?.root ?? "…");
const rootMenuOpen = ref(false);
// Game directories the user added. The top-right control is about these, not
// about the launcher's own data directory: that one only holds settings.
const sourceMenuOpen = ref(false);
const sources = ref<SourceView[]>([]);
const activeSource = ref<string>("");

async function loadSources() {
  try {
    sources.value = await api.listSources();
  } catch {
    sources.value = [];
  }
  if (activeSource.value && !sources.value.some((entry) => entry.path === activeSource.value)) {
    activeSource.value = "";
  }
}

/** Prefer the game folder a path sits in, so the button stays short. */
function sourceLabel(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts.slice(-2).join("/") || path;
}

async function addSourceFolder() {
  try {
    const picked = await api.pickFolder(t("app.addSourceTitle"));
    if (!picked) return;
    sources.value = await api.addSource(picked);
    await refresh();
  } catch (cause) {
    notify(String(cause));
  }
}

async function removeSourceFolder(path: string) {
  try {
    sources.value = await api.removeSource(path);
    if (activeSource.value === path) activeSource.value = "";
    await refresh();
  } catch (cause) {
    notify(String(cause));
  }
}

const rootsState = ref<RootsState | null>(null);

let refreshToken = 0;

async function refresh() {
  const token = ++refreshToken;
  try {
    const [data, broken, removed] = await Promise.all([
      api.bootstrap(),
      api.brokenInstances().catch(() => []),
      api.removedInstances().catch(() => []),
    ]);
    if (token !== refreshToken) return;
    bootstrap.value = data;
    instances.value = data.instances;
    brokenInstances.value = broken;
    removedInstances.value = removed;
    const current = await api.runningInstance();
    if (token !== refreshToken) return;
    running.value = current;
    await loadSources();
    error.value = null;
  } catch (cause) {
    if (token === refreshToken) error.value = String(cause);
  }
}

function notify(message: string) {
  toast.value = message;
  armToast();
}

/** Auto-hide the toast, but only while the pointer is not resting on it. */
function armToast() {
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = null;
    toastTimer = null;
  }, 3200);
}

function holdToast() {
  if (toastTimer !== null) {
    window.clearTimeout(toastTimer);
    toastTimer = null;
  }
}

/** Lines the game emitted since the last paint; see `flushLines`. */
let lineBuffer: string[] = [];
let lineTimer: number | null = null;

function flushLines() {
  if (lineTimer !== null) {
    window.clearTimeout(lineTimer);
    lineTimer = null;
  }
  if (!lineBuffer.length) return;
  const lines = consoleLines.value;
  lines.push(...lineBuffer);
  lineBuffer = [];
  if (lines.length > 4000) lines.splice(0, lines.length - 4000);
}

/** A running game emits lines faster than the view can paint them; collect
 *  them for a moment so one batch costs one render instead of hundreds. */
function pushLine(line: string) {
  lineBuffer.push(line);
  if (lineTimer === null) lineTimer = window.setTimeout(flushLines, 120);
}

function clearLines() {
  if (lineTimer !== null) {
    window.clearTimeout(lineTimer);
    lineTimer = null;
  }
  lineBuffer = [];
  consoleLines.value = [];
}

async function launch(name: string) {
  busy.value = name;
  error.value = null;
  clearLines();
  consoleExit.value = null;
  consoleTitle.value = name;
  consoleInstance.value = name;
  try {
    await api.launchInstance(name);
    // A launch bumps the play count and last-played date shown on the cards.
    // Refresh before claiming the running slot: `refresh` re-reads that slot
    // from the backend and must not clear it.
    await refresh();
    running.value = name;
    consoleOpen.value = true;
    const window = getCurrentWindow();
    if (settings.value.hide_on_launch) {
      await window.hide().catch(() => undefined);
    } else {
      // Stay in front so the live log and its diagnosis are readable while
      // the game boots. A user who wants the old behaviour turns the setting
      // on; it no longer happens silently.
      await window.unminimize().catch(() => undefined);
      await window.show().catch(() => undefined);
      await window.setFocus().catch(() => undefined);
    }
  } catch (cause) {
    const message = String(cause);
    if (message.includes("add an account first")) {
      pendingLaunch.value = name;
      accountError.value = null;
      accountOpen.value = true;
    } else if (message.includes("set the maximum memory")) {
      // New instances carry no memory choice; send the user to the slider.
      memoryPrompt.value = name;
    } else if (!maybePromptJava(message, () => void relaunchWithNewJava(name))) {
      error.value = message;
    }
  } finally {
    busy.value = null;
  }
}

function closeAccountPrompt() {
  accountOpen.value = false;
  pendingLaunch.value = null;
  accountError.value = null;
}

/** Add the missing offline account, then retry the launch that asked for it. */
async function addAccountAndPlay() {
  const name = accountName.value.trim();
  if (!name) return;
  accountBusy.value = true;
  accountError.value = null;
  try {
    await api.addOfflineAccount(name);
    await refresh();
    const target = pendingLaunch.value;
    accountOpen.value = false;
    accountName.value = "";
    pendingLaunch.value = null;
    if (target) await launch(target);
  } catch (cause) {
    accountError.value = String(cause);
  } finally {
    accountBusy.value = false;
  }
}

/** A stale Java override would keep failing, so drop it before retrying. */
async function relaunchWithNewJava(name: string) {
  try {
    await api.clearInstanceJava(name);
  } catch {
    // The override is only a hint; a failed reset must not block the retry.
  }
  await launch(name);
}

async function stop() {
  try {
    await api.stopGame();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function showLog(name: string) {
  const token = ++logRequest;
  consoleTitle.value = t("app.lastLog", { name });
  consoleInstance.value = name;
  consoleExit.value = null;
  clearLines();
  logLoading.value = true;
  consoleOpen.value = true;
  try {
    const text = await api.readInstanceLog(name);
    if (token !== logRequest) return;
    consoleLines.value = text ? text.replace(/\n$/, "").split("\n") : [t("app.noLog")];
  } catch (cause) {
    if (token !== logRequest) return;
    consoleLines.value = [String(cause)];
  } finally {
    if (token === logRequest) logLoading.value = false;
  }
}

function goPage(next: Page) {
  detailInstance.value = null;
  page.value = next;
}

function openDetail(name: string) {
  page.value = "instances";
  detailInstance.value = name;
  detailKey.value += 1;
}

function closeDetail() {
  detailInstance.value = null;
  page.value = "instances";
}

/** Jump straight to the memory slider after a refused launch. */
function openMemorySettings() {
  const name = memoryPrompt.value;
  memoryPrompt.value = null;
  if (name) openDetail(name);
}

async function remove(name: string) {
  if (!window.confirm(t("app.removeConfirm", { name }))) return;
  try {
    // Only the list entry goes away; nothing on disk is touched. The backend
    // resolves the folder to open: an imported instance's game directory is
    // outside the launcher entry.
    const location = await api.deleteInstance(name);
    if (detailInstance.value === name) detailInstance.value = null;
    removedFolder.value = location;
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

function closeRemovedFolder() {
  removedFolder.value = null;
}

/** Drop a folder whose `instance.json` is broken; nothing on disk changes. */
async function forgetDir(name: string, dir: string) {
  if (!window.confirm(t("instances.forgetBrokenConfirm", { name }))) return;
  try {
    const removed = await api.forgetInstanceDir(name, dir);
    removedFolder.value = {
      name,
      dir: removed,
      game_dir: removed,
      shared_root: root.value,
      external_game_dir: false,
      files_dir: removed,
    };
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

/** Put a removed entry back; its files were never touched. */
async function restoreRemoved(name: string, dir: string) {
  try {
    await api.restoreInstance(name, dir);
    notify(t("instances.restored", { name }));
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

/** Drop a removed entry for good; its folder and files are kept. */
async function dismissRemoved(name: string, dir: string) {
  if (!window.confirm(t("instances.dismissConfirm", { name }))) return;
  try {
    await api.dismissInstance(name, dir);
    notify(t("instances.dismissed", { name }));
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function openAnyPath(path: string) {
  try {
    await api.openPath(path);
  } catch (cause) {
    error.value = String(cause);
  }
}

/** Put the entry back; the files were never touched, so this is enough. */
async function undoRemove() {
  const target = removedFolder.value;
  if (!target) return;
  try {
    await api.restoreInstance(target.name, target.dir);
    removedFolder.value = null;
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function openRemovedFolder() {
  const target = removedFolder.value;
  if (!target) return;
  try {
    await api.openPath(target.files_dir);
  } catch (cause) {
    error.value = String(cause);
  }
}

/** Library entry of a removed imported instance: configuration and logs only. */
async function openRemovedConfigFolder() {
  const target = removedFolder.value;
  if (!target) return;
  try {
    await api.openPath(target.dir);
  } catch (cause) {
    error.value = String(cause);
  }
}

function onSaved(next: string) {
  notify(t("app.saved"));
  if (next !== detailInstance.value) {
    detailInstance.value = next;
    detailKey.value += 1;
  }
  refresh();
}

function onDuplicated(name: string) {
  notify(t("app.duplicated", { name }));
  refresh();
}

function openImport(initial = "") {
  importPath.value = initial;
  importOpen.value = true;
}

function onImported(names: string[], failures: string[] = []) {
  importOpen.value = false;
  const message = names.length === 1
    ? t("app.imported", { name: names[0] })
    : t("app.importedMany", { count: names.length });
  // Versions that were ticked but could not be registered must be visible;
  // the old code only wrote them to the terminal.
  notify(failures.length ? `${message} — ${failures.join("; ")}` : message);
  refresh();
}

function onModpackInstalled(name: string) {
  modpackOpen.value = false;
  notify(t("app.modpackInstalled", { name }));
  refresh();
}

async function openRootMenu() {
  if (running.value) return;
  rootMenuOpen.value = !rootMenuOpen.value;
  if (!rootMenuOpen.value) return;
  try {
    rootsState.value = await api.roots();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function applyRoot(path: string) {
  rootMenuOpen.value = false;
  if (path === root.value) return;
  try {
    rootsState.value = await api.setRoot(path);
    detailInstance.value = null;
    removedFolder.value = null;
    // Settings live inside the data directory: the old object belongs to the
    // previous root and saving it here would copy its keys over.
    settings.value = await api.launcherSettings().catch(() => settings.value);
    applyTheme(settings.value.theme);
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function forgetRoot(path: string) {
  try {
    rootsState.value = await api.forgetRoot(path);
    session.value = await api.session().catch(() => null);
    if (!session.value?.configured) {
      // The list is empty now: ask for a directory instead of showing an
      // empty library that looks like data loss.
      firstRun.value = true;
      bootstrap.value = null;
      instances.value = [];
      removedFolder.value = null;
      return;
    }
    detailInstance.value = null;
    removedFolder.value = null;
    settings.value = await api.launcherSettings().catch(() => settings.value);
    applyTheme(settings.value.theme);
    await refresh();
  } catch (cause) {
    error.value = String(cause);
  }
}

async function chooseRoot() {
  rootMenuOpen.value = false;
  try {
    const path = await api.pickFolder(t("app.chooseRoot"));
    if (!path) return;
    const info = await api.pathInfo(path);
    if (info.kind === "data") {
      await applyRoot(info.path);
    } else if (info.kind === "empty") {
      if (window.confirm(t("app.createRootConfirm", { path: info.path }))) {
        await api.chooseDataRoot(info.path);
        // Settings and theme live inside the data directory; the previous
        // root's object must not leak into the new one.
        rootsState.value = await api.roots().catch(() => rootsState.value);
        settings.value = await api.launcherSettings().catch(() => settings.value);
        applyTheme(settings.value.theme);
        detailInstance.value = null;
        removedFolder.value = null;
        await refresh();
      }
    } else {
      // A game directory: offer to register it instead of switching to it.
      openImport(info.path);
      return;
    }
    rootMenuOpen.value = true;
  } catch (cause) {
    error.value = String(cause);
  }
}

async function pickArchive() {
  const path = await api.pickFile(t("instances.importArchiveTitle"), ["zip"]);
  if (!path) return;
  archivePath.value = path;
  const stem = path.split(/[\\/]/).pop() ?? "instance";
  archiveName.value = stem.replace(/\.zip$/i, "");
  archiveError.value = null;
  archiveOpen.value = true;
}

async function confirmArchive() {
  if (!archivePath.value) return;
  const name = archiveName.value.trim();
  if (!name) return;
  archiveBusy.value = true;
  archiveError.value = null;
  try {
    const instance = await api.importArchive(archivePath.value, name);
    archiveOpen.value = false;
    archivePath.value = null;
    notify(t("app.importedArchive", { name: instance.name }));
    await refresh();
  } catch (cause) {
    archiveError.value = String(cause);
  } finally {
    archiveBusy.value = false;
  }
}

async function onSettings(next: LauncherSettings) {
  settings.value = next;
}

function applyTheme(theme: string) {
  const resolved =
    theme === "system"
      ? window.matchMedia("(prefers-color-scheme: light)").matches
        ? "light"
        : "dark"
      : theme;
  document.documentElement.dataset.theme = resolved === "light" ? "light" : "dark";
}

function followSystemTheme() {
  themeMedia?.removeEventListener("change", onSystemTheme);
  themeMedia = null;
  if (settings.value.theme !== "system") return;
  themeMedia = window.matchMedia("(prefers-color-scheme: light)");
  themeMedia.addEventListener("change", onSystemTheme);
}

function onSystemTheme() {
  applyTheme("system");
}

let backgroundRequest = 0;

async function loadBackground(path: string | null) {
  const token = ++backgroundRequest;
  if (backgroundUrl.value) {
    URL.revokeObjectURL(backgroundUrl.value);
    backgroundUrl.value = null;
  }
  if (!path) return;
  try {
    const bytes = await api.backgroundImage();
    if (token !== backgroundRequest) return;
    if (bytes.byteLength) backgroundUrl.value = imageUrl(bytes, path);
  } catch {
    // A missing background file is not worth an error banner.
  }
}

watch(
  settings,
  (next, previous) => {
    applyTheme(next.theme);
    followSystemTheme();
    // Every settings save emits the whole object; re-reading a 20 MB wallpaper
    // for a theme click is not free.
    if (next.background !== previous?.background) void loadBackground(next.background);
  },
  { deep: true },
);

function openModpack() {
  modpackPath.value = null;
  modpackOpen.value = true;
}

async function onDrop(paths: string[]) {
  const file = paths[0];
  if (!file) return;
  const lower = file.toLowerCase();
  if (await api.isDirectory(file)) {
    openImport(file);
    return;
  }
  if (lower.endsWith(".mrpack")) {
    modpackPath.value = file;
    modpackOpen.value = true;
    return;
  }
  if (!lower.endsWith(".jar") && !lower.endsWith(".zip")) return;
  const name = file.split(/[\\/]/).pop() ?? file;
  try {
    if (lower.endsWith(".jar")) {
      if (!detailInstance.value) {
        notify(t("app.dropNeedInstance"));
        return;
      }
      await api.addLocalMod(detailInstance.value, file);
      notify(t("app.droppedMod", { file: name }));
      reloadTick.value += 1;
      return;
    }
    // A zip can be a resource pack, a world, a pack or an instance archive;
    // guessing "resource pack" used to install world backups into shaderpacks.
    const kind = await api.archiveKind(file);
    if (kind === "modpack") {
      modpackPath.value = file;
      modpackOpen.value = true;
      return;
    }
    if (kind === "instance") {
      archivePath.value = file;
      archiveName.value = name.replace(/\.zip$/i, "");
      archiveError.value = null;
      archiveOpen.value = true;
      return;
    }
    if (!detailInstance.value) {
      notify(t("app.dropNeedInstance"));
      return;
    }
    if (kind === "resource_pack") {
      await api.addLocalContent(detailInstance.value, "resourcepack", file);
      notify(t("app.droppedContent", { file: name }));
    } else if (kind === "world") {
      const world = await api.importWorld(detailInstance.value, file);
      notify(t("app.droppedWorld", { name: world.name }));
    } else {
      notify(t("app.dropUnknown", { file: name }));
      return;
    }
    reloadTick.value += 1;
  } catch (cause) {
    error.value = String(cause);
  }
}

const unlisteners: UnlistenFn[] = [];

async function onFirstRunDone(games: string | null) {
  firstRun.value = false;
  removedFolder.value = null;
  session.value = await api.session().catch(() => null);
  settings.value = await api.launcherSettings().catch(() => settings.value);
  applyTheme(settings.value.theme);
  // Picking the data folder is only step one; decide the wizard after the
  // fresh root's settings have been loaded.
  onboardingOpen.value = !(session.value?.onboarded || settings.value.onboarded);
  await refresh();
  if (games) openImport(games);
}

onMounted(async () => {
  session.value = await api.session().catch(() => null);
  if (session.value && !session.value.configured) {
    firstRun.value = true;
  } else {
    await refresh();
  }
  void startInstallListeners();
  try {
    settings.value = await api.launcherSettings();
  } catch (cause) {
    error.value = String(cause);
  }
  applyTheme(settings.value.theme);
  followSystemTheme();
  // The wizard is a first-run thing. `bootstrap.onboarded` survives a data
  // directory switch, while a brand-new root has no `launcher.json` yet (its
  // default would show the wizard again on the second start).
  onboardingOpen.value = !(session.value?.onboarded || settings.value.onboarded);
  for (const listen of [
    () => events.onGameLine((line) => pushLine(line)),
    () =>
      events.onInstallDone((done) => {
        void refresh();
        // Open the new instance only when the user is watching the install;
        // yanking them out of Settings or a half-typed account loses work.
        if (done.instance && page.value === "install") openDetail(done.instance);
      }),
    () =>
      // The game's stdout is a pipe this process reads; closing the window ends
      // it. The game keeps running, but its console log stops here, so ask
      // first instead of dropping it silently. A second close within five
      // seconds proceeds: a webview that refuses to show dialogs (or a wedged
      // one) must not make the window impossible to close.
      getCurrentWindow().onCloseRequested((event) => {
        if (!running.value || closeArmed) return;
        if (window.confirm(t("app.closeWhileRunning"))) return;
        event.preventDefault();
        closeArmed = true;
        window.setTimeout(() => {
          closeArmed = false;
        }, 5000);
      }),
    () =>
      getCurrentWindow().onDragDropEvent((event) => {
        if (event.payload.type === "drop") void onDrop(event.payload.paths);
      }),
    () =>
      events.onGameExit(async (exit) => {
        // Paint the final lines before showing the window again: a long tail
        // used to keep the launcher unresponsive right after a crash.
        flushLines();
        consoleExit.value = exit;
        if (running.value === exit.instance) running.value = null;
        await getCurrentWindow().show();
        await getCurrentWindow().setFocus().catch(() => undefined);
        refresh();
        // A finished session changes saves, screenshots and crash reports, so
        // the open instance page has to reload its lists.
        reloadTick.value += 1;
      }),
  ]) {
    try {
      unlisteners.push(await listen());
    } catch (cause) {
      error.value = String(cause);
    }
  }
  // Last startup stage in the launcher log; a blank window stops before it.
  await api.frontendReady().catch(() => undefined);
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
  themeMedia?.removeEventListener("change", onSystemTheme);
  if (backgroundUrl.value) URL.revokeObjectURL(backgroundUrl.value);
});
</script>

<template>
  <FirstRunView
    v-if="firstRun"
    :legacy="session?.legacy ?? null"
    @done="onFirstRunDone"
  />
  <div v-if="backgroundUrl" class="wallpaper" :style="{ backgroundImage: `url(${backgroundUrl})` }" />

  <div class="shell">
    <aside class="rail">
      <div class="logo" title="TNTL (TNT Launcher)">
        <img src="/logo.png" alt="TNTL" />
      </div>

      <nav>
        <button
          v-for="item in nav"
          :key="item.id"
          class="nav-item"
          :class="{ active: page === item.id }"
          :title="item.label"
          @click="goPage(item.id)"
        >
          <Icon :name="item.icon" :size="20" />
          <span>{{ item.label }}</span>
        </button>
      </nav>

      <div class="rail-foot">
        <button
          class="account-pill"
          :title="currentAccount ? currentAccount.name : t('accounts.title')"
          @click="goPage('accounts')"
        >
          <SkinHead :bytes="currentAccountSkin" :size="38" />
        </button>
      </div>
    </aside>

    <main>
      <div v-if="error" class="error error-banner">
        <span class="error-text">{{ error }}</span>
        <button class="ghost error-close" type="button" :title="t('action.close')" @click="error = null">✕</button>
      </div>

      <InstanceDetail
        v-if="detailInstance"
        :key="`${detailInstance}-${detailKey}`"
        :name="detailInstance"
        :modpack="detailModpack"
        :os="bootstrap?.os ?? ''"
        :running="running === detailInstance"
        :busy="busy === detailInstance"
        :reload="reloadTick"
        @close="closeDetail"
        @saved="onSaved"
        @changed="refresh"
        @duplicated="onDuplicated"
        @launch="launch"
        @stop="stop"
        @log="showLog"
        @remove="remove"
      />

      <template v-else>
        <header class="topbar">
          <div class="titles">
            <h1>{{ heading.title }}</h1>
            <p class="sub">{{ heading.subtitle }}</p>
          </div>
          <div class="top-actions">
            <div class="root-wrap">
              <button
                class="root mono"
                type="button"
                :title="t('app.sourceHint')"
                @click="sourceMenuOpen = !sourceMenuOpen"
              >
                <Icon name="folder" :size="13" />{{
                  activeSource ? sourceLabel(activeSource) : t("app.allSources")
                }}
                <Icon name="chevron" :size="11" />
              </button>
              <div v-if="sourceMenuOpen" class="menu-scrim" @click="sourceMenuOpen = false" />
              <div v-if="sourceMenuOpen" class="root-menu">
                <button
                  type="button"
                  class="add-root"
                  :class="{ active: !activeSource }"
                  @click="activeSource = ''; sourceMenuOpen = false"
                >
                  {{ t("app.allSources") }}
                </button>
                <div v-for="entry in sources" :key="entry.path" class="root-row">
                  <button
                    type="button"
                    :class="{ active: entry.path === activeSource }"
                    :title="entry.path"
                    @click="activeSource = entry.path; sourceMenuOpen = false"
                  >
                    {{ sourceLabel(entry.path) }}
                    <span v-if="!entry.available" class="root-missing">{{ t("instances.sourceMissing") }}</span>
                  </button>
                  <button
                    class="forget-root"
                    type="button"
                    :title="t('instances.removeSource')"
                    @click.stop="removeSourceFolder(entry.path)"
                  >
                    <Icon name="close" :size="11" />
                  </button>
                </div>
                <button class="add-root" type="button" @click="sourceMenuOpen = false; addSourceFolder()">
                  <Icon name="folder" :size="13" />{{ t("app.addSource") }}
                </button>
                <button class="add-root" type="button" @click="sourceMenuOpen = false; openRootMenu()">
                  <Icon name="settings" :size="13" />{{ t("app.switchRoot") }}
                </button>
              </div>

              <div v-if="rootMenuOpen" class="menu-scrim" @click="rootMenuOpen = false" />
              <div v-if="rootMenuOpen" class="root-menu">
                <div
                  v-for="path in rootsState?.roots ?? []"
                  :key="path"
                  class="root-row"
                >
                  <button
                    type="button"
                    :class="{ active: path === root }"
                    :title="path"
                    @click="applyRoot(path)"
                  >
                    {{ path }}
                  </button>
                  <button
                    class="forget-root"
                    type="button"
                    :title="t('app.forgetRoot')"
                    @click.stop="forgetRoot(path)"
                  >
                    <Icon name="close" :size="11" />
                  </button>
                </div>
                <button class="add-root" type="button" @click="chooseRoot">
                  <Icon name="folder" :size="13" />{{ t("app.addRoot") }}
                </button>
              </div>
            </div>
            <button v-if="running" class="running-pill" @click="consoleOpen = true">
              <i class="dot" />
              {{ running }}
            </button>
          </div>
        </header>

        <Transition name="page" mode="out-in">
          <InstancesView
            v-if="page === 'instances'"
            key="instances"
            :instances="instances"
            :broken-dirs="brokenInstances"
            :removed-entries="removedInstances"
            :running="running"
            :busy="busy"
            :sources="sources"
            :active-source="activeSource"
            @select-source="(path: string) => (activeSource = path)"
            @add-source="addSourceFolder"
            @remove-source="removeSourceFolder"
            @launch="launch"
            @stop="stop"
            @log="showLog"
            @open="openDetail"
            @remove="remove"
            @forget-dir="forgetDir"
            @restore="restoreRemoved"
            @dismiss="dismissRemoved"
            @open-path="openAnyPath"
            @new="goPage('install')"
            @import-mc="openImport()"
            @import-archive="pickArchive"
            @modpack="openModpack"
            @refresh="refresh"
          />

          <InstallView
            v-else-if="page === 'install'"
            key="install"
            :installed="bootstrap?.installed_versions ?? []"
            @installed="refresh"
            @open="(name: string) => { if (name) openDetail(name); }"
            @console="showLog"
          />

          <AccountsView
            v-else-if="page === 'accounts'"
            key="accounts"
            :accounts="bootstrap?.accounts ?? { current: null, accounts: [], client_id: false }"
            @changed="refresh"
            @notify="notify"
            @open-settings="goPage('settings')"
          />

          <SettingsView
            v-else
            key="settings"
            :root="root"
            :java="bootstrap?.java ?? []"
            :instances="instances"
            :settings="settings"
            @settings="onSettings"
            @refresh="refresh"
          />
        </Transition>
      </template>
    </main>

    <GameConsole
      v-if="consoleOpen"
      :title="consoleTitle"
      :instance="consoleInstance"
      :lines="consoleLines"
      :exit="consoleExit && consoleExit.instance === consoleInstance ? consoleExit : null"
      :loading="logLoading"
      :running="consoleInstance !== null && running === consoleInstance"
      @close="consoleOpen = false"
      @stop="stop"
    />

    <ImportDialog
      v-if="importOpen"
      :initial-path="importPath"
      @close="importOpen = false"
      @imported="onImported"
    />

    <ModpackDialog
      v-if="modpackOpen"
      :initial-path="modpackPath"
      @close="modpackOpen = false"
      @installed="onModpackInstalled"
    />

    <div v-if="archiveOpen" class="archive-overlay" @click.self="archiveOpen = false">
      <section class="archive-dialog">
        <h3>{{ t("instances.importArchiveTitle") }}</h3>
        <p class="mono archive-path">{{ archivePath }}</p>
        <label>
          <span>{{ t("instances.archiveName") }}</span>
          <input v-model="archiveName" spellcheck="false" @keyup.enter="confirmArchive" />
        </label>
        <p v-if="archiveError" class="error">{{ archiveError }}</p>
        <div class="archive-actions">
          <button class="ghost" @click="archiveOpen = false">{{ t("action.cancel") }}</button>
          <button class="primary" :disabled="archiveBusy || !archiveName.trim()" @click="confirmArchive">
            {{ archiveBusy ? t("editor.working") : t("instances.importArchive") }}
          </button>
        </div>
      </section>
    </div>

    <div v-if="accountOpen" class="archive-overlay" @click.self="closeAccountPrompt">
      <section class="archive-dialog">
        <h3>{{ t("accounts.neededTitle") }}</h3>
        <p class="hint">{{ t("accounts.neededHint") }}</p>
        <label>
          <span>{{ t("accounts.name") }}</span>
          <input
            v-model="accountName"
            spellcheck="false"
            maxlength="16"
            :placeholder="t('accounts.namePlaceholder')"
            @keyup.enter="addAccountAndPlay"
          />
        </label>
        <p class="hint">{{ t("accounts.offlineHint") }}</p>
        <p v-if="accountError" class="error">{{ accountError }}</p>
        <div class="archive-actions">
          <button class="ghost" @click="closeAccountPrompt">{{ t("action.cancel") }}</button>
          <button class="ghost" @click="closeAccountPrompt(); goPage('accounts')">
            {{ t("app.accounts") }}
          </button>
          <button class="primary" :disabled="accountBusy || !accountName.trim()" @click="addAccountAndPlay">
            {{ accountBusy ? t("editor.working") : t("accounts.neededPlay") }}
          </button>
        </div>
      </section>
    </div>

    <div v-if="memoryPrompt" class="archive-overlay" @click.self="memoryPrompt = null">
      <section class="archive-dialog">
        <h3>{{ t("memory.neededTitle") }}</h3>
        <p class="hint">{{ t("memory.neededHint") }}</p>
        <div class="archive-actions">
          <button class="ghost" @click="memoryPrompt = null">{{ t("action.cancel") }}</button>
          <button class="primary" @click="openMemorySettings">{{ t("memory.neededGo") }}</button>
        </div>
      </section>
    </div>

    <JavaPrompt @installed="refresh" />

    <OnboardingDialog
      v-if="onboardingOpen"
      :settings="settings"
      @close="onboardingOpen = false"
      @settings="onSettings"
      @install="goPage('install')"
      @import-mc="openImport()"
    />

    <Transition name="toast">
      <div
        v-if="toast"
        class="toast"
        @mouseenter="holdToast"
        @mouseleave="armToast"
        @focusin="holdToast"
        @focusout="armToast"
      >{{ toast }}</div>
    </Transition>
    <Transition name="toast">
      <div v-if="removedFolder" class="removed-banner">
        <div class="removed-text">
          <span>{{ t("app.removedKept", { name: removedFolder.name }) }}</span>
          <code :title="removedFolder.files_dir">{{ removedFolder.files_dir }}</code>
          <small v-if="removedFolder.external_game_dir" class="removed-hint">
            {{ t("app.removedConfigIn", { path: removedFolder.dir }) }}
          </small>
        </div>
        <div class="removed-actions">
          <button class="ghost" type="button" @click="openRemovedFolder">{{ t("app.openFolder") }}</button>
          <button
            v-if="removedFolder.external_game_dir"
            class="ghost"
            type="button"
            @click="openRemovedConfigFolder"
          >{{ t("app.openConfigFolder") }}</button>
          <button class="ghost" type="button" @click="undoRemove">{{ t("app.undoRemove") }}</button>
          <button class="ghost" type="button" @click="closeRemovedFolder">{{ t("action.close") }}</button>
        </div>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.removed-banner {
  position: fixed;
  left: 18px;
  right: 18px;
  bottom: 18px;
  z-index: 30;
  display: flex;
  gap: 10px;
  align-items: flex-start;
  flex-wrap: wrap;
  padding: 12px 14px;
  border-radius: 14px;
  border: 1px solid var(--border-strong);
  background: var(--dialog-b, #1b1f23);
  box-shadow: 0 18px 40px rgba(0, 0, 0, 0.4);
  font-size: 12.5px;
}

.removed-text {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1 1 320px;
  min-width: 0;
}

.removed-banner code {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--muted);
  /* Windows paths are left-to-right even in an RTL interface. */
  direction: ltr;
  text-align: start;
  unicode-bidi: plaintext;
}

.removed-hint {
  color: var(--muted-2);
  font-size: 11.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.removed-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  flex: 0 0 auto;
}

.wallpaper {
  position: fixed;
  inset: 0;
  z-index: 0;
  background-size: cover;
  background-position: center;
  background-repeat: no-repeat;
  image-rendering: pixelated;
}

.wallpaper::after {
  content: "";
  position: absolute;
  inset: 0;
  background: var(--wall-scrim);
}

.shell {
  display: grid;
  grid-template-columns: 92px 1fr;
  height: 100%;
  position: relative;
  z-index: 1;
}

.rail {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 16px;
  padding: 16px 0 14px;
  border-inline-end: 2px solid var(--border);
  background-color: var(--rail-bg);
  background-image: var(--rail-texture);
  box-shadow: inset -2px 0 0 rgba(0, 0, 0, 0.35), inset 2px 0 0 rgba(255, 255, 255, 0.05);
}

.logo {
  display: grid;
  place-items: center;
  width: 48px;
  height: 48px;
  overflow: hidden;
  border: 2px solid var(--border);
  background: var(--slot);
  box-shadow: inset 2px 2px 0 var(--bevel-hi), inset -2px -2px 0 var(--bevel-lo);
}

.logo img {
  width: 42px;
  height: 42px;
  object-fit: contain;
  image-rendering: pixelated;
}

nav {
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: 100%;
  padding: 0 9px;
}

.nav-item {
  flex-direction: column;
  gap: 4px;
  width: 100%;
  padding: 9px 2px 7px;
  border: 2px solid transparent;
  background: transparent;
  box-shadow: none;
  color: var(--muted);
  font-size: 11px;
  letter-spacing: 0.02em;
  text-shadow: 1px 1px 0 rgba(0, 0, 0, 0.4);
}

.nav-item:hover:not(:disabled) {
  color: var(--text);
  background: var(--surface-3);
  border-color: var(--border);
  box-shadow: inset 2px 2px 0 var(--bevel-hi), inset -2px -2px 0 var(--bevel-lo);
}

.nav-item.active {
  color: var(--text);
  background: var(--slot);
  border-color: var(--gold);
  box-shadow: inset 2px 2px 0 rgba(255, 255, 255, 0.08), inset -2px -2px 0 rgba(0, 0, 0, 0.4);
}

.nav-item.active svg {
  color: var(--gold);
}

.rail-foot {
  margin-top: auto;
}

.account-pill {
  width: 46px;
  height: 46px;
  padding: 0;
  display: grid;
  place-items: center;
  border: 2px solid var(--border);
  background: var(--slot);
  box-shadow: inset 2px 2px 0 var(--bevel-hi), inset -2px -2px 0 var(--bevel-lo);
  overflow: hidden;
}

.account-pill:hover {
  border-color: var(--gold);
}

main {
  display: flex;
  flex-direction: column;
  padding: 24px 28px 20px;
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

main > .error {
  margin-bottom: 14px;
}

h1 {
  font-size: 24px;
  line-height: 1.15;
  margin: 0;
  font-weight: 400;
  letter-spacing: 0.01em;
  text-shadow: var(--heading-shadow);
}

.sub {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--muted);
}

.top-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-top: 4px;
}

.root-wrap {
  position: relative;
}

.root {
  cursor: pointer;
  font-family: var(--font);
  display: inline-flex;
  align-items: center;
  gap: 7px;
  max-width: 330px;
  font-size: 11px;
  color: var(--muted);
  background: var(--slot);
  border: 2px solid var(--border);
  box-shadow: inset 2px 2px 0 var(--bevel-hi), inset -2px -2px 0 var(--bevel-lo);
  padding: 6px 9px;
  overflow: hidden;
  white-space: nowrap;
}

.root svg {
  flex: none;
  color: var(--muted);
}

.root:disabled {
  cursor: default;
  opacity: 0.6;
}

.menu-scrim {
  position: fixed;
  inset: 0;
  z-index: 29;
}

.root-menu {
  position: absolute;
  right: 0;
  top: calc(100% + 6px);
  z-index: 30;
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 280px;
  max-width: 440px;
  padding: 6px;
  border: 2px solid var(--border);
  background: var(--panel);
  box-shadow: inset 2px 2px 0 var(--bevel-hi), inset -2px -2px 0 var(--bevel-lo), var(--shadow);
}

.root-menu button {
  overflow: hidden;
  padding: 7px 9px;
  border: 2px solid transparent;
  background: transparent;
  box-shadow: none;
  color: var(--muted);
  font: inherit;
  font-size: 11px;
  text-align: left;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.root-menu button:hover {
  background: var(--surface-3);
  border-color: var(--border);
  color: var(--text);
}

.root-menu button.active {
  background: var(--accent-soft);
  border-color: var(--gold);
  color: var(--accent);
}

.root-row {
  display: flex;
  align-items: center;
  gap: 2px;
}

.root-row > button:first-child {
  flex: 1;
  min-width: 0;
}

.root-menu .forget-root {
  flex: none;
  display: grid;
  place-items: center;
  width: 24px;
  height: 26px;
  padding: 0;
  color: var(--muted-2);
}

.root-menu .forget-root:hover {
  color: var(--danger);
  background: var(--danger-soft);
}

.root-menu .add-root {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 2px;
  padding-top: 8px;
  border-top: 2px solid var(--border);
}

.running-pill {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 11.5px;
  color: var(--accent);
  background: var(--accent-soft);
  border: 2px solid var(--border);
  box-shadow: inset 2px 2px 0 rgba(255, 255, 255, 0.08), inset -2px -2px 0 rgba(0, 0, 0, 0.35);
  padding: 5px 11px;
}

.dot {
  width: 8px;
  height: 8px;
  background: var(--accent);
  animation: pulse 1.4s steps(2, end) infinite;
}

.toast {
  position: fixed;
  left: 50%;
  bottom: 26px;
  transform: translateX(-50%);
  background: var(--toast-bg);
  border: 2px solid var(--border);
  color: var(--text);
  padding: 9px 16px;
  font-size: 12.5px;
  max-width: min(760px, calc(100vw - 48px));
  white-space: pre-wrap;
  user-select: text;
  box-shadow: inset 2px 2px 0 var(--bevel-hi), inset -2px -2px 0 var(--bevel-lo), var(--shadow);
  z-index: 30;
}

.page-enter-active,
.page-leave-active {
  transition: opacity 90ms linear;
}

.page-enter-from,
.page-leave-to {
  opacity: 0;
}

.toast-enter-active,
.toast-leave-active {
  transition: opacity 90ms linear;
}

.toast-enter-from,
.toast-leave-to {
  opacity: 0;
}

.archive-overlay {
  position: fixed;
  inset: 0;
  z-index: 24;
  display: grid;
  place-items: center;
  padding: 36px;
  background: var(--overlay);
}

.archive-dialog {
  width: min(480px, 100%);
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 18px;
  border: 2px solid var(--border);
  background: var(--panel);
  box-shadow: inset 2px 2px 0 var(--bevel-hi), inset -2px -2px 0 var(--bevel-lo), var(--shadow);
}

.archive-dialog h3 {
  margin: 0;
  font-size: 16px;
  font-weight: 400;
  letter-spacing: 0.04em;
  color: var(--text);
  text-shadow: var(--heading-shadow);
}

.archive-dialog label {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12px;
  color: var(--muted);
}

.archive-path {
  margin: 0;
  font-size: 11px;
  color: var(--muted-2);
  word-break: break-all;
}

.archive-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.hint {
  margin: 0;
  font-size: 11.5px;
  color: var(--muted-2);
  line-height: 1.6;
}
</style>
