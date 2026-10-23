<script setup lang="ts">
/**
 * 3D player model built from CSS-transformed planes. Every face is one div
 * showing the matching region of the skin PNG, so no WebGL is involved.
 */
import { onMounted, onUnmounted, ref, watch } from "vue";

const props = defineProps<{
  skin: string | null;
  cape?: string | null;
  model: "wide" | "slim";
}>();

const SCALE = 5;

interface Uv {
  u: number;
  v: number;
  w: number;
  h: number;
}

interface UvSet {
  top: Uv;
  bottom: Uv;
  right: Uv;
  front: Uv;
  left: Uv;
  back: Uv;
}

interface Face {
  key: string;
  uv: Uv;
  width: number;
  height: number;
  x: number;
  y: number;
  z: number;
  rotateX: number;
  rotateY: number;
}

const body = ref<HTMLElement | null>(null);
const dragging = ref(false);

let angle = -26;
let pitch = 8;
let spin = true;
let frame = 0;
let lastX = 0;
let lastY = 0;

function uv(u: number, v: number, w: number, h: number): Uv {
  return { u, v, w, h };
}

/** Faces of one box, skin pixels, centred at (cx, cy, cz). */
function cuboid(
  key: string,
  cx: number,
  cy: number,
  cz: number,
  w: number,
  h: number,
  d: number,
  inflate: number,
  uvs: UvSet,
): Face[] {
  const width = w + inflate;
  const height = h + inflate;
  const depth = d + inflate;
  return [
    { key: `${key}-front`, uv: uvs.front, width, height, x: cx, y: cy, z: cz + depth / 2, rotateX: 0, rotateY: 0 },
    { key: `${key}-back`, uv: uvs.back, width, height, x: cx, y: cy, z: cz - depth / 2, rotateX: 0, rotateY: 180 },
    { key: `${key}-right`, uv: uvs.right, width: depth, height, x: cx + width / 2, y: cy, z: cz, rotateX: 0, rotateY: 90 },
    { key: `${key}-left`, uv: uvs.left, width: depth, height, x: cx - width / 2, y: cy, z: cz, rotateX: 0, rotateY: -90 },
    { key: `${key}-top`, uv: uvs.top, width, height: depth, x: cx, y: cy - height / 2, z: cz, rotateX: 90, rotateY: 0 },
    { key: `${key}-bottom`, uv: uvs.bottom, width, height: depth, x: cx, y: cy + height / 2, z: cz, rotateX: -90, rotateY: 0 },
  ];
}

function baseUvs(
  top: [number, number, number, number],
  bottom: [number, number, number, number],
  right: [number, number, number, number],
  front: [number, number, number, number],
  left: [number, number, number, number],
  back: [number, number, number, number],
): UvSet {
  return {
    top: uv(...top),
    bottom: uv(...bottom),
    right: uv(...right),
    front: uv(...front),
    left: uv(...left),
    back: uv(...back),
  };
}

const faces = ref<Face[]>([]);

