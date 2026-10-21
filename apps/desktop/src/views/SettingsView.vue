<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import {
  api,
  events,
  formatBytes,
  type InstanceView,
  type JavaOffer,
  type JavaView,
  type RuntimeProgress,
  type UnlistenFn,
} from "../api";
import Icon from "../components/Icon.vue";
import { LOCALES, locale, setLocale, t } from "../i18n";

const props = defineProps<{
  root: string;
  java: JavaView[];
  instances: InstanceView[];
}>();

const emit = defineEmits<{ refresh: [] }>();

const copied = ref(false);

const offers = ref<JavaOffer[]>([]);
const offerError = ref<string | null>(null);
const selectedOffer = ref<string | null>(null);
const installingJava = ref(false);
const javaStage = ref<RuntimeProgress | null>(null);
const javaPercent = ref(0);
const javaResult = ref<string | null>(null);
const javaError = ref<string | null>(null);

const unlisteners: UnlistenFn[] = [];

const selectedOfferInfo = computed(() => offers.value.find((offer) => offer.component === selectedOffer.value) ?? null);

async function loadOffers() {
  try {
    offers.value = await api.javaOffers();
    const preferred =
      offers.value.find((offer) => offer.component === "java-runtime-gamma") ?? offers.value[0] ?? null;
    selectedOffer.value = preferred?.component ?? null;
  } catch (cause) {
    offerError.value = String(cause);
  }
}

async function installJava() {
  if (!selectedOffer.value) return;
  installingJava.value = true;
  javaError.value = null;
  javaResult.value = null;
  javaPercent.value = 0;
  javaStage.value = null;
  try {
    const runtime = await api.installJava(selectedOffer.value);
    javaResult.value = runtime.skipped
      ? t("settings.javaAlready", { component: runtime.component, version: runtime.version })
      : t("settings.javaInstalled", { component: runtime.component, version: runtime.version });
    emit("refresh");
  } catch (cause) {
    javaError.value = String(cause);
  } finally {
    installingJava.value = false;
  }
}

onMounted(async () => {
  await loadOffers();
  try {
    unlisteners.push(
      await events.onJavaProgress((event) => {
        javaStage.value = event;
        if (event.stage === "downloading" && event.total) {
          javaPercent.value = Math.min(100, (event.done / event.total) * 100);
        }
        if (event.stage === "manifest") javaPercent.value = 0;
        if (event.stage === "installed") javaPercent.value = 100;
      }),
    );
  } catch (cause) {
    javaError.value = String(cause);
  }
});

onUnmounted(() => {
  unlisteners.forEach((unlisten) => unlisten());
});

async function copyRoot() {
  try {
    await navigator.clipboard.writeText(props.root);
    copied.value = true;
    window.setTimeout(() => (copied.value = false), 1600);
  } catch {
    copied.value = false;
  }
}
</script>

<template>
  <div class="page scroll">
    <section class="card panel">
      <header>
        <span class="chip"><Icon name="info" :size="16" /></span>
        <div>
          <h2>{{ t("settings.language") }}</h2>
          <p>{{ t("settings.languageHint") }}</p>
        </div>
      </header>

      <div class="segmented">
        <button
          v-for="entry in LOCALES"
          :key="entry"
          :class="{ active: locale === entry }"
          @click="setLocale(entry)"
        >
          {{ t(`language.${entry}`) }}
        </button>
      </div>
    </section>

    <section class="card panel">
      <header>
        <span class="chip"><Icon name="folder" :size="16" /></span>
        <div>
          <h2>{{ t("settings.dataDir") }}</h2>
          <p>{{ t("settings.dataDirHint") }}</p>
        </div>
      </header>

      <div class="path-row">
        <span class="mono path">{{ root }}</span>
        <button class="ghost small" @click="copyRoot">
          <Icon :name="copied ? 'check' : 'copy'" :size="14" />{{ copied ? t("settings.copied") : t("settings.copy") }}
        </button>
      </div>
      <p class="hint"><code>MLC_ROOT=/path</code> — {{ t("settings.rootHint") }}</p>
    </section>

    <section class="card panel">
      <header>
        <span class="chip"><Icon name="cpu" :size="16" /></span>
        <div>
          <h2>{{ t("settings.java") }}</h2>
          <p>{{ t("settings.javaHint") }}</p>
        </div>
      </header>

      <div v-if="java.length" class="runtime-list">
        <div v-for="runtime in java" :key="runtime.path" class="runtime">
          <span class="badge ok">Java {{ runtime.major }}</span>
          <span class="mono path">{{ runtime.path }}</span>
          <span class="version mono">{{ runtime.version }}</span>
          <span v-if="runtime.vendor" class="vendor">{{ runtime.vendor }}</span>
        </div>
      </div>
      <p v-else class="warn-note"><Icon name="alert" :size="15" />{{ t("settings.noJava") }}</p>

      <div class="download">
        <div class="download-head">
          <strong>{{ t("settings.javaDownload") }}</strong>
          <small>{{ t("settings.javaDownloadHint") }}</small>
        </div>
        <div class="download-row">
          <select v-model="selectedOffer" :disabled="installingJava || !offers.length">
            <option v-for="offer in offers" :key="offer.component" :value="offer.component">
              {{ offer.component }} · {{ offer.version }}
            </option>
          </select>
          <button class="primary" :disabled="installingJava || !selectedOffer" @click="installJava">
            <Icon name="download" :size="15" />
            {{ installingJava ? t("settings.javaInstalling") : t("settings.javaInstall") }}
          </button>
        </div>
        <p v-if="offerError" class="error">{{ offerError }}</p>
        <div v-if="installingJava" class="progress-block">
          <div class="progress-head">
            <span>
              {{
                javaStage?.stage === "manifest"
                  ? t("settings.javaReading", { component: selectedOfferInfo?.component ?? "" })
                  : t("settings.javaDownloading")
              }}
            </span>
            <span class="mono">{{ Math.round(javaPercent) }}%</span>
          </div>
          <div class="bar"><div class="fill" :style="{ width: `${javaPercent}%` }" /></div>
          <div class="progress-foot mono">
            <span>{{ javaStage && "path" in javaStage ? javaStage.path : "" }}</span>
            <span v-if="javaStage && 'bytes' in javaStage">{{ formatBytes(javaStage.bytes) }}</span>
          </div>
        </div>
        <p v-if="javaResult" class="ok banner"><Icon name="check" :size="14" />{{ javaResult }}</p>
        <p v-if="javaError" class="error">{{ javaError }}</p>
      </div>
    </section>

    <section class="card panel">
      <header>
        <span class="chip"><Icon name="info" :size="16" /></span>
        <div>
          <h2>{{ t("settings.about") }}</h2>
          <p>{{ t("settings.aboutText") }}</p>
        </div>
      </header>
      <div class="facts">
        <div class="fact"><span>{{ t("settings.instances") }}</span><strong>{{ instances.length }}</strong></div>
        <div class="fact"><span>{{ t("settings.gameFiles") }}</span><strong>Mojang</strong></div>
        <div class="fact"><span>{{ t("settings.platforms") }}</span><strong>Windows · Linux</strong></div>
      </div>
      <p class="hint">{{ t("settings.privacy") }}</p>
    </section>
  </div>
