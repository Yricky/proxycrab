<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  Io5AlertCircle,
  Io5Checkmark,
  Io5ChevronDown,
  Io5Close,
  Io5CloudOfflineOutline,
  Io5CodeSlash,
  Io5ContractOutline,
  Io5ExpandOutline,
  Io5Layers,
  Io5ReturnDownBack,
  Io5Text,
} from "vue-icons-plus/io5";
import ColumnGroupPopup from "./ColumnGroupPopup.vue";
import DslInput from "./DslInput.vue";
import { toDslFilter } from "../utils/filter-dsl";
import { useBackend } from "../api";
import type { FilterColumn } from "../api/generated/FilterColumn";
import type { FilterOption } from "../api/generated/FilterOption";
import type { HttpApiChange } from "../api/generated/HttpApiChange";
import { resourceKinds, useBackendChanges } from "../utils/api-changes";
import type { SessionFilter } from "../api/generated/SessionFilter";
import type { ApplyFilterResult } from "../api/generated/ApplyFilterResult";
import type { DslValidation } from "../api/generated/DslValidation";
import type { Script } from "../api/types";
import { reportError } from "../stores/app";
import { cloneSessionFilter, emptySessionFilter } from "../stores/logs";
import { scriptLabel, scriptLabelFor, scriptTitle } from "../utils/script-label";
import { t } from "../i18n";
import {
  closeColumnGroups,
  columnGroupsState,
  getColumnGroupCache,
  invalidateScriptColumnGroups,
  openColumnGroups,
  setGroupDelimiter,
  toggleGroupExpanded,
} from "../stores/column-groups";
import { buildGroupRows, type ColumnGroupRow, type ColumnGroupSort } from "../utils/column-groups";

interface BuiltinColumnChoice {
  kind: Exclude<FilterColumn["kind"], "script">;
  label: string;
}

const BUILTIN_COLUMNS: BuiltinColumnChoice[] = [
  { kind: "method", label: "Method" },
  { kind: "uri", label: "URI" },
  { kind: "code", label: "Code" },
  { kind: "source", label: "Source" },
  { kind: "stage", label: "Stage" },
];

const backend = useBackend();
/**
 * 受控过滤行：过滤值的真源在调用方（主内容区是 logsStore，picker 是自己的局部状态）。
 *
 * `syncing` 表示这个过滤面是否把过滤同步到 Session 配置——只有主应用主内容区为 true。
 * 为 false 的过滤面既不写回后端，也不接受后端过滤变更（后端值只当初始状态）。
 */
const props = defineProps<{
  filter: SessionFilter;
  sessionId: number | null;
  syncing: boolean;
  /** Both dryrun and application return structured diagnostics; null means an operational failure. */
  applyFilter: (filter: SessionFilter, dryrun?: boolean) => Promise<ApplyFilterResult | null>;
}>();

const root = ref<HTMLElement | null>(null);
const inputEl = ref<HTMLInputElement | null>(null);
const menuOpen = ref(false);
const groupOpen = ref(false);
const applying = ref(false);
const columnScripts = ref<Script[]>([]);
const filterScripts = ref<Script[]>([]);
const columnRegex = ref(false);
const draft = ref<SessionFilter>(emptySessionFilter());
const simpleDraft = ref<SessionFilter | null>(null);
const dslDraft = ref<SessionFilter | null>(null);
const singleLine = ref(true);
const dslInput = ref<InstanceType<typeof DslInput> | null>(null);
const professional = computed(() => draft.value.option?.kind === "dsl");
const regexError = ref<string | null>(null);
const regexValidating = ref(false);
const dslValidation = ref<{ input: string; result: DslValidation } | null>(null);
let validationSequence = 0;
let validationTimer: ReturnType<typeof setTimeout> | undefined;

