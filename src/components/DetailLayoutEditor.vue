<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Io5Add, Io5ReorderTwo, Io5Trash } from "vue-icons-plus/io5";
import { useBackend } from "../api";
import type { NamedScript } from "../utils/script-label";
import CustomSelect from "./CustomSelect.vue";
import { t } from "../i18n";
import { reportError } from "../stores/app";
import { resourceKinds, useBackendChanges } from "../utils/api-changes";
import { scriptLabel, scriptLabelFor } from "../utils/script-label";
import { useDetailDrag } from "../utils/detail-drag";
import {
  builtinDetailKinds,
  detailLanguages,
  detailLayoutId,
  resizeDetailPair,
  type DetailColumn,
  type DetailGroup,
  type DetailTab,
} from "../utils/detail-layout";

const props = defineProps<{ tab: DetailTab }>();
const backend = useBackend();
const { isDragSource, startDrag, suppressClick, resetClick, cancelDrag } = useDetailDrag();
const scripts = ref<NamedScript[]>([]);
let metadataGeneration = 0;
const hasScripts =
  typeof backend.listColumnScripts === "function" && typeof backend.getLogViews === "function";
const kindLabels = computed(() => ({
  "request-meta": t("Query 参数和请求头"),
  "request-body": t("请求体"),
  "response-headers": t("响应头"),
  "response-body": t("响应体"),
  interceptors: t("拦截器"),
  script: t("自定义列（Monaco）"),
  groups: t("自定义列分组（Table）"),
}));
/** 列条上的短名；内置列在列条里不需要完整描述。 */
const shortKindLabels = computed(() => ({
  "request-meta": t("Query + 请求头"),
  "request-body": t("请求体"),
  "response-headers": t("响应头"),
  "response-body": t("响应体"),
  interceptors: t("拦截器"),
}));
const kindHints = computed(() => ({
  "request-meta": t("内置渲染：Query 参数与请求头表格"),
  "request-body": t("内置渲染：请求体正文（只读）"),
  "response-headers": t("内置渲染：响应头表格"),
  "response-body": t("内置渲染：响应体正文（只读）"),
  interceptors: t("内置渲染：拦截器执行记录"),
}));
const kindOptions = computed(() =>
  [...builtinDetailKinds, ...(hasScripts ? (["script", "groups"] as const) : [])].map((value) => ({
    value,
    label: kindLabels.value[value],
  })),
);
const languageOptions = computed(() =>
  detailLanguages.map((value) => ({ value, label: value === "plaintext" ? t("纯文本") : value })),
);

function columnSummary(column: DetailColumn): string {
  if (column.kind === "script") return scriptLabelFor(scripts.value, column.scriptName);
  if (column.kind === "groups")
    return column.groups.map((group) => group.name).join(" · ") || kindLabels.value.groups;
  return shortKindLabels.value[column.kind];
}

function scriptOptions(current: string) {
  const options = scripts.value.map((script) => ({
    value: script.name,
    label: scriptLabel(script),
    description: script.name,
  }));
  if (current && !scripts.value.some((script) => script.name === current)) {
    options.unshift({
      value: current,
      label: t("脚本不存在：{name}", { name: current }),
      description: current,
    });
  }
  return options;
}
async function loadScripts(): Promise<void> {
  if (!hasScripts) return;
  const generation = ++metadataGeneration;
  try {
    const next = await backend.listColumnScripts();
    if (generation === metadataGeneration)
      scripts.value = next.map(({ name, display_name }) => ({ name, display_name }));
  } catch (error) {
    if (generation === metadataGeneration) reportError(error, t("加载列脚本失败"));
  }
}
useBackendChanges(backend, (change) => {
  if (resourceKinds(change).some((kind) => kind === "all" || kind === "column_scripts"))
    void loadScripts();
});

const splitting = ref(false);
let cancelSplit: (() => void) | undefined;
function startResize(event: PointerEvent, index: number): void {
  if (event.button !== 0) return;
  cancelSplit?.();
  const columns = props.tab.columns;
  const left = columns?.[index];
  const right = columns?.[index + 1];
  const handle = event.currentTarget as HTMLElement;
  const boundary = handle.parentElement;
  const pairWidth =
    (boundary?.previousElementSibling?.getBoundingClientRect().width ?? 0) +
    (boundary?.nextElementSibling?.getBoundingClientRect().width ?? 0);
  if (!columns || !left || !right || pairWidth <= 0) return;
  event.preventDefault();
  const startX = event.clientX;
  const weights = [left.weight, right.weight] as const;
  splitting.value = true;
  handle.setPointerCapture(event.pointerId);
  const onMove = (next: PointerEvent) => {
    if (next.pointerId !== event.pointerId) return;
    [left.weight, right.weight] = resizeDetailPair(
      weights[0],
      weights[1],
      next.clientX - startX,
      pairWidth,
    );
  };
  const finish = (commit = false) => {
    if (!commit) [left.weight, right.weight] = weights;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
    splitting.value = false;
    cancelSplit = undefined;
  };
  const onUp = (next: PointerEvent) => {
    if (next.pointerId === event.pointerId) finish(true);
  };
  const onCancel = (next: PointerEvent) => {
    if (next.pointerId === event.pointerId) finish();
  };
  cancelSplit = () => finish();
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
}
watch(
  () => props.tab.id,
  () => {
    cancelSplit?.();
    cancelDrag();
  },
);

