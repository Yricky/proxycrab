<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import LogDetailWindow from "../windows/LogDetailWindow.vue";
import { openLogDetail } from "../windows/launcher";
import { clamp } from "../utils/log-canvas";
import { t } from "../i18n";
import { Io5Close, Io5OpenOutline } from "vue-icons-plus/io5";

const props = defineProps<{ sessionId: number | null; logId: number | null; editable?: boolean }>();
const emit = defineEmits<{ close: [] }>();

const MIN_PANEL_HEIGHT = 160;
const MIN_TABLE_HEIGHT = 120;
const wrap = ref<HTMLElement | null>(null);
/** 0 表示尚未初始化，首次打开时按容器高度 40% 计算；关闭再打开保留用户调整后的高度。 */
const height = ref(0);
const dragging = ref(false);
let resizeObserver: ResizeObserver | null = null;

/** 父元素即宿主的纵向 flex 容器。 */
function containerHeight(): number {
  return wrap.value?.parentElement?.clientHeight ?? 0;
}

function maxPanelHeight(): number {
  return Math.max(MIN_PANEL_HEIGHT, containerHeight() - MIN_TABLE_HEIGHT);
}

function ensureHeight(): void {
  if (props.logId !== null && height.value <= 0) {
    height.value = Math.round(containerHeight() * 0.4);
  }
}

watch(() => props.logId, ensureHeight);

function openInWindow(): void {
  if (props.sessionId === null || props.logId === null) return;
  openLogDetail(props.sessionId, props.logId);
  emit("close");
}

function startDrag(event: PointerEvent): void {
  event.preventDefault();
  dragging.value = true;
  const startY = event.clientY;
  const startHeight = height.value;
  const onMove = (e: PointerEvent) => {
    height.value = clamp(startHeight + (startY - e.clientY), MIN_PANEL_HEIGHT, maxPanelHeight());
  };
  const onUp = () => {
    dragging.value = false;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

onMounted(() => {
  const parent = wrap.value?.parentElement;
  if (parent) {
    resizeObserver = new ResizeObserver(() => {
      ensureHeight();
      if (height.value > maxPanelHeight()) height.value = maxPanelHeight();
    });
    resizeObserver.observe(parent);
  }
  ensureHeight();
});

onBeforeUnmount(() => resizeObserver?.disconnect());
</script>

<template>
  <div v-show="logId !== null" ref="wrap" class="ldp" :style="{ height: `${height}px` }">
    <template v-if="logId !== null && sessionId !== null">
      <div
        class="ldp-splitter"
        :class="{ dragging }"
        :title="t('拖动调整详情面板高度')"
        @pointerdown="startDrag"
      />
      <header class="ldp-bar">
        <span class="ldp-title mono">#{{ logId }}</span>
        <span class="ldp-label">{{ t("详情") }}</span>
        <span class="ldp-spacer" />
        <button class="btn icon" :title="t('在窗口中打开')" @click="openInWindow">
          <Io5OpenOutline :size="14" />
        </button>
        <button class="btn icon" :title="t('关闭')" @click="emit('close')">
          <Io5Close :size="14" />
        </button>
      </header>
      <LogDetailWindow
        :key="`${sessionId}-${logId}`"
        :session-id="sessionId"
        :log-id="logId"
        :editable="editable"
        class="ldp-body"
      />
    </template>
  </div>
</template>

<style scoped>
.ldp {
  flex: none;
  min-height: 0;
  position: relative;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--border);
  background: var(--bg-panel);
}
.ldp-splitter {
  position: absolute;
  top: -3px;
  left: 0;
  right: 0;
  height: 5px;
  z-index: 10;
  cursor: row-resize;
  touch-action: none;
}
.ldp-splitter::after {
  content: "";
  position: absolute;
  top: 2px;
  left: 0;
  width: 100%;
  height: 2px;
  background: transparent;
  transition: background 0.12s;
}
.ldp-splitter:hover::after,
.ldp-splitter.dragging::after {
  background: var(--accent);
}
.ldp-bar {
  flex: none;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  height: 30px;
  padding: 0 var(--space-2);
  border-bottom: 1px solid var(--border);
}
.ldp-title {
  font-weight: 600;
}
.ldp-label {
  color: var(--text-secondary);
  font-size: 12px;
}
.ldp-spacer {
  flex: 1;
}
.ldp-body {
  flex: 1;
  min-height: 0;
}
</style>
