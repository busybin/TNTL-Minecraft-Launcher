<script setup lang="ts">
/** Square avatar cropped from the skin's head textures. */
import { onMounted, ref, watch } from "vue";

const props = defineProps<{ bytes: ArrayBuffer | null; size?: number }>();

const canvas = ref<HTMLCanvasElement | null>(null);

function draw() {
  const element = canvas.value;
  const context = element?.getContext("2d");
  if (!element || !context) return;
  context.clearRect(0, 0, element.width, element.height);
  const bytes = props.bytes;
  if (!bytes || bytes.byteLength === 0) return;
  const url = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
  const image = new Image();
  image.onload = () => {
    const unit = image.width / 64;
    context.imageSmoothingEnabled = false;
    context.drawImage(image, 8 * unit, 8 * unit, 8 * unit, 8 * unit, 0, 0, element.width, element.height);
    if (image.height >= 16 * unit) {
      context.drawImage(image, 40 * unit, 8 * unit, 8 * unit, 8 * unit, 0, 0, element.width, element.height);
    }
    URL.revokeObjectURL(url);
  };
  image.onerror = () => URL.revokeObjectURL(url);
  image.src = url;
}

watch(() => props.bytes, draw);
onMounted(draw);
</script>

<template>
  <canvas
    ref="canvas"
    class="skin-head"
    :width="size ?? 48"
    :height="size ?? 48"
    :style="{ width: `${size ?? 48}px`, height: `${size ?? 48}px` }"
  />
</template>

<style scoped>
.skin-head {
  border-radius: 10px;
  image-rendering: pixelated;
  background: var(--surface-3);
  border: 1px solid var(--border);
}
</style>
