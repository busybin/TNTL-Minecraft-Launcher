<script setup lang="ts">
import { ref } from "vue";
import { api } from "../api";
import Icon from "../components/Icon.vue";

const emit = defineEmits<{ close: []; imported: [name: string] }>();

const path = ref("");
const name = ref("");
const version = ref("");
const busy = ref(false);
const error = ref<string | null>(null);

async function run() {
  const target = path.value.trim();
  if (!target) {
    error.value = "Point this at a .minecraft directory.";
    return;
  }
  busy.value = true;
  error.value = null;
  try {
    const imported = await api.importInstance(
      target,
      name.value.trim() || null,
      version.value.trim() || null,
    );
    emit("imported", imported);
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="overlay" @click.self="$emit('close')">
    <section class="dialog">
      <header>
        <span class="chip"><Icon name="folder" :size="16" /></span>
        <div class="head-text">
          <h2>Import .minecraft</h2>
          <p>Use an existing installation without copying its files</p>
        </div>
        <button class="icon" title="Close" @click="$emit('close')"><Icon name="close" /></button>
      </header>

      <p v-if="error" class="error">{{ error }}</p>

      <div class="body">
        <label>
          <span>.minecraft directory</span>
          <input v-model="path" class="mono" spellcheck="false" placeholder="/home/you/.minecraft" />
        </label>
        <label>
          <span>Instance name <small>defaults to the version id</small></span>
          <input v-model="name" spellcheck="false" placeholder="optional" />
        </label>
        <label>
          <span>Version <small>defaults to the newest one in that directory</small></span>
          <input v-model="version" class="mono" spellcheck="false" placeholder="optional, e.g. 1.20.1" />
        </label>
        <p class="hint">
          <Icon name="info" :size="13" />
          <span>Versions, libraries and assets stay where they are; the instance only points at them.</span>
        </p>
      </div>

      <footer>
        <button class="ghost" @click="$emit('close')">Cancel</button>
        <button class="primary" :disabled="busy" @click="run">
          {{ busy ? "Importing…" : "Import" }}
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
  width: min(520px, 100%);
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

.hint {
  display: flex;
  gap: 8px;
  align-items: flex-start;
  margin: 2px 0 0;
  font-size: 11.5px;
  line-height: 1.5;
  color: var(--muted);
}

footer {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding-top: 4px;
}
</style>
