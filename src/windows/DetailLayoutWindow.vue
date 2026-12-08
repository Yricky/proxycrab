<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Io5Add, Io5Refresh, Io5ReorderTwo, Io5Save, Io5Trash } from "vue-icons-plus/io5";
import { useBackend } from "../api";
import type { NamedScript } from "../utils/script-label";
import CustomSelect from "../components/CustomSelect.vue";
import { t } from "../i18n";
import { reportError, appStore } from "../stores/app";
import { confirmDialog } from "../stores/dialog";
import { detailLayoutStore } from "../stores/detail-layout";
import { windowsStore } from "../stores/windows";
import { resourceKinds, useBackendChanges } from "../utils/api-changes";
import { scriptLabel, scriptLabelFor } from "../utils/script-label";
import {
  builtinDetailKinds,
  copyDetailTabs,
  defaultDetailTabs,
  detailLanguages,
  detailLayoutId,
  parseDetailTabs,
  reorder,
  resizeDetailPair,
  type DetailColumn,
  type DetailGroup,
} from "../utils/detail-layout";

const WINDOW_ID = "detail-layout";
const backend = useBackend();
const draft = ref(copyDetailTabs(detailLayoutStore.tabs));
const baseline = ref(JSON.stringify(detailLayoutStore.tabs));
const selectedId = ref(draft.value[0]?.id ?? null);
const selected = computed(() => draft.value.find((tab) => tab.id === selectedId.value));
const selectedColumnId = ref<string | null>(selected.value?.columns[0]?.id ?? null);
const selectedColumn = computed(
  () => selected.value?.columns.find((column) => column.id === selectedColumnId.value) ?? null,
);
const selectedColumnIndex = computed(
  () => selected.value?.columns.findIndex((column) => column.id === selectedColumnId.value) ?? -1,
);
// 切换 Tab 时列选择回到第一列；同一 Tab 内增删列由对应操作维护。
watch(selected, (tab) => {
  if (!tab?.columns.some((column) => column.id === selectedColumnId.value))
    selectedColumnId.value = tab?.columns[0]?.id ?? null;
});
const dirty = computed(() => JSON.stringify(draft.value) !== baseline.value);
const externalChanged = computed(() => JSON.stringify(detailLayoutStore.tabs) !== baseline.value);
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

// ---------- 拖拽排序（pointer 实现，同 EditableKvTable） ----------
let stopDrag: (() => void) | undefined;
/**
 * 行用 data-drag-index 标记序号，最近的 data-drag-scope 祖先限定可交换范围。
 * threshold > 0 时先等待位移，避免吞掉 Tab / 列条上的点击。
 */
function startDrag(event: PointerEvent, items: unknown[], index: number, threshold = 0): void {
  if (event.button !== 0) return;
  const scope = (event.currentTarget as HTMLElement).closest<HTMLElement>("[data-drag-scope]");
  if (!scope) return;
  stopDrag?.();
  let from = index;
  let armed = threshold === 0;
  const startX = event.clientX;
  const startY = event.clientY;
  if (armed) event.preventDefault();
  const onMove = (move: PointerEvent) => {
    if (!armed) {
      if (Math.abs(move.clientX - startX) + Math.abs(move.clientY - startY) < threshold) return;
      armed = true;
    }
    // 命中的可能是嵌套在其他行里的子行，向上找到属于当前 scope 的那一行。
    let target = document
      .elementFromPoint(move.clientX, move.clientY)
      ?.closest<HTMLElement>("[data-drag-index]");
    while (target && target.closest("[data-drag-scope]") !== scope)
      target = target.parentElement?.closest<HTMLElement>("[data-drag-index]") ?? null;
    if (!target) return;
    const to = Number(target.dataset.dragIndex);
    if (to === from) return;
    reorder(items, from, to);
    from = to;
  };
  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    stopDrag = undefined;
  };
  stopDrag = onUp;
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