const filterActive = computed(
  () =>
    props.filter.option !== null &&
    (props.filter.option.kind === "script" ||
      (props.filter.option.kind === "dsl"
        ? props.filter.input.trim().length > 0
        : props.filter.input.length > 0)),
);
const dirty = computed(() => JSON.stringify(draft.value) !== JSON.stringify(props.filter));
/** 专业模式指示区的绿色对勾：当前 DSL 已应用且校验通过。 */
const dslApplied = computed(
  () => professional.value && !dirty.value && !regexError.value && !regexValidating.value,
);
const selectedColumn = computed(() =>
  draft.value.option?.kind === "column" ? draft.value.option.column : null,
);
const targetLabel = computed(() => {
  const option = draft.value.option;
  if (!option) return t("未选择");
  if (option.kind === "dsl") return t("专业模式");
  if (option.kind === "script")
    return t("过滤脚本 · {name}", {
      name: scriptLabelFor(filterScripts.value, option.script_name),
    });
  if (option.column.kind === "script") {
    return t("自定义列 · {name}", {
      name: scriptLabelFor(columnScripts.value, option.column.script_name),
    });
  }
  return t("列 · {name}", {
    name:
      BUILTIN_COLUMNS.find((item) => item.kind === option.column.kind)?.label ?? option.column.kind,
  });
});
const placeholder = computed(() =>
  draft.value.option?.kind === "dsl"
    ? t("DSL 过滤条件")
    : draft.value.option?.kind === "script"
      ? t("输入脚本参数，回车应用")
      : draft.value.option?.regex
        ? t("输入正则表达式，回车应用")
        : t("输入包含文本，回车应用"),
);
const activeGroupCache = computed(() => {
  const sessionId = props.sessionId;
  const column = selectedColumn.value;
  if (!groupOpen.value || sessionId === null || !column) return null;
  return getColumnGroupCache(sessionId, column);
});
const groupRows = computed(() => {
  const cache = activeGroupCache.value;
  if (!cache) return [];
  return buildGroupRows(
    cache.groups,
    cache.emptyCount,
    cache.errorCount,
    cache.search,
    cache.sort,
    cache.descending,
    columnGroupsState.delimiter,
    cache.expanded,
  );
});

watch(
  () => props.filter,
  (filter) => {
    draft.value = cloneSessionFilter(filter);
    if (filter.option?.kind === "dsl") dslDraft.value = cloneSessionFilter(filter);
    else simpleDraft.value = cloneSessionFilter(filter);
    if (filter.option?.kind === "column") {
      columnRegex.value = filter.option.regex;
    }
  },
  { deep: true, immediate: true },
);

watch(
  () => ({
    dsl: draft.value.option?.kind === "dsl",
    enabled:
      draft.value.option?.kind === "dsl" ||
      (draft.value.option?.kind === "column" && draft.value.option.regex),
    input: draft.value.input,
    filter: cloneSessionFilter(draft.value),
    sessionId: props.sessionId,
    scripts: draft.value.option?.kind === "dsl" ? [columnScripts.value, filterScripts.value] : null,
  }),
  ({ dsl, enabled, input, filter }, _previous, onCleanup) => {
    const sequence = ++validationSequence;
    let active = true;
    onCleanup(() => {
      active = false;
      clearTimeout(validationTimer);
    });
    regexError.value = null;
    dslValidation.value = null;
    regexValidating.value = enabled && !applying.value;
    if (!enabled || applying.value || !backend.applyFilter) return;
    async function validate(): Promise<void> {
      try {
        const result = await props.applyFilter(filter, true);
        if (!active || sequence !== validationSequence || !result) return;
        dslValidation.value = { input, result };
        regexError.value = result.diagnostics[0]?.message ?? null;
      } catch (cause) {
        if (active && sequence === validationSequence)
          regexError.value = cause instanceof Error ? cause.message : String(cause);
      } finally {
        if (active && sequence === validationSequence) regexValidating.value = false;
      }
    }
    if (dsl) validationTimer = setTimeout(() => void validate(), 500);
    else void validate();
  },
  { immediate: true },
);

watch(
  () => props.sessionId,
  () => {
    closeGroupPopup();
    simpleDraft.value = null;
    dslDraft.value = null;
  },
);

async function toggleProfessional(): Promise<void> {
  if (applying.value || !backend.applyFilter) return;
  menuOpen.value = false;
  closeGroupPopup();
  if (professional.value) {
    dslDraft.value = cloneSessionFilter(draft.value);
    draft.value = cloneSessionFilter(simpleDraft.value ?? emptySessionFilter());
  } else {
    simpleDraft.value = cloneSessionFilter(draft.value);
    draft.value = cloneSessionFilter(dslDraft.value ?? toDslFilter(draft.value));
  }
  await nextTick();
  focusInput();
}

function focusInput(): void {
  if (professional.value) dslInput.value?.focus();
  else inputEl.value?.focus();
}

async function refreshScripts(): Promise<void> {
  try {
    const [columns, filters] = await Promise.all([
      backend.listColumnScripts(),
      backend.listFilterScripts(),
    ]);
    columnScripts.value = columns;
    filterScripts.value = filters;
  } catch (error) {
    reportError(error, t("加载过滤选项失败"));
  }
}

