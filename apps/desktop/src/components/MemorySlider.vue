<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { api, type MemoryAdvice } from "../api";
import { t } from "../i18n";

/**
 * Min/max memory allocation on one shared track. Bands come from the backend
 * advice: red before the green window, green through the recommended range,
 * yellow up to the OS headroom ceiling, red after it. Two stacked range inputs
 * give the plain HTML slider behaviour on both ends.
 */
const props = defineProps<{ min: number; max: number }>();
const emit = defineEmits<{ update: [min_mb: number, max_mb: number] }>();

const advice = ref<MemoryAdvice | null>(null);
onMounted(async () => {
  try {
    advice.value = await api.memoryAdvice();
  } catch {
    // Falls back to the static bands below.
  }
});

const bands = computed<MemoryAdvice>(
  () =>
    advice.value ?? {
      total_mb: null,
      green_min_mb: 2 * 1024,
      green_max_mb: 6 * 1024,
      warn_max_mb: 16 * 1024,
      limit_mb: 32 * 1024,
    },
);
const limit = computed(() => bands.value.limit_mb);

const totalText = computed(() =>
  advice.value?.total_mb ? t("memory.total", { gb: Math.round(advice.value.total_mb / 1024) }) : t("memory.totalUnknown"),
);

function pct(value: number): number {
  const clamped = Math.min(Math.max(value, 0), limit.value);
  return (clamped / limit.value) * 100;
}

/** Each hand-picked stop maps a band edge onto the shared track. */
const trackStyle = computed(() => {
  const g0 = bands.value.green_min_mb;
  const g1 = Math.max(bands.value.green_max_mb, g0);
  const w = Math.max(bands.value.warn_max_mb, g1);
  return {
    background: `linear-gradient(to right, var(--danger) ${pct(g0)}%, rgba(92,224,140,.75) ${pct(g0)}%, rgba(92,224,140,.75) ${pct(g1)}%, var(--warning) ${pct(g1)}%, var(--warning) ${pct(w)}%, var(--danger) ${pct(w)}%)`,
  };
});

function setMin(value: number): void {
  emit("update", value, Math.max(props.max, value));
}

function setMax(value: number): void {
  emit("update", Math.min(props.min, value), value);
}

/** Red when too small to run, green inside the advice, yellow on the headroom, red past it. */
const zone = computed(() => {
  const b = bands.value;
  if (props.max < b.green_min_mb) return "danger";
  if (props.max > b.warn_max_mb) return "danger";
  if (props.max > b.green_max_mb) return "warn";
  return "ok";
});
</script>

<template>
  <div class="memory" :class="`zone-${zone}`">
    <div class="memory-head">
      <span>{{ t("memory.title") }}</span>
      <small class="mono">{{ totalText }}</small>
    </div>
    <div class="track" :style="trackStyle">
      <input
        class="range min"
        type="range"
        :min="256"
        :max="limit"
        :step="256"
        :value="min"
        :aria-label="t('memory.min')"
        @input="setMin(Number(($event.target as HTMLInputElement).value))"
      />
      <input
        class="range max"
        type="range"
        :min="256"
        :max="limit"
        :step="256"
        :value="max"
        :aria-label="t('memory.max')"
        @input="setMax(Number(($event.target as HTMLInputElement).value))"
      />
    </div>
    <div class="memory-foot">
      <span class="mono">{{ min }} MiB</span>
      <span v-if="zone === 'ok'" class="zone-text ok">{{ t("memory.zoneOk") }}</span>
      <span v-else-if="zone === 'warn'" class="zone-text warn">{{ t("memory.zoneWarn") }}</span>
      <span v-else class="zone-text danger">{{ t("memory.zoneDanger") }}</span>
      <span class="mono">{{ max }} MiB</span>
    </div>
    <p class="memory-hint">{{ t("memory.advice", { min: bands.green_min_mb, max: bands.green_max_mb }) }}</p>
  </div>
</template>

<style scoped>
.memory {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.memory-head {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 8px;
  font-size: 12px;
}

.memory-head small {
  color: var(--muted-2);
}

.track {
  position: relative;
  block-size: 10px;
  border-radius: 999px;
  border: 1px solid var(--border);
}

.range {
  position: absolute;
  inset: 0;
  inline-size: 100%;
  block-size: 100%;
  margin: 0;
  appearance: none;
  background: transparent;
  pointer-events: none;
}

.range::-webkit-slider-thumb {
  appearance: none;
  inline-size: 16px;
  block-size: 16px;
  border-radius: 50%;
  background: currentColor;
  border: 2px solid var(--surface-1);
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.4);
  cursor: grab;
  pointer-events: auto;
}

.min {
  color: var(--text);
}

.max {
  color: var(--accent);
}

.memory-foot {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  font-size: 11px;
}

.zone-text {
  font-size: 11px;
}

.zone-text.ok {
  color: var(--accent);
}

.zone-text.warn {
  color: var(--warning);
}

.zone-text.danger {
  color: #ff8f88;
}

.memory-hint {
  margin: 0;
  font-size: 10.5px;
  color: var(--muted-2);
}
</style>