// ---------- 列宽：拖动列条分隔条，相邻两列守恒 ----------
const splitting = ref(false);
let cancelSplit: (() => void) | undefined;
function startResize(event: PointerEvent, index: number): void {
  if (event.button !== 0) return;
  cancelSplit?.();
  const columns = selected.value?.columns;
  const left = columns?.[index];
  const right = columns?.[index + 1];
  const handle = event.currentTarget as HTMLElement;
  const segments = handle.parentElement?.querySelectorAll<HTMLElement>(".dl-seg");
  const pairWidth =
    (segments?.[index]?.getBoundingClientRect().width ?? 0) +
    (segments?.[index + 1]?.getBoundingClientRect().width ?? 0);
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
  const finish = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", finish);
    window.removeEventListener("pointercancel", finish);
    if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
    splitting.value = false;
    cancelSplit = undefined;
  };
  cancelSplit = finish;
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", finish);
  window.addEventListener("pointercancel", finish);
}
watch([selectedId, selectedColumnId], () => cancelSplit?.());

function addTab(): void {
  const tab = { id: detailLayoutId(), name: t("新 Tab"), columns: [] };
  draft.value.push(tab);
  selectedId.value = tab.id;
  selectedColumnId.value = null;
}
function removeTab(id: string): void {
  const index = draft.value.findIndex((tab) => tab.id === id);
  if (index < 0) return;
  draft.value.splice(index, 1);
  if (id === selectedId.value)
    selectedId.value = draft.value[Math.min(index, draft.value.length - 1)]?.id ?? null;
}
function addColumn(): void {
  const column = { id: detailLayoutId(), kind: "request-meta" as const, weight: 1 };
  selected.value?.columns.push(column);
  selectedColumnId.value = column.id;
}
function removeColumn(index: number): void {
  const columns = selected.value?.columns;
  if (!columns || index < 0) return;
  columns.splice(index, 1);
  selectedColumnId.value = columns[Math.min(index, columns.length - 1)]?.id ?? null;
}
function newGroup(): DetailGroup {
  return { id: detailLayoutId(), name: t("新分组"), scripts: [scripts.value[0]?.name ?? ""] };
}
function setKind(index: number, kind: string): void {
  const tab = selected.value;
  const previous = tab?.columns[index];
  if (!tab || !previous) return;
  selectedColumnId.value = previous.id;
  const base = { id: previous.id, weight: previous.weight };
  tab.columns[index] =
    kind === "script"
      ? { ...base, kind, scriptName: scripts.value[0]?.name ?? "", language: "plaintext" }
      : kind === "groups"
        ? { ...base, kind, groups: [newGroup()] }
        : ({ ...base, kind: kind as DetailColumn["kind"] } as DetailColumn);
}
function loadDraft(): void {
  draft.value = copyDetailTabs(detailLayoutStore.tabs);
  baseline.value = JSON.stringify(detailLayoutStore.tabs);
  if (!draft.value.some((tab) => tab.id === selectedId.value))
    selectedId.value = draft.value[0]?.id ?? null;
  const tab = draft.value.find((item) => item.id === selectedId.value);
  if (!tab?.columns.some((column) => column.id === selectedColumnId.value))
    selectedColumnId.value = tab?.columns[0]?.id ?? null;
}
async function reload(): Promise<void> {
  if (await confirmClose()) loadDraft();
}
function restoreDefaults(): void {
  draft.value = defaultDetailTabs();
  selectedId.value = draft.value[0]!.id;
  selectedColumnId.value = draft.value[0]!.columns[0]!.id;
}
async function save(): Promise<void> {
  const parsed = parseDetailTabs(draft.value);
  if (!parsed) {
    reportError(t("请填写 Tab、分组名称和列脚本"));
    return;
  }
  if (
    externalChanged.value &&
    !(await confirmDialog({
      title: t("覆盖布局配置"),
      message: t("布局已在其他窗口修改，是否用当前配置覆盖？"),
      confirmText: t("覆盖"),
    }))
  )
    return;
  try {
    detailLayoutStore.save(parsed);
    loadDraft();
    appStore.toast(t("详情布局已保存"), "success");
  } catch (error) {
    reportError(error, t("保存详情布局失败"));
  }
}
async function confirmClose(): Promise<boolean> {
  return (
    !dirty.value ||
    confirmDialog({
      title: t("放弃未保存更改"),
      message: t("详情布局包含未保存更改，确定放弃吗？"),
      confirmText: t("放弃"),
      danger: true,
    })
  );
}
onMounted(() => {
  void loadScripts();
  windowsStore.registerCloseGuard(WINDOW_ID, confirmClose);
});
onBeforeUnmount(() => {
  ++metadataGeneration;
  stopDrag?.();
  cancelSplit?.();
  windowsStore.unregisterCloseGuard(WINDOW_ID);
});
</script>