async function refreshAfterScriptChange(): Promise<void> {
  const reopenGroups = groupOpen.value && selectedColumn.value?.kind === "script";
  if (reopenGroups) closeGroupPopup();
  invalidateScriptColumnGroups();
  await refreshScripts();
  if (reopenGroups && selectedColumn.value?.kind === "script") openGroupPopup();
}

async function apply(): Promise<void> {
  await nextTick();
  if (!dirty.value || applying.value) return;
  clearTimeout(validationTimer);
  ++validationSequence;
  regexValidating.value = false;
  applying.value = true;
  const filter = cloneSessionFilter(draft.value);
  const sessionId = props.sessionId;
  try {
    const result = await props.applyFilter(filter, false);
    if (props.sessionId !== sessionId || JSON.stringify(draft.value) !== JSON.stringify(filter)) return;
    if (result) {
      dslValidation.value = { input: filter.input, result };
      regexError.value = result.diagnostics[0]?.message ?? null;
    }
  } finally {
    applying.value = false;
  }
}

async function selectNone(): Promise<void> {
  menuOpen.value = false;
  draft.value = emptySessionFilter();
  await apply();
}

function selectColumn(column: FilterColumn): void {
  const option: FilterOption = {
    kind: "column",
    column,
    regex: columnRegex.value,
  };
  draft.value = { option, input: draft.value.input };
  menuOpen.value = false;
  inputEl.value?.focus();
}

function selectFilterScript(scriptName: string): void {
  draft.value = {
    option: { kind: "script", script_name: scriptName },
    input: draft.value.input,
  };
  menuOpen.value = false;
  inputEl.value?.focus();
}

function setRegex(event: Event): void {
  const checked = (event.target as HTMLInputElement).checked;
  columnRegex.value = checked;
  if (draft.value.option?.kind === "column") {
    draft.value = {
      option: {
        ...draft.value.option,
        regex: checked,
      },
      input: draft.value.input,
    };
  }
}

function toggleTargetMenu(): void {
  if (!menuOpen.value) closeGroupPopup();
  menuOpen.value = !menuOpen.value;
}

function openGroupPopup(): void {
  const sessionId = props.sessionId;
  const column = selectedColumn.value;
  if (sessionId === null || !column) return;
  menuOpen.value = false;
  groupOpen.value = true;
  openColumnGroups(backend, sessionId, column, filterActive.value);
}

function closeGroupPopup(): void {
  if (!groupOpen.value && columnGroupsState.activeKey === null) return;
  groupOpen.value = false;
  closeColumnGroups();
}

function toggleGroupPopup(): void {
  if (groupOpen.value) closeGroupPopup();
  else openGroupPopup();
}

async function selectGroup(row: ColumnGroupRow): Promise<void> {
  const column = selectedColumn.value;
  if (!column || row.pattern === null || applying.value) return;
  columnRegex.value = true;
  regexError.value = null;
  regexValidating.value = false;
  draft.value = {
    option: { kind: "column", column, regex: true },
    input: row.pattern,
  };
  await apply();
}

function toggleGroupRow(row: ColumnGroupRow): void {
  const cache = activeGroupCache.value;
  // While a search force-expands every branch, toggling would be a no-op.
  if (cache && cache.search.length === 0 && row.hasChildren) {
    toggleGroupExpanded(cache, row.key);
  }
}

function setGroupSearch(value: string): void {
  if (activeGroupCache.value) activeGroupCache.value.search = value;
}

function setGroupSort(value: ColumnGroupSort): void {
  if (activeGroupCache.value) activeGroupCache.value.sort = value;
}

function toggleGroupDirection(): void {
  if (activeGroupCache.value) {
    activeGroupCache.value.descending = !activeGroupCache.value.descending;
  }
}

function clearInput(): void {
  draft.value = { ...draft.value, input: "" };
  focusInput();
}

function onDocumentPointerDown(event: PointerEvent): void {
  if (!root.value?.contains(event.target as Node)) {
    menuOpen.value = false;
    closeGroupPopup();
  }
}

function onHttpApiChange(change: HttpApiChange): void {
  const resources = resourceKinds(change);
  if (resources.includes("all") || resources.includes("column_scripts")) {
    void refreshAfterScriptChange();
  } else if (resources.includes("filter_scripts")) void refreshScripts();
}

