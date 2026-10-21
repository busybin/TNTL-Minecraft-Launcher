<script setup lang="ts">
import { ref } from "vue";
import type { InstanceView, JavaView } from "../api";
import Icon from "../components/Icon.vue";
import { LOCALES, locale, setLocale, t } from "../i18n";

const props = defineProps<{
  root: string;
  java: JavaView[];
  instances: InstanceView[];
}>();

const copied = ref(false);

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