function build() {
  const slim = props.model === "slim";
  const armWidth = slim ? 3 : 4;
  const armX = 4 + armWidth / 2;
  const list: Face[] = [];

  // Head at the top, legs at the bottom. The model is centred on y = 0.
  list.push(
    ...cuboid("head", 0, -12, 0, 8, 8, 8, 0,
      baseUvs([8, 0, 8, 8], [16, 0, 8, 8], [0, 8, 8, 8], [8, 8, 8, 8], [16, 8, 8, 8], [24, 8, 8, 8])),
    ...cuboid("body", 0, -2, 0, 8, 12, 4, 0,
      baseUvs([20, 16, 8, 4], [28, 16, 8, 4], [16, 20, 4, 12], [20, 20, 8, 12], [28, 20, 4, 12], [32, 20, 8, 12])),
    ...cuboid("arm-right", armX, -2, 0, armWidth, 12, 4, 0,
      slim
        ? baseUvs([44, 16, 3, 4], [47, 16, 3, 4], [40, 20, 3, 12], [43, 20, 3, 12], [46, 20, 3, 12], [49, 20, 3, 12])
        : baseUvs([44, 16, 4, 4], [48, 16, 4, 4], [40, 20, 4, 12], [44, 20, 4, 12], [48, 20, 4, 12], [52, 20, 4, 12])),
    ...cuboid("arm-left", -armX, -2, 0, armWidth, 12, 4, 0,
      slim
        ? baseUvs([36, 48, 3, 4], [39, 48, 3, 4], [32, 52, 3, 12], [35, 52, 3, 12], [38, 52, 3, 12], [41, 52, 3, 12])
        : baseUvs([36, 48, 4, 4], [40, 48, 4, 4], [32, 52, 4, 12], [36, 52, 4, 12], [40, 52, 4, 12], [44, 52, 4, 12])),
    ...cuboid("leg-right", 2, 10, 0, 4, 12, 4, 0,
      baseUvs([4, 16, 4, 4], [8, 16, 4, 4], [0, 20, 4, 12], [4, 20, 4, 12], [8, 20, 4, 12], [12, 20, 4, 12])),
    ...cuboid("leg-left", -2, 10, 0, 4, 12, 4, 0,
      baseUvs([20, 48, 4, 4], [24, 48, 4, 4], [16, 52, 4, 12], [20, 52, 4, 12], [24, 52, 4, 12], [28, 52, 4, 12])),
  );

  // Overlay layers (hat, jacket, sleeves, pants) sit one pixel further out.
  list.push(
    ...cuboid("hat", 0, -12, 0, 8, 8, 8, 1,
      baseUvs([40, 0, 8, 8], [48, 0, 8, 8], [32, 8, 8, 8], [40, 8, 8, 8], [48, 8, 8, 8], [56, 8, 8, 8])),
    ...cuboid("jacket", 0, -2, 0, 8, 12, 4, 1,
      baseUvs([20, 32, 8, 4], [28, 32, 8, 4], [16, 36, 4, 12], [20, 36, 8, 12], [28, 36, 4, 12], [32, 36, 8, 12])),
    ...cuboid("sleeve-right", armX, -2, 0, armWidth, 12, 4, 1,
      slim
        ? baseUvs([44, 32, 3, 4], [47, 32, 3, 4], [40, 36, 3, 12], [43, 36, 3, 12], [46, 36, 3, 12], [49, 36, 3, 12])
        : baseUvs([44, 32, 4, 4], [48, 32, 4, 4], [40, 36, 4, 12], [44, 36, 4, 12], [48, 36, 4, 12], [52, 36, 4, 12])),
    ...cuboid("sleeve-left", -armX, -2, 0, armWidth, 12, 4, 1,
      slim
        ? baseUvs([52, 48, 3, 4], [55, 48, 3, 4], [48, 52, 3, 12], [51, 52, 3, 12], [54, 52, 3, 12], [57, 52, 3, 12])
        : baseUvs([52, 48, 4, 4], [56, 48, 4, 4], [48, 52, 4, 12], [52, 52, 4, 12], [56, 52, 4, 12], [60, 52, 4, 12])),
    ...cuboid("pant-right", 2, 10, 0, 4, 12, 4, 1,
      baseUvs([4, 32, 4, 4], [8, 32, 4, 4], [0, 36, 4, 12], [4, 36, 4, 12], [8, 36, 4, 12], [12, 36, 4, 12])),
    ...cuboid("pant-left", -2, 10, 0, 4, 12, 4, 1,
      baseUvs([4, 48, 4, 4], [8, 48, 4, 4], [0, 52, 4, 12], [4, 52, 4, 12], [8, 52, 4, 12], [12, 52, 4, 12])),
  );

  faces.value = list;
}