useBackendChanges(backend, onHttpApiChange);

onMounted(() => {
  void refreshScripts();
  document.addEventListener("pointerdown", onDocumentPointerDown);
  window.addEventListener("filter-scripts-changed", refreshAfterScriptChange);
});

onBeforeUnmount(() => {
  closeGroupPopup();
  document.removeEventListener("pointerdown", onDocumentPointerDown);
  window.removeEventListener("filter-scripts-changed", refreshAfterScriptChange);
});
</script>

<template>
  <div ref="root" class="filter-row">
    <button
      v-if="backend.applyFilter"
      class="btn icon fb-professional"
      :class="{ active: professional }"
      :aria-pressed="professional"
      :disabled="applying"
      :title="t('专业模式')"
      :aria-label="t('专业模式')"
      @click="toggleProfessional"
    >
      <Io5CodeSlash :size="14" />
    </button>

    <div
      class="filter-bar"
      :class="{
        empty: !draft.option,
        applied: filterActive && !dirty,
        dirty: dirty && draft.option,
      }"
    >
      <div v-if="!professional" class="fb-target">
        <button
          class="btn fb-target-trigger"
          :class="{ active: menuOpen }"
          :aria-expanded="menuOpen"
          @click="toggleTargetMenu"
        >
          <span class="fb-target-label" :title="targetLabel">{{ targetLabel }}</span>
          <Io5ChevronDown :size="12" />
        </button>

        <div v-if="menuOpen" class="fb-menu">
          <button class="fb-option" :class="{ selected: !draft.option }" @click="selectNone">
            <span>{{ t("未选择") }}</span>
            <Io5Checkmark v-if="!draft.option" :size="13" />
          </button>

          <div class="fb-section">
            <div class="fb-section-heading">
              <span>{{ t("列") }}</span>
              <label class="fb-regex" @click.stop>
                <input type="checkbox" :checked="columnRegex" @change="setRegex" />
                <span>{{ t("正则表达式") }}</span>
              </label>
            </div>
          </div>

          <div class="fb-menu-options">
            <button
              v-for="column in BUILTIN_COLUMNS"
              :key="column.kind"
              class="fb-option"
              :class="{ selected: selectedColumn?.kind === column.kind }"
              @click="selectColumn({ kind: column.kind })"
            >
              <Io5Text :size="13" class="fb-option-icon" />
              <span>{{ column.label }}</span>
              <Io5Checkmark
                v-if="selectedColumn?.kind === column.kind"
                :size="13"
                class="fb-option-check"
              />
            </button>
            <button
              v-for="script in columnScripts"
              :key="`column:${script.name}`"
              class="fb-option"
              :class="{
                selected:
                  selectedColumn?.kind === 'script' && selectedColumn.script_name === script.name,
              }"
              @click="selectColumn({ kind: 'script', script_name: script.name })"
            >
              <Io5CodeSlash :size="13" class="fb-option-icon" />
              <span class="fb-option-name" :title="scriptTitle(script)">{{
                scriptLabel(script)
              }}</span>
              <Io5Checkmark
                v-if="
                  selectedColumn?.kind === 'script' && selectedColumn.script_name === script.name
                "
                :size="13"
                class="fb-option-check"
              />
            </button>

            <div class="fb-section">
              <div class="fb-section-heading">
                <span>{{ t("过滤脚本") }}</span>
              </div>
              <div v-if="filterScripts.length === 0" class="fb-empty">{{ t("暂无过滤脚本") }}</div>
              <button
                v-for="script in filterScripts"
                :key="`filter:${script.name}`"
                class="fb-option"
                :class="{
                  selected:
                    draft.option?.kind === 'script' && draft.option.script_name === script.name,
                }"
                @click="selectFilterScript(script.name)"
              >
                <Io5CodeSlash :size="13" class="fb-option-icon" />
                <span class="fb-option-name" :title="scriptTitle(script)">{{
                  scriptLabel(script)
                }}</span>
                <Io5Checkmark
                  v-if="draft.option?.kind === 'script' && draft.option.script_name === script.name"
                  :size="13"
                  class="fb-option-check"
                />
              </button>
            </div>
          </div>
        </div>
      </div>

      <div v-if="draft.option?.kind === 'column'" class="fb-group">
        <button
          class="btn icon fb-group-trigger"
          :class="{ active: groupOpen }"
          :aria-expanded="groupOpen"
          :disabled="sessionId === null"
          :title="t('按当前列分组')"
          @click="toggleGroupPopup"
        >
          <Io5Layers :size="14" />
        </button>
        <ColumnGroupPopup
          v-if="groupOpen && activeGroupCache"
          :cache="activeGroupCache"
          :rows="groupRows"
          :delimiter="columnGroupsState.delimiter"
          :current-input="draft.input"
          @select="selectGroup"
          @toggle-expand="toggleGroupRow"
          @update:search="setGroupSearch"
          @update:sort="setGroupSort"
          @update:delimiter="setGroupDelimiter"
          @toggle-direction="toggleGroupDirection"
        />
      </div>

      <div class="fb-input-wrap" :class="{ dsl: professional }">
        <span class="fb-indicator">
          <Io5AlertCircle v-if="regexError" :size="15" class="fb-regex-error" :title="regexError" />
          <span
            v-else-if="applying && dirty && draft.option"
            class="fb-spinner"
            :aria-label="t('正在应用过滤')"
          />
          <Io5Checkmark v-else-if="dslApplied" :size="15" class="fb-ok" :title="t('过滤已应用')" />
          <Io5ReturnDownBack
            v-else-if="dirty && draft.option && !applying"
            :size="15"
            class="fb-enter-hint"
            :title="professional && !singleLine ? t('按 Ctrl/Cmd+Enter 应用') : t('按回车应用')"
          />
        </span>
        <DslInput
          v-if="professional"
          ref="dslInput"
          v-model="draft.input"
          :single-line="singleLine"
          :disabled="applying"
          :validation="dslValidation"
          :column-scripts="columnScripts"
          :filter-scripts="filterScripts"
          @apply="apply"
          @clear="clearInput"
        />
        <input
          v-else
          ref="inputEl"
          v-model="draft.input"
          class="input fb-input mono"
          :class="{
            active: filterActive && !dirty,
            dirty: dirty && draft.option,
            invalid: regexError,
          }"
          :disabled="!draft.option || applying"
          :placeholder="draft.option ? placeholder : t('请先选择过滤列或脚本')"
          spellcheck="false"
          @keyup.enter="apply"
          @keyup.esc="clearInput"
        />
        <button
          v-if="!professional && draft.input && draft.option"
          class="btn icon fb-clear"
          :title="t('清空输入，按回车应用')"
          @click="clearInput"
        >
          <Io5Close :size="13" />
        </button>
      </div>

      <span
        v-if="!syncing"
        class="fb-local"
        :title="t('过滤条件只在本地生效，不写入会话配置；分享链接与下次打开不受影响')"
      >
        <Io5CloudOfflineOutline :size="14" />
      </span>
      <button
        v-if="professional"
        class="btn icon fb-line-toggle"
        :aria-pressed="singleLine"
        :title="singleLine ? t('切换为多行') : t('切换为单行')"
        :aria-label="singleLine ? t('切换为多行') : t('切换为单行')"
        @click="singleLine = !singleLine"
      >
        <Io5ExpandOutline v-if="singleLine" :size="14" />
        <Io5ContractOutline v-else :size="14" />
      </button>
    </div>
  </div>
