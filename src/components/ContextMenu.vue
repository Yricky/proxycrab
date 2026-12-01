<script setup lang="ts">
import { closeContextMenu, contextMenuState, type MenuItem } from "../stores/dialog";
import ContextMenuList from "./ContextMenuList.vue";

function run(item: MenuItem): void {
  if (item.disabled) return;
  closeContextMenu();
  item.action?.();
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="contextMenuState.visible"
      class="ctx-mask"
      @click="closeContextMenu"
      @contextmenu.prevent="closeContextMenu"
      @keydown.esc.stop.prevent="closeContextMenu"
    >
      <ContextMenuList
        :items="contextMenuState.items"
        :hint="contextMenuState.hint"
        :x="contextMenuState.x"
        :y="contextMenuState.y"
        @select="run"
      />
    </div>
  </Teleport>
</template>

<style scoped>
.ctx-mask {
  position: fixed;
  inset: 0;
  z-index: 100002;
}
</style>