<template>
  <div class="dl-root">
    <!-- 工具栏：与脚本管理窗口同规格 -->
    <div class="dl-toolbar">
      <span class="dl-label">{{ t("Tab 名称") }}</span>
      <input
        v-if="selected"
        v-model="selected.name"
        class="input dl-name"
        :aria-label="t('Tab 名称')"
      />
      <button
        v-if="selected"
        class="btn icon danger"
        :title="t('删除 Tab')"
        @click="removeTab(selected.id)"
      >
        <Io5Trash :size="14" />
      </button>
      <span v-if="dirty" class="dl-dirty">{{ t("未保存") }}</span>
      <span class="dl-spacer" />
      <button class="btn" @click="restoreDefaults">
        <Io5Refresh :size="14" />{{ t("恢复默认") }}
      </button>
      <button class="btn primary" :disabled="!dirty" @click="save">
        <Io5Save :size="14" />{{ t("保存") }}
      </button>
    </div>

    <div v-if="externalChanged" class="dl-external">
      <span>{{ t("布局已在其他窗口修改，保存时需确认覆盖") }}</span>
      <button class="btn" @click="reload">{{ t("重新加载") }}</button>
    </div>

    <!-- Tab 条：与详情页 Tab 同一视觉，可拖动排序 -->
    <nav class="dl-tabs" data-drag-scope>
      <button
        v-for="(tab, index) in draft"
        :key="tab.id"
        class="dl-tab"
        :class="{ active: tab.id === selectedId }"
        :data-drag-index="index"
        :title="tab.name"
        @click="selectedId = tab.id"
        @pointerdown="startDrag($event, draft, index, 5)"
      >
        {{ tab.name
        }}<span v-if="tab.columns.length" class="count-badge">{{ tab.columns.length }}</span>
      </button>
      <button class="dl-tab-add" :title="t('添加 Tab')" :aria-label="t('添加 Tab')" @click="addTab">
        <Io5Add :size="14" />
      </button>
    </nav>

    <div class="dl-scroll">
      <template v-if="selected">
        <div class="dl-row-head">
          <span class="section-title">
            {{ t("列") }}<span class="count-badge">{{ selected.columns.length }}</span>
          </span>
          <span class="dl-hint">{{ t("拖动分隔条改宽度，拖动列改顺序") }}</span>
        </div>

        <!-- 列条：分段宽度即详情页真实比例 -->
        <div v-if="selectedColumn" class="dl-strip" :class="{ splitting }">
          <div class="dl-segs" data-drag-scope>
            <template v-for="(column, index) in selected.columns" :key="column.id">
              <button
                class="dl-seg"
                :class="{ active: column.id === selectedColumnId }"
                :style="{ flexGrow: column.weight }"
                :data-drag-index="index"
                :title="columnSummary(column)"
                @click="selectedColumnId = column.id"
                @pointerdown="startDrag($event, selected.columns, index, 5)"
              >
                <Io5ReorderTwo class="dl-grip" :size="12" />
                <span class="dl-seg-name">{{ columnSummary(column) }}</span>
              </button>
              <div
                v-if="index < selected.columns.length - 1"
                class="dl-divider"
                role="separator"
                aria-orientation="vertical"
                :title="t('拖动调整列宽')"
                @pointerdown="startResize($event, index)"
              />
            </template>
          </div>
          <button class="dl-seg-add" :title="t('添加列')" :aria-label="t('添加列')" @click="addColumn">
            <Io5Add :size="14" />
          </button>
        </div>

        <!-- 选中列的编辑面板 -->
        <div v-if="selectedColumn" class="dl-panel">
          <div class="dl-panel-head">
            <CustomSelect
              class="kind-select"
              :model-value="selectedColumn.kind"
              :options="kindOptions"
              :display-value="kindLabels[selectedColumn.kind]"
              :aria-label="t('内容类型')"
              @update:model-value="setKind(selectedColumnIndex, $event)"
            />
            <span class="dl-spacer" />
            <button
              class="btn icon danger"
              :title="t('删除列')"
              @click="removeColumn(selectedColumnIndex)"
            >
              <Io5Trash :size="14" />
            </button>
          </div>

          <div v-if="selectedColumn.kind === 'script'" class="dl-panel-body row">
            <label class="dl-field">
              <span class="dl-field-label">{{ t("列脚本") }}</span>
              <CustomSelect
                v-model="selectedColumn.scriptName"
                :options="scriptOptions(selectedColumn.scriptName)"
                :aria-label="t('列脚本')"
              />
            </label>
            <label class="dl-field language">
              <span class="dl-field-label">{{ t("高亮语言") }}</span>
              <CustomSelect
                v-model="selectedColumn.language"
                :options="languageOptions"
                :aria-label="t('高亮语言')"
              />
            </label>
          </div>

          <div v-else-if="selectedColumn.kind === 'groups'" class="dl-panel-body">
            <div class="dl-groups" data-drag-scope>
              <div
                v-for="(group, gi) in selectedColumn.groups"
                :key="group.id"
                class="dl-group"
                :data-drag-index="gi"
              >
                <div class="dl-line">
                  <span
                    class="drag-handle"
                    :title="t('拖动排序')"
                    @pointerdown="startDrag($event, selectedColumn.groups, gi)"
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
                    @click="selectedColumn.groups.splice(gi, 1)"
                  >
                    <Io5Trash :size="13" />
                  </button>
                </div>
                <div class="dl-group-body" data-drag-scope>
                  <div
                    v-for="(name, si) in group.scripts"
                    :key="si"
                    class="dl-line dl-script"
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
                  <button
                    class="dl-link"
                    @click="group.scripts.push(scripts[0]?.name ?? '')"
                  >
                    <Io5Add :size="12" />{{ t("添加脚本") }}
                  </button>
                </div>
              </div>
            </div>
            <button class="dl-link" @click="selectedColumn.groups.push(newGroup())">
              <Io5Add :size="12" />{{ t("添加分组") }}
            </button>
          </div>

          <div v-else class="dl-panel-body">
            <span class="dl-note">{{ kindHints[selectedColumn.kind] }}</span>
          </div>
        </div>

        <div v-else class="dl-empty">
          <span class="empty-hint">{{ t("此 Tab 暂无列") }}</span>
          <button class="btn primary" @click="addColumn">
            <Io5Add :size="14" />{{ t("添加列") }}
          </button>
        </div>
      </template>

      <div v-else class="dl-empty">
        <span class="empty-hint">{{ t("添加或选择一个 Tab 来配置详情布局") }}</span>
      </div>
    </div>

    <div class="dl-statusbar text-faint">
      {{ t("本客户端所有 Session 共用；不修改服务端配置") }}
    </div>
  </div>