function faceStyle(face: Face) {
  const transform = [
    "translate(-50%, -50%)",
    `translate3d(${face.x * SCALE}px, ${face.y * SCALE}px, ${face.z * SCALE}px)`,
    face.rotateY ? `rotateY(${face.rotateY}deg)` : "",
    face.rotateX ? `rotateX(${face.rotateX}deg)` : "",
  ]
    .filter(Boolean)
    .join(" ");
  return {
    width: `${face.width * SCALE}px`,
    height: `${face.height * SCALE}px`,
    backgroundImage: props.skin ? `url("${props.skin}")` : "none",
    backgroundSize: `${64 * SCALE}px auto`,
    backgroundPosition: `-${face.uv.u * SCALE}px -${face.uv.v * SCALE}px`,
    transform,
  };
}

const capeStyle = () => ({
  width: `${10 * SCALE}px`,
  height: `${16 * SCALE}px`,
  backgroundImage: props.cape ? `url("${props.cape}")` : "none",
  backgroundSize: `${64 * SCALE}px auto`,
  backgroundPosition: `-${1 * SCALE}px -${1 * SCALE}px`,
  transform: `translate(-50%, -50%) translate3d(0, ${-2 * SCALE}px, ${-4 * SCALE}px)`,
});

function render() {
  if (body.value) {
    body.value.style.transform = `rotateX(${pitch}deg) rotateY(${angle}deg)`;
  }
}

function tick() {
  if (spin) {
    angle += 0.3;
    render();
  }
  frame = requestAnimationFrame(tick);
}

function onPointerDown(event: PointerEvent) {
  dragging.value = true;
  spin = false;
  lastX = event.clientX;
  lastY = event.clientY;
  (event.target as HTMLElement).setPointerCapture?.(event.pointerId);
}

function onPointerMove(event: PointerEvent) {
  if (!dragging.value) return;
  angle += (event.clientX - lastX) * 0.6;
  pitch = Math.max(-35, Math.min(35, pitch - (event.clientY - lastY) * 0.4));
  lastX = event.clientX;
  lastY = event.clientY;
  render();
}

function onPointerUp() {
  dragging.value = false;
}

onMounted(() => {
  build();
  render();
  frame = requestAnimationFrame(tick);
});

// Wide and slim arms have different geometry; the texture alone cannot fix it.
watch(
  () => props.model,
  () => {
    build();
    render();
  },
);

onUnmounted(() => cancelAnimationFrame(frame));

defineExpose({ build });
</script>

<template>
  <div
    class="skin-stage"
    :class="{ dragging }"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerUp"
    @pointercancel="onPointerUp"
    @dblclick="spin = true"
  >
    <div ref="body" class="skin-body">
      <div v-for="face in faces" :key="face.key" class="skin-face" :style="faceStyle(face)" />
      <div v-if="cape" class="skin-face skin-cape" :style="capeStyle()" />
    </div>
    <div class="skin-shadow" />
    <p v-if="!skin" class="skin-empty">No skin</p>
  </div>
</template>

<style scoped>
.skin-stage {
  position: relative;
  width: 100%;
  height: 100%;
  min-height: 260px;
  display: grid;
  place-items: center;
  perspective: 900px;
  overflow: hidden;
  cursor: grab;
  touch-action: none;
  user-select: none;
}

.skin-stage.dragging {
  cursor: grabbing;
}

.skin-body {
  position: relative;
  width: 0;
  height: 0;
  transform-style: preserve-3d;
  will-change: transform;
}

.skin-face {
  position: absolute;
  left: 0;
  top: 0;
  background-repeat: no-repeat;
  image-rendering: pixelated;
  backface-visibility: hidden;
}

.skin-cape {
  backface-visibility: visible;
  opacity: 0.98;
}

.skin-shadow {
  position: absolute;
  bottom: 18px;
  width: 150px;
  height: 26px;
  border-radius: 50%;
  background: radial-gradient(ellipse at center, rgba(0, 0, 0, 0.38), rgba(0, 0, 0, 0));
  filter: blur(2px);
}

.skin-empty {
  position: absolute;
  bottom: 14px;
  margin: 0;
  font-size: 11.5px;
  color: var(--muted-2);
}
</style>
