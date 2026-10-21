<script setup lang="ts">
import { computed, useId } from "vue";

const props = defineProps<{ seed: string; rounded?: boolean }>();

const uid = useId().replace(/[^a-zA-Z0-9]/g, "");

const hue = computed(() => {
  let hash = 0;
  for (const char of props.seed) hash = (hash * 31 + char.charCodeAt(0)) % 360;
  return (hash * 7 + 118) % 360;
});

const terrain = computed(() => {
  const blocks = [18, 34, 24, 46, 30, 52, 22, 40, 28, 44];
  return blocks.map((height, index) => ({
    x: index * 21 - 4,
    height,
    opacity: 0.22 + ((index * 7) % 5) * 0.06,
  }));
});
</script>

<template>
  <div class="cover" :class="{ rounded }" :style="`--h:${hue}`">
    <svg viewBox="0 0 200 200" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <defs>
        <linearGradient :id="`sky${uid}`" x1="0" y1="0" x2="0.4" y2="1">
          <stop offset="0" stop-color="hsl(var(--h) 46% 26%)" />
          <stop offset="0.65" stop-color="hsl(calc(var(--h) + 26) 48% 13%)" />
          <stop offset="1" stop-color="hsl(calc(var(--h) + 40) 42% 8%)" />
        </linearGradient>
        <radialGradient :id="`glow${uid}`" cx="0.72" cy="0.2" r="0.72">
          <stop offset="0" stop-color="hsl(calc(var(--h) + 40) 80% 62%)" stop-opacity="0.55" />
          <stop offset="1" stop-color="hsl(calc(var(--h) + 40) 80% 62%)" stop-opacity="0" />
        </radialGradient>
        <linearGradient :id="`top${uid}`" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stop-color="hsl(var(--h) 62% 64%)" />
          <stop offset="1" stop-color="hsl(calc(var(--h) + 18) 56% 50%)" />
        </linearGradient>
        <linearGradient :id="`left${uid}`" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="hsl(var(--h) 48% 42%)" />
          <stop offset="1" stop-color="hsl(var(--h) 46% 30%)" />
        </linearGradient>
        <linearGradient :id="`right${uid}`" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="hsl(calc(var(--h) + 10) 46% 32%)" />
          <stop offset="1" stop-color="hsl(calc(var(--h) + 10) 44% 21%)" />
        </linearGradient>
      </defs>

      <rect width="200" height="200" :fill="`url(#sky${uid})`" />
      <rect width="200" height="200" :fill="`url(#glow${uid})`" />

      <g opacity="0.5">
        <circle cx="152" cy="42" r="15" fill="hsl(calc(var(--h) + 48) 90% 82%)" opacity="0.75" />
        <circle cx="152" cy="42" r="26" fill="hsl(calc(var(--h) + 48) 90% 70%)" opacity="0.12" />
      </g>

      <g opacity="0.55">
        <rect
          v-for="(block, index) in terrain"
          :key="index"
          :x="block.x"
          :y="200 - block.height"
          width="19"
          :height="block.height"
          rx="2"
          fill="hsl(calc(var(--h) + 14) 40% 18%)"
          :opacity="block.opacity"
        />
      </g>

      <g transform="translate(0 6)">
        <polygon points="100,58 150,86 100,114 50,86" :fill="`url(#top${uid})`" />
        <polygon points="50,86 100,114 100,166 50,138" :fill="`url(#left${uid})`" />
        <polygon points="150,86 100,114 100,166 150,138" :fill="`url(#right${uid})`" />
        <polygon points="100,58 150,86 100,114 50,86" fill="none" stroke="rgba(255,255,255,0.22)" stroke-width="1" />
        <polygon points="50,86 100,114 100,166" fill="none" stroke="rgba(255,255,255,0.12)" stroke-width="1" />
        <polygon points="150,86 100,114 100,166" fill="none" stroke="rgba(0,0,0,0.22)" stroke-width="1" />
        <path d="M68 96l16 9v18l-16-9z" fill="rgba(255,255,255,0.06)" />
        <path d="M116 120l16-9v18l-16 9z" fill="rgba(0,0,0,0.1)" />
      </g>

      <g fill="rgba(255,255,255,0.5)">
        <circle cx="42" cy="34" r="1.6" />
        <circle cx="176" cy="88" r="1.3" />
        <circle cx="28" cy="72" r="1.1" />
        <circle cx="164" cy="128" r="1.2" />
      </g>
    </svg>
    <div class="vignette" />
  </div>
</template>

<style scoped>
.cover {
  position: relative;
  overflow: hidden;
  background: var(--bg-soft);
  width: 100%;
  height: 100%;
}

.cover.rounded {
  border-radius: 14px;
}

svg {
  display: block;
  width: 100%;
  height: 100%;
}

.vignette {
  position: absolute;
  inset: 0;
  background:
    radial-gradient(120% 90% at 50% 0%, transparent 40%, rgba(4, 7, 10, 0.55) 100%),
    linear-gradient(180deg, transparent 55%, rgba(4, 7, 10, 0.5));
}
</style>
