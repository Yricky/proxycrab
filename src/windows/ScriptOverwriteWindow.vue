<script setup lang="ts">
import { onBeforeUnmount } from "vue";
import { Io5Warning } from "vue-icons-plus/io5";
import MonacoDiffEditor from "../components/MonacoDiffEditor.vue";
import { t } from "../i18n";
import { windowsStore } from "../stores/windows";

const props = defineProps<{
  windowId: string;
  scriptName: string;
  existing: string;
  replacement: string;
  resolve: (overwrite: boolean) => void;
}>();

let settled = false;

function decide(overwrite: boolean, closeWindow = true): void {
  if (settled) return;
  settled = true;
  props.resolve(overwrite);
  if (closeWindow) void windowsStore.close(props.windowId);
}

onBeforeUnmount(() => decide(false, false));
</script>

<template>
  <div class="overwrite-root">
    <div class="overwrite-banner">
      <Io5Warning :size="16" />
      <div class="overwrite-copy">
        <div class="overwrite-title">{{ t("自定义列脚本已存在且内容不同") }}</div>
        <div class="overwrite-desc">
          {{ t("脚本「{name}」已存在，继续将覆盖现有脚本并添加该列。", { name: scriptName }) }}
        </div>
      </div>
    </div>
    <div class="overwrite-diff">
      <MonacoDiffEditor
        :original="existing"
        :modified="replacement"
        language="lua"
        :options="{ renderSideBySide: true }"
      />
    </div>
    <footer class="overwrite-actions">
      <span class="overwrite-labels">{{ t("左侧为现有脚本，右侧为将要写入的脚本") }}</span>
      <button class="btn" @click="decide(false)">{{ t("取消") }}</button>
      <button class="btn primary" @click="decide(true)">{{ t("继续覆盖") }}</button>
    </footer>
  </div>
</template>

<style scoped>
.overwrite-root {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--bg-panel);
}

.overwrite-banner {
  flex: none;
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 8px 12px;
  color: var(--warning);
  background: color-mix(in srgb, var(--warning) 10%, var(--bg-panel));
  border-bottom: 1px solid var(--border);
}

.overwrite-copy {
  min-width: 0;
}

.overwrite-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text);
}

.overwrite-desc {
  margin-top: 2px;
  font-size: 11px;
  color: var(--text-secondary);
  overflow-wrap: anywhere;
}

.overwrite-diff {
  flex: 1;
  min-height: 0;
  display: flex;
}

.overwrite-actions {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-top: 1px solid var(--border);
  background: var(--bg-app);
}

.overwrite-labels {
  flex: 1;
  min-width: 0;
  font-size: 11px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