function addColumn(index: number): void {
  cancelSplit?.();
  props.tab.columns.splice(index, 0, { id: detailLayoutId(), kind: "request-meta", weight: 1 });
}
function removeColumn(index: number): void {
  cancelSplit?.();
  props.tab.columns.splice(index, 1);
}
function newGroup(): DetailGroup {
  return { id: detailLayoutId(), name: t("新分组"), scripts: [scripts.value[0]?.name ?? ""] };
}
function setKind(index: number, kind: string): void {
  const tab = props.tab;
  const previous = tab?.columns[index];
  if (!tab || !previous) return;
  const base = { id: previous.id, weight: previous.weight };
  tab.columns[index] =
    kind === "script"
      ? { ...base, kind, scriptName: scripts.value[0]?.name ?? "", language: "plaintext" }
      : kind === "groups"
        ? { ...base, kind, groups: [newGroup()] }
        : ({ ...base, kind: kind as DetailColumn["kind"] } as DetailColumn);
}

onMounted(() => void loadScripts());
onBeforeUnmount(() => {
  ++metadataGeneration;
  cancelSplit?.();
});
</script>

<template>
  <div
    class="dl-columns"
    :class="{ splitting }"
    data-drag-scope
    data-drag-axis="x"
    @pointerdown.capture="resetClick"
    @click.capture="suppressClick"
  >
    <button class="dl-insert" :title="t('添加列')" :aria-label="t('添加列')" @click="addColumn(0)">
      <Io5Add :size="14" />
    </button>
    <template v-for="(column, index) in tab.columns" :key="column.id">
      <div
        class="dl-column"
        :class="{ 'detail-drag-source': isDragSource(tab.columns, index) }"
        :style="{ flexGrow: column.weight }"
        :data-drag-index="index"
      >
        <div class="dl-seg" data-drag-preview>
          <button
            class="dl-seg-drag"
            :title="t('拖动排序')"
            @pointerdown="startDrag($event, tab.columns, index, 5)"
          >
            <Io5ReorderTwo :size="13" /><span class="dl-seg-name">{{ columnSummary(column) }}</span>
          </button>
          <button
            class="btn icon danger"
            :title="t('删除列')"
            :aria-label="t('删除列')"
            @pointerdown.stop
            @click="removeColumn(index)"
          >
            <Io5Trash :size="14" />
          </button>
        </div>
        <div class="dl-panel">
          <div class="dl-panel-head">
            <CustomSelect
              class="kind-select"
              :model-value="column.kind"
              :options="kindOptions"
              :display-value="kindLabels[column.kind]"
              :aria-label="t('内容类型')"
              @update:model-value="setKind(index, $event)"
            />
            <span class="dl-spacer" />
          </div>

          <div v-if="column.kind === 'script'" class="dl-panel-body row">
            <label class="dl-field">
              <span class="dl-field-label">{{ t("列脚本") }}</span>
              <CustomSelect
                v-model="column.scriptName"
                :options="scriptOptions(column.scriptName)"
                :aria-label="t('列脚本')"
              />
            </label>
            <label class="dl-field language">
              <span class="dl-field-label">{{ t("高亮语言") }}</span>
              <CustomSelect
                v-model="column.language"
                :options="languageOptions"
                :aria-label="t('高亮语言')"
              />
            </label>
          </div>

          <div v-else-if="column.kind === 'groups'" class="dl-panel-body">
            <div class="dl-groups" data-drag-scope>
              <div
                v-for="(group, gi) in column.groups"
                :key="group.id"
                class="dl-group"
                :class="{ 'detail-drag-source': isDragSource(column.groups, gi) }"
                :data-drag-index="gi"
              >
                <div class="dl-line" data-drag-preview>
                  <span
                    class="drag-handle"
                    :title="t('拖动排序')"
                    @pointerdown="startDrag($event, column.groups, gi)"
                  >
                    <Io5ReorderTwo :size="13" />
                  </span>
                  <input
                    v-model="group.name"
                    class="input dl-group-name"
                    :placeholder="t('分组名称')"
                    :aria-label="t('分组名称')"
                  />
                  <button
                    class="btn icon danger"
                    :title="t('删除分组')"
                    @click="column.groups.splice(gi, 1)"
                  >
                    <Io5Trash :size="13" />
                  </button>
                </div>
                <div class="dl-group-body" data-drag-scope>
                  <div
                    v-for="(name, si) in group.scripts"
                    :key="si"
                    class="dl-line dl-script"
                    data-drag-preview
                    :class="{ 'detail-drag-source': isDragSource(group.scripts, si) }"
                    :data-drag-index="si"
                  >
                    <span
                      class="drag-handle"
                      :title="t('拖动排序')"
                      @pointerdown="startDrag($event, group.scripts, si)"
                    >
                      <Io5ReorderTwo :size="13" />
                    </span>
                    <CustomSelect
                      class="script-select"
                      :model-value="name"
                      :options="scriptOptions(name)"
                      :aria-label="t('列脚本')"
                      @update:model-value="group.scripts[si] = $event"
                    />
                    <button
                      class="btn icon danger"
                      :title="t('移除脚本')"
                      @click="group.scripts.splice(si, 1)"
                    >
                      <Io5Trash :size="13" />
                    </button>
                  </div>
                  <button class="dl-link" @click="group.scripts.push(scripts[0]?.name ?? '')">
                    <Io5Add :size="12" />{{ t("添加脚本") }}
                  </button>
                </div>
              </div>
            </div>
            <button class="dl-link" @click="column.groups.push(newGroup())">
              <Io5Add :size="12" />{{ t("添加分组") }}
            </button>
          </div>

          <div v-else class="dl-panel-body">
            <span class="dl-note">{{ kindHints[column.kind] }}</span>
          </div>
        </div>
      </div>
      <div class="dl-boundary">
        <button
          class="dl-insert"
          :title="t('添加列')"
          :aria-label="t('添加列')"
          @click="addColumn(index + 1)"
        >
          <Io5Add :size="14" />
        </button>
        <div
          v-if="index < tab.columns.length - 1"
          class="dl-divider"
          role="separator"
          aria-orientation="vertical"
          :title="t('拖动调整列宽')"
          @pointerdown="startResize($event, index)"
        />
      </div>
    </template>
    <div v-if="!tab.columns.length" class="empty-hint">{{ t("此 Tab 暂无列") }}</div>
  </div>