</template>

<style scoped>
.dl-root {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

/* ---------- 工具栏 ---------- */
.dl-toolbar {
  flex: none;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  height: 42px;
  padding: 0 12px;
  border-bottom: 1px solid var(--border);
  background: var(--bg-panel);
}
.dl-label {
  flex: none;
  font-size: 11px;
  color: var(--text-faint);
}
.dl-name {
  width: 200px;
  font-weight: 600;
}
.dl-dirty {
  flex: none;
  font-size: 11px;
  font-weight: 600;
  color: var(--warning);
}
.dl-spacer {
  flex: 1;
}
.dl-external {
  flex: none;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 7px 12px;
  border-bottom: 1px solid var(--warning);
  color: var(--warning);
  font-size: 12px;
}
.dl-external span {
  flex: 1;
}

/* ---------- Tab 条 ---------- */
.dl-tabs {
  flex: none;
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 0 6px;
  border-bottom: 1px solid var(--border);
  background: var(--bg-panel);
  overflow-x: auto;
  scrollbar-width: none;
}
.dl-tabs::-webkit-scrollbar {
  display: none;
}
.dl-tab {
  position: relative;
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 14px;
  border: 0;
  border-radius: 6px 6px 0 0;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 12px;
  cursor: grab;
  touch-action: none;
}
.dl-tab:hover {
  background: var(--bg-hover);
  color: var(--text);
}
.dl-tab.active {
  color: var(--accent);
  font-weight: 600;
}
.dl-tab.active::after {
  content: "";
  position: absolute;
  left: 8px;
  right: 8px;
  bottom: 0;
  height: 2px;
  border-radius: 1px;
  background: var(--accent);
}
.dl-tab .count-badge {
  font-weight: 500;
}
.dl-tab-add {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  margin-left: 4px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}
.dl-tab-add:hover {
  background: var(--bg-hover);
  color: var(--text);
}

/* ---------- 列条 ---------- */
.dl-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px 14px;
}
.dl-row-head {
  flex: none;
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.dl-row-head .section-title {
  margin: 0;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.dl-hint {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-faint);
}
.dl-strip {
  flex: none;
  display: flex;
  align-items: stretch;
  height: 34px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--bg-panel);
  overflow: hidden;
}
.dl-segs {
  flex: 1;
  min-width: 0;
  display: flex;
  overflow-x: auto;
  scrollbar-width: none;
}
.dl-segs::-webkit-scrollbar {
  display: none;
}
.dl-seg {
  flex: 1 1 0;
  min-width: 72px;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 0 10px 0 6px;
  border: 0;
  background: transparent;
  color: var(--text);
  font: inherit;
  font-size: 12px;
  text-align: left;
  cursor: grab;
  touch-action: none;
  overflow: hidden;
}
.dl-seg:hover {
  background: var(--bg-hover);
}
.dl-seg.active {
  background: var(--bg-selected);
  color: var(--accent);
  font-weight: 600;
}
.dl-grip {
  flex: none;
  color: var(--border-strong);
}
.dl-seg:hover .dl-grip {
  color: var(--text-faint);
}
.dl-seg-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.dl-divider {
  flex: none;
  width: 1px;
  position: relative;
  background: var(--border);
  cursor: col-resize;
  touch-action: none;
}
/* 1px 视觉分隔线 + 6px 命中热区 */
.dl-divider::after {
  content: "";
  position: absolute;
  top: 0;
  bottom: 0;
  left: -3px;
  right: -3px;
}
.dl-divider:hover,
.dl-strip.splitting .dl-divider {
  background: var(--accent);
}
.dl-seg-add {
  flex: none;
  width: 34px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 0;
  border-left: 1px solid var(--border);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}
.dl-seg-add:hover {
  background: var(--bg-hover);
  color: var(--text);
}

/* ---------- 选中列面板 ---------- */
.dl-panel {
  flex: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--bg-panel);
  /* 下拉菜单是绝对定位弹层，不能被面板裁掉。 */
  overflow: visible;
}
.dl-panel-head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 5px 6px 5px 8px;
  border-bottom: 1px solid var(--border);
  border-radius: var(--radius-md) var(--radius-md) 0 0;
  background: var(--bg-app);
}
.kind-select {
  flex: 1;
  min-width: 140px;
  max-width: 320px;
}
.dl-panel-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
}
.dl-panel-body.row {
  flex-direction: row;
  gap: 12px;
}
.dl-field {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.dl-field.language {
  flex: none;
  width: 220px;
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

/* ---------- 其它 ---------- */
.drag-handle {
  flex: none;
  display: inline-flex;
  align-items: center;
  color: var(--text-faint);
  cursor: grab;
  touch-action: none;
  user-select: none;
}
.dl-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
}
.dl-statusbar {
  flex: none;
  padding: 4px 12px;
  border-top: 1px solid var(--border);
  background: var(--bg-panel);
  font-size: 11px;
}
</style>
