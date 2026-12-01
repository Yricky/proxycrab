<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from "vue";
import { Io5ChevronForward } from "vue-icons-plus/io5";
import type { MenuItem } from "../stores/dialog";

const props = defineProps<{
  items: MenuItem[];
  hint?: string;
  x: number;
  y: number;
  anchor?: DOMRect;
}>();
const emit = defineEmits<{ select: [item: MenuItem] }>();
const menu = ref<HTMLElement | null>(null);
const position = ref({ x: props.x, y: props.y });
const submenu = ref<{ item: MenuItem; anchor: DOMRect } | null>(null);

function layout(): void {
  const rect = menu.value?.getBoundingClientRect();
  if (!rect) return;
  let x = props.x;
  if (props.anchor && x + rect.width > window.innerWidth - 8) {
    x = props.anchor.left - rect.width + 1;
  }
  position.value = {
    x: Math.max(8, Math.min(x, window.innerWidth - rect.width - 8)),
    y: Math.max(8, Math.min(props.y, window.innerHeight - rect.height - 8)),
  };
}

function showSubmenu(item: MenuItem, event: MouseEvent | KeyboardEvent): void {
  submenu.value =
    item.children?.length && !item.disabled
      ? { item, anchor: (event.currentTarget as HTMLElement).getBoundingClientRect() }
      : null;
}

function run(item: MenuItem, event: MouseEvent): void {
  if (item.disabled) return;
  if (item.children?.length) showSubmenu(item, event);
  else emit("select", item);
}

watch(
  () => [props.x, props.y, props.items, props.hint],
  async () => {
    submenu.value = null;
    await nextTick();
    layout();
  },
);
onMounted(layout);
</script>

<template>
  <div
    ref="menu"
    class="ctx-menu"
    role="menu"
    :style="{ left: position.x + 'px', top: position.y + 'px' }"
  >
    <div v-if="hint" class="ctx-hint" @click.stop>{{ hint }}</div>
    <div
      v-for="(item, i) in items"
      :key="i"
      @mouseenter="showSubmenu(item, $event)"
      @mouseleave="submenu = null"
    >
      <div v-if="item.dividerBefore" class="ctx-divider" />
      <button
        class="ctx-item"
        role="menuitem"
        :class="{ danger: item.danger, 'submenu-open': submenu?.item === item }"
        :disabled="item.disabled"
        :aria-haspopup="item.children?.length ? 'menu' : undefined"
        :aria-expanded="item.children?.length ? submenu?.item === item : undefined"
        @click.stop="run(item, $event)"
        @keydown.right.stop.prevent="showSubmenu(item, $event)"
      >
        <component :is="item.icon" v-if="item.icon" :size="14" class="ctx-icon" />
        <span class="ctx-label" :title="item.title">{{ item.label }}</span>
        <Io5ChevronForward v-if="item.children?.length" :size="12" class="ctx-icon" />
      </button>
      <ContextMenuList
        v-if="submenu?.item === item && item.children?.length"
        :items="item.children"
        :x="submenu.anchor.right - 1"
        :y="submenu.anchor.top"
        :anchor="submenu.anchor"
        @select="emit('select', $event)"
        @keydown.left.stop.prevent="submenu = null"
      />
    </div>
  </div>
</template>

<style scoped>
.ctx-menu {
  position: fixed;
  min-width: 160px;
  padding: 5px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-popup);
  display: flex;
  flex-direction: column;
  max-height: calc(100vh - 16px);
  overflow-y: auto;
}
.ctx-hint {
  flex: none;
  contain: inline-size;
  padding: 4px;
  color: var(--text-secondary);
  font-size: 11px;
  line-height: 14px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ctx-divider {
  height: 1px;
  margin: 5px 4px;
  background: var(--border);
}
.ctx-item {
  display: flex;
  align-items: center;
  width: 100%;
  gap: 8px;
  padding: 6px 10px;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text);
  font: inherit;
  font-size: 12px;
  text-align: left;
  cursor: pointer;
}
.ctx-item:hover:not(:disabled),
.ctx-item.submenu-open {
  background: var(--bg-hover);
}
.ctx-item.danger {
  color: var(--danger);
}
.ctx-item:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.ctx-label {
  flex: 1;
}
.ctx-icon {
  flex: none;
}
</style>