</template>

<style scoped>
.filter-row {
  display: flex;
  align-items: center;
  gap: 6px;
}
.filter-bar {
  display: flex;
  align-items: center;
  min-height: 28px;
  margin: 0;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--bg-panel);
  flex: 1;
  min-width: 0;
  transition:
    background 0.12s,
    border-color 0.12s;
}
.filter-bar.empty {
  border-style: dashed;
  background: transparent;
}
.filter-bar:hover {
  border-color: var(--border-strong);
}
.filter-bar:focus-within,
.filter-bar.dirty {
  border-color: var(--accent);
}
.filter-bar.applied {
  border-color: var(--accent);
}
.fb-professional {
  flex: none;
  width: 24px;
  height: 24px;
  padding: 0;
}
.fb-professional.active {
  color: var(--accent);
  background: var(--bg-hover);
}
.fb-line-toggle {
  flex: none;
  margin: 0 3px;
}
.fb-target {
  position: relative;
  flex: none;
  align-self: stretch;
  display: flex;
  border-right: 1px solid var(--border);
}
.fb-target-trigger {
  width: 178px;
  height: 100%;
  justify-content: space-between;
  padding-top: 0;
  padding-bottom: 0;
  border: 0;
  border-radius: var(--radius-md) 0 0 var(--radius-md);
  background: transparent;
}
.fb-target-trigger:hover:not(:disabled),
.fb-target-trigger.active {
  border-color: transparent;
  background: var(--bg-hover);
}
.fb-target-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.fb-menu {
  position: absolute;
  left: 0;
  top: calc(100% + 4px);
  width: 300px;
  max-height: min(460px, calc(100vh - 170px));
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding: 4px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-popup);
  z-index: 1000;
}
.fb-menu > .fb-option,
.fb-menu > .fb-section {
  flex: none;
}
.fb-menu-options {
  min-height: 0;
  overflow-y: auto;
}
.fb-section {
  border-top: 1px solid var(--border);
  margin-top: 4px;
  padding-top: 4px;
}
.fb-section-heading {
  min-height: 28px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 3px 8px;
  color: var(--text-faint);
  font-size: 11px;
  font-weight: 600;
}
.fb-regex {
  display: flex;
  align-items: center;
  gap: 5px;
  color: var(--text-secondary);
  font-weight: 400;
  cursor: pointer;
}
.fb-regex input {
  margin: 0;
}
.fb-option {
  width: 100%;
  min-height: 30px;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 4px 8px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text);
  font: inherit;
  text-align: left;
  cursor: pointer;
}
.fb-option:hover {
  background: var(--bg-hover);
}
.fb-option.selected {
  background: var(--bg-selected);
  color: var(--accent);
}
.fb-option-icon {
  flex: none;
  color: var(--text-faint);
}
.fb-option-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.fb-option-check {
  flex: none;
  margin-left: auto;
}
.fb-empty {
  padding: 6px 8px;
  color: var(--text-faint);
  font-size: 11px;
}
.fb-group {
  position: relative;
  flex: none;
  align-self: stretch;
  display: flex;
  border-right: 1px solid var(--border);
}
button.fb-group-trigger {
  width: 34px;
  height: 100%;
  justify-content: center;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--text-secondary);
}
button.fb-group-trigger:hover:not(:disabled),
button.fb-group-trigger.active {
  border-color: transparent;
  border-radius: 0;
  background: var(--bg-hover);
  color: var(--accent);
}
.fb-input-wrap {
  position: relative;
  flex: 1;
  display: flex;
  align-self: stretch;
  min-width: 0;
}
.fb-input-wrap.dsl {
  padding: 0 6px 0 31px;
}
.fb-input {
  flex: 1;
  min-width: 0;
  height: 28px;
  border: 0;
  border-radius: 0 var(--radius-md) var(--radius-md) 0;
  background: transparent;
  padding: 0 28px 0 10px;
}
.fb-input:focus {
  border-color: transparent;
}
.fb-input.dirty {
  padding-left: 31px;
}
.fb-input.invalid {
  padding-left: 31px;
}
.fb-input.active {
  background: transparent;
}
.fb-indicator {
  position: absolute;
  left: 0;
  top: 0;
  bottom: 0;
  z-index: 1;
  width: 31px;
  display: flex;
  align-items: center;
  justify-content: center;
}
.fb-indicator > * {
  flex: none;
}
.fb-enter-hint {
  color: var(--accent);
  pointer-events: none;
  animation: enter-pulse 1.1s ease-in-out infinite;
}
.fb-regex-error {
  color: var(--danger);
}
.fb-ok {
  color: var(--success);
}
.fb-spinner {
  width: 11px;
  height: 11px;
  border: 1.5px solid color-mix(in srgb, var(--accent) 35%, transparent);
  border-top-color: var(--accent);
  border-radius: 50%;
  pointer-events: none;
  animation: fb-spin 0.7s linear infinite;
}
@keyframes fb-spin {
  to {
    transform: rotate(360deg);
  }
}
.fb-clear {
  position: absolute;
  right: 4px;
  top: 50%;
  transform: translateY(-50%);
}
/* 仅本地生效的过滤面（分享页、picker）在行尾标出，避免误以为已写回会话配置 */
.fb-local {
  flex: none;
  display: inline-flex;
  align-items: center;
  padding: 0 8px 0 4px;
  align-self: stretch;
  color: var(--text-faint);
}
@keyframes enter-pulse {
  0%,
  100% {
    opacity: 0.6;
    transform: scale(0.82);
  }
  50% {
    opacity: 1;
    transform: scale(1.24);
  }
}
@media (prefers-reduced-motion: reduce) {
  .fb-enter-hint {
    animation: none;
  }
  .fb-spinner {
    animation: none;
    border-top-color: var(--accent);
  }
}
</style>
