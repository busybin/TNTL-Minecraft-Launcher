<script setup lang="ts">
import { onMounted, ref } from "vue";
import { api, type InstanceConfig, type JavaView } from "../api";

const props = defineProps<{ name: string }>();
const emit = defineEmits<{ close: []; saved: [] }>();

const config = ref<InstanceConfig | null>(null);
const java = ref<JavaView[]>([]);
const error = ref<string | null>(null);
const saving = ref(false);
const jvmArgs = ref("");
const gameArgs = ref("");

onMounted(async () => {
  try {
    config.value = await api.loadInstance(props.name);
    jvmArgs.value = config.value.jvm_args.join("\n");
    gameArgs.value = config.value.game_args.join("\n");
    const boot = await api.bootstrap();
    java.value = boot.java;
  } catch (cause) {
    error.value = String(cause);
  }
});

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
        <h2>{{ name }}</h2>
        <button class="ghost" @click="$emit('close')">Close</button>
      </header>

      <p v-if="error" class="error">{{ error }}</p>

      <template v-if="config">
        <label>
          <span>Version</span>
          <input v-model="config.version_id" class="mono" spellcheck="false" />
        </label>

        <label>
          <span>Player name</span>
          <input v-model="config.username" spellcheck="false" maxlength="16" />
        </label>

        <label>
          <span>Maximum memory (MB)</span>
          <input v-model.number="config.max_memory_mb" type="number" min="512" step="512" />
        </label>

        <label>
          <span>Java</span>
          <select v-model="config.java">
            <option :value="null">Automatic</option>
            <option v-for="runtime in java" :key="runtime.path" :value="runtime.path">
              Java {{ runtime.major }} — {{ runtime.path }}
            </option>
          </select>
        </label>

        <label>
          <span>Extra JVM arguments (one per line)</span>
          <textarea v-model="jvmArgs" rows="3" spellcheck="false" />
        </label>

        <label>
          <span>Extra game arguments (one per line)</span>
          <textarea v-model="gameArgs" rows="2" spellcheck="false" />
        </label>

        <p v-if="config.game_dir" class="hint mono">{{ config.game_dir }}</p>
      </template>

      <footer>
        <button class="ghost" @click="$emit('close')">Cancel</button>
        <button class="primary" :disabled="saving || !config" @click="save">Save</button>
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
  z-index: 21;
}

.dialog {
  width: min(560px, 100%);
  max-height: 100%;
  overflow-y: auto;
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 18px 20px 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

header {
  display: flex;
  justify-content: space-between;
  align-items: center;
}

h2 {
  margin: 0;
  font-size: 16px;
  word-break: break-all;
}

label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 12px;
  color: var(--muted);
}

textarea {
  font: inherit;
  font-family: "JetBrains Mono", ui-monospace, monospace;
  font-size: 12px;
  color: var(--text);
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px 10px;
  resize: vertical;
  outline: none;
}

textarea:focus {
  border-color: var(--accent);
}

footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 4px;
}

.hint {
  color: var(--muted);
  font-size: 11px;
  margin: 0;
  word-break: break-all;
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
</style>
