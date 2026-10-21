<script setup lang="ts">
import type { InstanceView, JavaView } from "../api";

defineProps<{
  root: string;
  java: JavaView[];
  instances: InstanceView[];
}>();
</script>

<template>
  <div class="page scroll">
    <section>
      <h2>Data directory</h2>
      <p class="mono path">{{ root }}</p>
      <p class="hint">
        Holds <code>instances/</code>, <code>versions/</code>, <code>libraries/</code> and <code>assets/</code>.
        Set <code>MLC_ROOT</code> before starting the app to use another directory.
      </p>
    </section>

    <section>
      <h2>Java runtimes</h2>
      <p class="hint">Discovered from <code>JAVA_HOME</code>, <code>PATH</code> and the usual install locations.</p>
      <div v-if="java.length" class="table">
        <div v-for="runtime in java" :key="runtime.path" class="java-row">
          <span class="badge ok">Java {{ runtime.major }}</span>
          <span class="mono path">{{ runtime.path }}</span>
          <span class="version">{{ runtime.version }}</span>
        </div>
      </div>
      <p v-else class="hint warn">No Java runtime found. The game cannot start without one.</p>
    </section>

    <section>
      <h2>About</h2>
      <p class="hint">
        MC Launcher downloads game files directly from Mojang. No mirrors, no region detection. Windows and Linux
        only. GPL-3.0-or-later.
      </p>
      <p class="hint">{{ instances.length }} instance(s) configured.</p>
    </section>
  </div>
</template>

<style scoped>
.page {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 22px;
}

section {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 16px 18px;
}

h2 {
  font-size: 13px;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--muted);
  margin: 0 0 10px;
  font-weight: 600;
}

.path {
  font-size: 12px;
  margin: 0 0 8px;
  word-break: break-all;
}

.hint {
  color: var(--muted);
  font-size: 12px;
  margin: 6px 0 0;
  line-height: 1.6;
}

.hint.warn {
  color: var(--warning);
}

code {
  background: var(--bg);
  padding: 1px 5px;
  border-radius: 4px;
}

.table {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.java-row {
  display: grid;
  grid-template-columns: 80px 1fr auto;
  gap: 10px;
  align-items: center;
}

.version {
  color: var(--muted);
  font-size: 11px;
}
</style>
