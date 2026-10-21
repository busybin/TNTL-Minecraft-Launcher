<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { formatDuration, type GameExit } from "../api";

const props = defineProps<{
  title: string;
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
</script>

<template>
  <div class="overlay" @click.self="$emit('close')">
    <section class="console">
      <header>
        <div>
          <strong>{{ title }}</strong>
          <span v-if="running" class="badge ok">running</span>
        </div>
        <div class="buttons">
          <button v-if="running" class="danger" @click="$emit('stop')">Stop game</button>
          <button class="ghost" @click="$emit('close')">Close</button>
        </div>
      </header>

      <div ref="body" class="body mono scroll" @scroll="onScroll">
        <p v-if="loading" class="note">Loading…</p>
        <template v-else>
          <p v-for="(line, index) in lines" :key="index" class="line">{{ line || " " }}</p>
        </template>
      </div>

      <footer v-if="exit">
        <span v-if="exit.crash" class="badge warn">{{ exit.crash.kind }}</span>
        <span v-else class="badge ok">exit {{ exit.exit_code ?? "?" }}</span>
        <span class="muted">{{ formatDuration(exit.duration_ms) }}</span>
        <div v-if="exit.crash" class="crash">
          <p>{{ exit.crash.summary }}</p>
          <p v-for="hint in exit.crash.hints" :key="hint">• {{ hint }}</p>
        </div>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  background: rgba(5, 7, 10, 0.62);
  display: grid;
  place-items: center;
  padding: 40px;
  z-index: 20;
}

.console {
  width: min(940px, 100%);
  height: min(620px, 100%);
  background: #0c0f13;
  border: 1px solid var(--border);
  border-radius: 12px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: 0 24px 70px rgba(0, 0, 0, 0.5);
}

header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 12px 16px;
  border-bottom: 1px solid var(--border);
  gap: 10px;
}

header strong {
  margin-right: 8px;
}

.buttons {
  display: flex;
  gap: 8px;
}

.buttons button {
  font-size: 12px;
  padding: 6px 11px;
}

.body {
  flex: 1;
  padding: 12px 16px;
  font-size: 11.5px;
  line-height: 1.55;
}

.line {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-all;
  color: #c9d1d9;
}

.note {
  color: var(--muted);
}

footer {
  border-top: 1px solid var(--border);
  padding: 10px 16px;
  display: flex;
  gap: 10px;
  align-items: center;
  flex-wrap: wrap;
}

.muted {
  color: var(--muted);
  font-size: 12px;
}

.crash {
  width: 100%;
  color: #d8b4b0;
  font-size: 12px;
  line-height: 1.5;
}

.crash p {
  margin: 3px 0;
}
</style>
