<script setup lang="ts">
import type { InstanceView } from "../api";

defineProps<{
  instances: InstanceView[];
  running: string | null;
  busy: string | null;
}>();

defineEmits<{
  launch: [name: string];
  stop: [];
  log: [name: string];
  edit: [name: string];
  remove: [name: string];
  new: [];
  refresh: [];
}>();
</script>

<template>
  <div class="page scroll">
    <div v-if="!instances.length" class="empty">
      <h2>No instances yet</h2>
      <p>Install a version from the official Mojang servers, then launch it from here.</p>
      <button class="primary" @click="$emit('new')">Install a version</button>
    </div>

    <div v-else class="grid">
      <article v-for="instance in instances" :key="instance.name" class="card">
        <header>
          <div>
            <h3>{{ instance.name }}</h3>
            <p class="mono">{{ instance.version_id }}</p>
          </div>
          <span v-if="running === instance.name" class="badge ok">running</span>
          <span v-else-if="!instance.installed" class="badge warn">files missing</span>
        </header>

        <dl>
          <div><dt>Player</dt><dd>{{ instance.username }}</dd></div>
          <div><dt>Memory</dt><dd>{{ instance.max_memory_mb }} MB</dd></div>
          <div><dt>Source</dt><dd>{{ instance.imported ? "imported .minecraft" : "launcher root" }}</dd></div>
        </dl>

        <div class="actions">
          <button
            v-if="running !== instance.name"
            class="primary"
            :disabled="busy === instance.name"
            @click="$emit('launch', instance.name)"
          >
            {{ busy === instance.name ? "Starting…" : "Play" }}
          </button>
          <button v-else class="danger" @click="$emit('stop')">Stop</button>
          <button class="ghost" @click="$emit('log', instance.name)">Log</button>
          <button class="ghost" @click="$emit('edit', instance.name)">Edit</button>
          <button class="ghost danger" :disabled="running === instance.name" @click="$emit('remove', instance.name)">
            Delete
          </button>
        </div>
      </article>
    </div>
  </div>
</template>

<style scoped>
.page {
  flex: 1;
  min-height: 0;
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
  gap: 14px;
}

.card {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.card header {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  align-items: flex-start;
}

h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  word-break: break-all;
}

.card header p {
  margin: 3px 0 0;
  font-size: 11px;
  color: var(--muted);
}

dl {
  margin: 0;
  display: grid;
  gap: 6px;
  font-size: 12px;
}

dl div {
  display: flex;
  justify-content: space-between;
  gap: 12px;
}

dt {
  color: var(--muted);
}

dd {
  margin: 0;
  text-align: right;
  word-break: break-all;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: auto;
}

.actions button {
  font-size: 12px;
  padding: 6px 11px;
}

.empty {
  border: 1px dashed var(--border);
  border-radius: var(--radius);
  padding: 48px 24px;
  text-align: center;
  color: var(--muted);
}

.empty h2 {
  color: var(--text);
  font-size: 17px;
  margin: 0 0 8px;
}

.empty p {
  margin: 0 0 18px;
  font-size: 13px;
}
</style>