</template>

<style scoped>
.dl-columns {
  flex: 1;
  min-height: 0;
  display: flex;
  padding: 8px 4px;
  overflow-x: auto;
  overflow-y: hidden;
}
.dl-column {
  flex: 1 0 0;
  min-width: 260px;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.dl-seg {
  flex: none;
  height: 30px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-bottom: 0;
  border-radius: var(--radius-md) var(--radius-md) 0 0;
  background: var(--bg-app);
  color: var(--text);
  font: inherit;
  font-size: 12px;
}
.dl-seg-drag {
  flex: 1;
  min-width: 0;
  align-self: stretch;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: grab;
  touch-action: none;
}
.dl-seg-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.dl-column.detail-drag-source > .dl-seg {
  background: var(--bg-selected);
  color: var(--accent);
}
.dl-seg:hover {
  background: var(--bg-hover);
}
.dl-panel {
  flex: 1;
  min-height: 0;
  border: 1px solid var(--border);
  background: var(--bg-panel);
  overflow-y: auto;
}
.dl-boundary {
  flex: none;
  width: 24px;
  display: flex;
  flex-direction: column;
  align-items: center;
}
.dl-insert {
  flex: none;
  width: 24px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}
.dl-insert:hover {
  color: var(--accent);
  background: var(--bg-hover);
}
.dl-divider {
  flex: 1;
  width: 7px;
  cursor: col-resize;
  touch-action: none;
  border-inline: 3px solid transparent;
  background: var(--border);
  background-clip: padding-box;
}
.dl-divider:hover,
.splitting .dl-divider {
  background-color: var(--accent);
}
.dl-spacer {
  flex: 1;
}
.drag-handle {
  flex: none;
  display: inline-flex;
  cursor: grab;
  color: var(--text-faint);
  touch-action: none;
}
.dl-panel-head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  height: 32px;
  padding: 2px 6px;
  border-bottom: 1px solid var(--border);
  background: var(--bg-app);
}
.kind-select {
  flex: 1;
  min-width: 0;
}
.kind-select :deep(.select-trigger) {
  min-height: 26px;
  padding: 2px 8px;
}
.dl-panel-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
}

.dl-field {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.dl-field-label {
  font-size: 11px;
  color: var(--text-faint);
}
.dl-note {
  font-size: 11px;
  color: var(--text-faint);
}
.dl-groups {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.dl-group {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--bg-app);
}
.dl-group-body {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.dl-line {
  display: flex;
  align-items: center;
  gap: 6px;
}
.dl-script {
  padding-left: 18px;
}
.dl-group-name {
  flex: 1;
  min-width: 0;
}
.script-select {
  flex: 1;
  min-width: 0;
}
.dl-link {
  align-self: flex-start;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border: 0;
  padding: 0;
  background: transparent;
  color: var(--accent);
  font: inherit;
  font-size: 12px;
  cursor: pointer;
}
.dl-group-body .dl-link {
  margin-left: 24px;
}
</style>
