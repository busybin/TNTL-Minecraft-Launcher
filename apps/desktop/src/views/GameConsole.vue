<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { api, formatDuration, type GameExit } from "../api";
import Icon from "../components/Icon.vue";
import { t } from "../i18n";

const props = defineProps<{
  title: string;
  /** Instance the log belongs to, used for saving it to disk. */
  instance?: string | null;
  lines: string[];
  exit: GameExit | null;
  loading: boolean;
  running: boolean;
}>();

defineEmits<{ close: []; stop: [] }>();

const body = ref<HTMLElement | null>(null);
const follow = ref(true);

watch(
  () => props.lines.length,
  async () => {
    if (!follow.value) return;
    await nextTick();
    body.value?.scrollTo({ top: body.value.scrollHeight });
  },
);

function onScroll() {
  const element = body.value;
  if (!element) return;
  follow.value = element.scrollHeight - element.scrollTop - element.clientHeight < 40;
}

const status = ref<string | null>(null);

function flash(message: string) {
  status.value = message;
  window.setTimeout(() => {
    if (status.value === message) status.value = null;
  }, 2600);
}

async function copyLog() {
  try {
    await navigator.clipboard.writeText(props.lines.join("\n"));
    flash(t("console.copied"));
  } catch (cause) {
    flash(String(cause));
  }
}

async function saveLog() {
  if (!props.instance) return;
  const target = await api.pickSaveFile(t("console.export"), `${props.instance}.log`, ["log"]);
  if (!target) return;
  try {
    await api.exportLog(props.instance, target);
    flash(t("console.exported", { file: target.split(/[\\/]/).pop() ?? target }));
  } catch (cause) {
    flash(String(cause));
  }
}

function lineClass(line: string): string {
  if (/fatal|exception|error|caused by|\bat .*\.java:\d+/i.test(line)) return "err";
  if (/warn/i.test(line)) return "warn";
  if (/Sound engine started|Setting user|LWJGL/i.test(line)) return "ok";
  return "";
}
</script>

<template>
  <div class="overlay" @click.self="$emit('close')">
    <section class="console">
      <header>
        <div class="head-left">
          <span class="terminal-badge"><Icon name="terminal" :size="16" /></span>
          <div>
            <strong>{{ title }}</strong>
            <span v-if="running" class="badge ok"><i class="live" />{{ t("instances.running") }}</span>
          </div>
        </div>
        <div class="buttons">
          <span v-if="status" class="saved">{{ status }}</span>
          <button class="ghost small" :disabled="loading || !lines.length" @click="copyLog">
            <Icon name="copy" :size="13" />{{ t("console.copy") }}
          </button>
          <button class="ghost small" :disabled="!instance" @click="saveLog">
            <Icon name="download" :size="13" />{{ t("console.export") }}
          </button>
          <button v-if="running" class="danger" @click="$emit('stop')">
            <Icon name="stop" :size="13" />{{ t("console.stopGame") }}
          </button>
          <button class="icon" :title="t('action.close')" @click="$emit('close')"><Icon name="close" /></button>
        </div>
      </header>

      <div ref="body" class="body mono scroll" @scroll="onScroll">
        <p v-if="loading" class="note">{{ t("console.loading") }}</p>
        <template v-else>
          <p v-for="(line, index) in lines" :key="index" class="line" :class="lineClass(line)">
            {{ line || " " }}
          </p>
        </template>
      </div>

      <footer>
        <span v-if="follow" class="follow"><i />{{ t("console.following") }}</span>
        <span v-else class="follow paused">{{ t("console.paused") }}</span>

        <template v-if="exit">
          <span v-if="exit.crash" class="badge danger">{{ exit.crash.kind }}</span>
          <span v-else class="badge ok">{{ t("console.exit", { code: exit.exit_code ?? "?" }) }}</span>
          <span class="duration mono">{{ formatDuration(exit.duration_ms) }}</span>
        </template>

        <div v-if="exit?.crash" class="crash">
          <p>{{ exit.crash.summary }}</p>
          <p v-for="hint in exit.crash.hints" :key="hint">• {{ hint }}</p>
        </div>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.saved {
  font-size: 11px;
  color: var(--accent);
}

.small {
  font-size: 11px;
  padding: 5px 9px;
}

.overlay {
  position: fixed;
  inset: 0;
  background: var(--overlay);
  backdrop-filter: blur(6px);
  display: grid;
  place-items: center;
  padding: 36px;
  z-index: 20;
}

.console {
  width: min(980px, 100%);
  height: min(640px, 100%);
  background: var(--console-bg);
  border: 1px solid var(--border-strong);
  border-radius: 18px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: 0 30px 80px rgba(0, 0, 0, 0.6);
  animation: rise 180ms ease both;
}

header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 14px 18px;
  gap: 12px;
  border-bottom: 1px solid var(--border);
  background: var(--surface-1);
}

.head-left {
  display: flex;
  align-items: center;
  gap: 11px;
  min-width: 0;
}

.terminal-badge {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  color: var(--accent);
  background: rgba(92, 224, 140, 0.1);
  border: 1px solid rgba(92, 224, 140, 0.2);
}

header strong {
  display: block;
  font-size: 13.5px;
  margin-bottom: 3px;
  word-break: break-all;
}

.live {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: currentColor;
  animation: pulse 1.8s ease-in-out infinite;
}

.buttons {
  display: flex;
  gap: 8px;
  align-items: center;
}

.buttons .danger {
  font-size: 12px;
  padding: 7px 12px;
}

.body {
  flex: 1;
  min-height: 0;
  padding: 14px 18px;
  font-size: 11.5px;
  line-height: 1.62;
  background: #080b0f;
}

.line {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-all;
  color: var(--log-text);
}

.line.err {
  color: var(--log-err);
}

.line.warn {
  color: var(--log-warn);
}

.line.ok {
  color: var(--log-ok);
}

.note {
  color: var(--muted);
}

footer {
  border-top: 1px solid var(--border);
  padding: 11px 18px;
  display: flex;
  gap: 10px;
  align-items: center;
  flex-wrap: wrap;
  background: var(--surface-1);
}

.follow {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  color: var(--accent);
}

.follow i {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: currentColor;
}

.follow.paused {
  color: var(--muted-2);
}

.duration {
  font-size: 11px;
  color: var(--muted);
}

.crash {
  width: 100%;
  color: #ffb4b1;
  font-size: 12px;
  line-height: 1.55;
}

.crash p {
  margin: 3px 0;
}
</style>