</template>

<style scoped>
.page {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding-bottom: 4px;
}

.panel {
  padding: 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  animation: rise 220ms ease both;
}

header {
  display: flex;
  gap: 13px;
  align-items: flex-start;
}

.chip {
  display: grid;
  place-items: center;
  width: 38px;
  height: 38px;
  flex: none;
  border-radius: 12px;
  color: var(--accent);
  background: rgba(92, 224, 140, 0.1);
  border: 1px solid rgba(92, 224, 140, 0.2);
}

h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 620;
}

header p {
  margin: 3px 0 0;
  font-size: 12px;
  color: var(--muted);
}

.path-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border-radius: 12px;
  background: rgba(6, 9, 13, 0.6);
  border: 1px solid var(--border);
}

.path {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  word-break: break-all;
}

.small {
  font-size: 11.5px;
  padding: 5px 10px;
}

.hint {
  margin: 0;
  font-size: 11.5px;
  color: var(--muted-2);
  line-height: 1.6;
}

code {
  background: rgba(255, 255, 255, 0.05);
  padding: 1px 5px;
  border-radius: 5px;
  font-size: 11px;
}

.runtime-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.runtime {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  border-radius: 12px;
  background: rgba(255, 255, 255, 0.02);
  border: 1px solid var(--border);
}

.runtime .path {
  font-size: 11.5px;
  color: var(--text);
}

.version {
  font-size: 11px;
  color: var(--muted);
}

.vendor {
  font-size: 10.5px;
  color: var(--muted-2);
  margin-left: auto;
}

.download {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border-radius: 12px;
  background: rgba(255, 255, 255, 0.02);
  border: 1px solid var(--border);
}

.download-head {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.download-head strong {
  font-size: 12.5px;
}

.download-head small {
  font-size: 11.5px;
  color: var(--muted);
}

.download-row {
  display: flex;
  gap: 10px;
}

.download-row select {
  flex: 1;
  min-width: 0;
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

.banner {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 12px;
  color: var(--accent);
  background: rgba(92, 224, 140, 0.1);
  border: 1px solid rgba(92, 224, 140, 0.25);
  border-radius: 12px;
  padding: 9px 12px;
}

.warn-note {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 12px;
  color: var(--warning);
  background: rgba(255, 200, 87, 0.08);
  border: 1px solid rgba(255, 200, 87, 0.22);
  border-radius: 12px;
  padding: 10px 12px;
}

.segmented {
  display: flex;
  gap: 6px;
  padding: 4px;
  border-radius: 11px;
  background: rgba(6, 9, 13, 0.6);
  border: 1px solid var(--border);
}

.segmented button {
  flex: 1;
  padding: 7px 10px;
  font-size: 12px;
  border-radius: 8px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--muted);
}

.segmented button.active {
  color: var(--text);
  background: rgba(92, 224, 140, 0.12);
  border-color: rgba(92, 224, 140, 0.35);
}

.facts {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.fact {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 12px;
  border-radius: 12px;
  background: rgba(255, 255, 255, 0.02);
  border: 1px solid var(--border);
}

.fact span {
  font-size: 11px;
  color: var(--muted);
}

.fact strong {
  font-size: 14px;
  font-weight: 600;
}
</style>
