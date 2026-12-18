<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useBackend } from "../api";
import { t } from "../i18n";
import { scriptLabel, scriptTitle } from "../utils/script-label";
import type { BreakpointSummary } from "../api/generated/BreakpointSummary";
import type { HeaderItem } from "../api/generated/HeaderItem";
import type { InterceptorExecution } from "../api/generated/InterceptorExecution";
import type { LogDetail } from "../api/generated/LogDetail";
import type { Modification } from "../api/generated/Modification";
import { BackendError } from "../api/backend-error";
import { appStore, reportError, type LogDetailTab } from "../stores/app";
import { detailLayoutStore } from "../stores/detail-layout";
import {
  copyDetailTabs,
  defaultDetailTabs,
  detailLayoutId,
  parseDetailTabs,
  resizeDetailPair,
  type DetailTab,
} from "../utils/detail-layout";
import { useDetailDrag } from "../utils/detail-drag";
import DetailLayoutEditor from "../components/DetailLayoutEditor.vue";
import CustomDetailColumn from "../components/CustomDetailColumn.vue";
import { proxyStore } from "../stores/proxy";
import { isInactiveInProgress } from "../utils/capture-outcome";
import MonacoEditor from "../components/MonacoEditor.vue";
import BodyViewer from "../components/BodyViewer.vue";
import WebSocketDetail from "../components/WebSocketDetail.vue";
import {
  Io5Add,
  Io5Close,
  Io5Trash,
  Io5Checkmark,
  Io5ChevronDown,
  Io5Copy,
  Io5OptionsOutline,
  Io5Warning,
} from "vue-icons-plus/io5";
import {
  openBase64,
  openInterceptorSnapshot,
  openModificationValue,
  openReadonlyViewer,
  openReplay,
  confirmColumnScriptOverwrite,
} from "./launcher";
import { openContextMenu, openDropdownMenu, type MenuItem } from "../stores/dialog";
import { fullCurl } from "../utils/curl";
import { prefillFromLog } from "../utils/replay";
import { copyText as writeClipboardText } from "../utils/clipboard";
import { urlSegments as buildUrlSegments, type UrlSegment } from "../utils/url-segments";
import SegmentedUrl from "../components/SegmentedUrl.vue";
import type { BodyTarget } from "../api/body";
import { addCustomColumn } from "../utils/custom-column-actions";
import type { CustomColumnTarget } from "../utils/custom-column";
import { BsFillSendFill } from "vue-icons-plus/bs";

const props = defineProps<{
  sessionId?: number;
  logId?: number;
  breakpointId?: number;
  /** Only the main page's inline detail panel can edit the local layout. */
  editable?: boolean;
}>();

const backend = useBackend();

const detail = ref<LogDetail | null>(null);
const isWebSocket = computed(() => detail.value?.request.version === "WebSocket/13");
const hasWebSocketApi = Boolean(backend.getWebSocketMessages && backend.fetchWebSocketMessageBody);
const loading = ref(true);
const loadError = ref<string | null>(null);
const breakpoint = ref<BreakpointSummary | null>(null);
const temporaryScript = ref("");
const scriptPanelOpen = ref(false);
const executingScript = ref(false);
const bodyRevision = ref(0);
const releasing = ref(false);
const extending = ref(false);
const extensionSeconds = ref(60);

let autoRefreshTimer: number | undefined;
let breakpointRefreshTimer: number | undefined;
let loadInFlight = false;
let loadGeneration = 0;
const AUTO_REFRESH_INTERVAL = 2000;

const stale = computed(
  () =>
    detail.value !== null &&
    isInactiveInProgress(
      detail.value.outcome,
      proxyStore.isNetlogActive(detail.value.session_id, detail.value.id),
    ),
);
const active = computed(
  () =>
    detail.value !== null && proxyStore.isNetlogActive(detail.value.session_id, detail.value.id),
);

function onRedactionChanged(): void {
  loadGeneration += 1;
  detail.value = null;
  bodyRevision.value += 1;
  void load();
}
onMounted(() => window.addEventListener("proxycrab-redaction-changed", onRedactionChanged));
onBeforeUnmount(() =>
  window.removeEventListener("proxycrab-redaction-changed", onRedactionChanged),
);

async function load(silent = false): Promise<void> {
  if (loadInFlight) return;
  loadInFlight = true;
  const generation = loadGeneration;
  if (!silent) loading.value = true;
  loadError.value = null;
  try {
    if (props.breakpointId !== undefined && breakpoint.value !== null) {
      const payload = await backend.getBreakpoint(props.breakpointId);
      if (generation !== loadGeneration) return;
      breakpoint.value = payload.breakpoint;
      detail.value = payload.log;
    } else if (props.breakpointId !== undefined && detail.value === null) {
      const payload = await backend.getBreakpoint(props.breakpointId);
      if (generation !== loadGeneration) return;
      breakpoint.value = payload.breakpoint;
      detail.value = payload.log;
      activeTab.value = payload.breakpoint.phase;
    } else if (props.sessionId !== undefined && props.logId !== undefined) {
      const next = await backend.getLog(props.sessionId, props.logId);
      if (generation !== loadGeneration) return;
      detail.value = next;
    } else if (detail.value) {
      const next = await backend.getLog(detail.value.session_id, detail.value.id);
      if (generation !== loadGeneration) return;
      detail.value = next;
    }
  } catch (error) {
    if (generation !== loadGeneration) return;
    if (silent && error instanceof BackendError && error.code === "not_found" && detail.value) {
      breakpoint.value = null;
      try {
        const next = await backend.getLog(detail.value.session_id, detail.value.id);
        if (generation !== loadGeneration) return;
        detail.value = next;
      } catch {
        // Keep the last live snapshot while the resumed request finishes persisting.
      }
    } else if (!silent) {
      loadError.value = reportError(error, t("加载日志详情失败"));
    }
  } finally {
    loading.value = false;
    loadInFlight = false;
    if (generation !== loadGeneration) void load();
  }
}

async function extendBreakpoint(): Promise<void> {
  if (!breakpoint.value || !Number.isFinite(extensionSeconds.value)) return;
  extending.value = true;
  try {
    breakpoint.value = await backend.extendBreakpoint(breakpoint.value.id, {
      timeout_ms: Math.max(0, Math.floor(extensionSeconds.value * 1000)),
    });
  } catch (error) {
    reportError(error, t("延长断点失败"));
  } finally {
    extending.value = false;
  }
}

async function releaseBreakpoint(): Promise<void> {
  if (!breakpoint.value) return;
  releasing.value = true;
  try {
    await backend.releaseBreakpoint(breakpoint.value.id);
    breakpoint.value = null;
    appStore.toast(t("断点已放行"), "success");
    window.setTimeout(() => void load(true), 100);
  } catch (error) {
    reportError(error, t("放行断点失败"));
  } finally {
    releasing.value = false;
  }
}

async function executeTemporaryScript(): Promise<void> {
  if (!breakpoint.value || executingScript.value) return;
  executingScript.value = true;
  try {
    const result = await backend.executeBreakpointScript(breakpoint.value.id, {
      content: temporaryScript.value,
    });
    breakpoint.value = result.breakpoint;
    bodyRevision.value += 1;
    await load(true);
    if (result.execution.error) {
      appStore.toast(t("临时脚本报错：{error}", { error: result.execution.error }), "error", 5000);
    } else {
      appStore.toast(t("临时脚本修改已应用，断点仍保持"), "success");
    }
  } catch (error) {
    reportError(error, t("执行临时脚本失败"));
  } finally {
    executingScript.value = false;
  }
}

function remainingLabel(): string {
  return t("{n} 秒", Math.max(0, Math.ceil((breakpoint.value?.remaining_ms ?? 0) / 1000)));
}

function stopAutoRefresh(): void {
  if (autoRefreshTimer !== undefined) {
    window.clearTimeout(autoRefreshTimer);
    autoRefreshTimer = undefined;
  }
}

function shouldAutoRefresh(): boolean {
  return (
    props.breakpointId === undefined &&
    detail.value?.outcome === "in_progress" &&
    !stale.value &&
    document.hasFocus()
  );
}

function scheduleAutoRefresh(): void {
  stopAutoRefresh();
  if (!shouldAutoRefresh()) return;
  autoRefreshTimer = window.setTimeout(async () => {
    autoRefreshTimer = undefined;
    if (!shouldAutoRefresh()) return;
    await load(true);
    scheduleAutoRefresh();
  }, AUTO_REFRESH_INTERVAL);
}

function handleWindowFocus(): void {
  if (props.breakpointId !== undefined) {
    if (!stale.value && (breakpoint.value || detail.value?.outcome === "in_progress")) {
      void load(true);
    }
    return;
  }
  if (detail.value?.outcome === "in_progress" && !stale.value) {
    void load(true).finally(scheduleAutoRefresh);
  }
}

function handleWindowBlur(): void {
  stopAutoRefresh();
}

// 请求仍在进行且窗口聚焦时持续轮询，完成或失焦后停止
watch([() => detail.value?.outcome, stale], () => scheduleAutoRefresh());

watch(active, (current, previous) => {
  if (previous && !current && detail.value?.outcome === "in_progress") {
    void load(true);
  }
});

onMounted(() => {
  window.addEventListener("focus", handleWindowFocus);
  window.addEventListener("blur", handleWindowBlur);
  void load().finally(scheduleAutoRefresh);
  if (props.breakpointId !== undefined) {
    breakpointRefreshTimer = window.setInterval(() => {
      if (
        document.hasFocus() &&
        !stale.value &&
        (breakpoint.value || detail.value?.outcome === "in_progress")
      ) {
        void load(true);
      }
    }, 500);
  }
});
onBeforeUnmount(() => {
  cancelSplit?.();
  stopAutoRefresh();
  window.removeEventListener("focus", handleWindowFocus);
  window.removeEventListener("blur", handleWindowBlur);
  if (copiedTimer !== undefined) window.clearTimeout(copiedTimer);
  if (breakpointRefreshTimer !== undefined) window.clearInterval(breakpointRefreshTimer);
});

// ---------- tabs ----------

const activeTab = ref<LogDetailTab>(appStore.logDetailTab);

const interceptorGroups = computed(() => {
  const log = detail.value;
  if (!log) return [];
  return [
    { title: "请求拦截器", executions: log.request_interceptors },
    { title: "响应拦截器", executions: log.response_interceptors },
  ].filter((group) => group.executions.length > 0);
});
const interceptorCount = computed(() =>
  interceptorGroups.value.reduce((count, group) => count + group.executions.length, 0),
);

const configurable = computed(() => props.breakpointId === undefined);
const canEdit = computed(() => props.editable === true && configurable.value && !isWebSocket.value);
const editing = ref(false);
const draft = ref<DetailTab[]>([]);
let savedActiveTab = activeTab.value;
const breakpointTabs = ref(defaultDetailTabs());
const layouts = computed(() =>
  editing.value ? draft.value : configurable.value ? detailLayoutStore.tabs : breakpointTabs.value,
);
const tabs = computed(() =>
  layouts.value.map((tab) => ({
    ...tab,
    label:
      tab.name === "请求"
        ? t("请求")
        : tab.name === "响应"
          ? t("响应")
          : tab.name === "拦截器"
            ? t("拦截器")
            : tab.name,
    count: tab.columns.some((column) => column.kind === "interceptors")
      ? interceptorCount.value
      : 0,
    disabled:
      !configurable.value &&
      ((tab.id === "response" && !detail.value?.response) ||
        (tab.id === "modifications" && interceptorCount.value === 0)),
  })),
);
const currentTab = computed(() => tabs.value.find((tab) => tab.id === activeTab.value));
const editableTab = computed(() => draft.value.find((tab) => tab.id === activeTab.value));

function selectTab(tab: LogDetailTab): void {
  activeTab.value = tab;
  if (configurable.value && !editing.value) appStore.logDetailTab = tab;
}

watch(
  tabs,
  (nextTabs) => {
    if (breakpoint.value) return;
    if (!nextTabs.some((tab) => tab.id === activeTab.value && !tab.disabled)) {
      activeTab.value = nextTabs.find((tab) => !tab.disabled)?.id ?? "";
    }
  },
  { immediate: true },
);

// ---------- Inline layout editing: changes never reach the shared store before save ----------
const tabBar = ref<HTMLElement | null>(null);
const tabPopover = ref<HTMLElement | null>(null);
const tabNameInput = ref<HTMLInputElement | null>(null);
const hoveredTabId = ref<string | null>(null);
const hoveredTab = computed(() => draft.value.find((tab) => tab.id === hoveredTabId.value));
const popoverPosition = ref({ left: "0px", top: "0px" });
const { dragging, isDragSource, startDrag, suppressClick, resetClick, cancelDrag } =
  useDetailDrag();
function startTabDrag(event: PointerEvent, index: number): void {
  if (!editing.value) return;
  startDrag(event, draft.value, index, 5);
}
let hoverTimer: number | undefined;
let closeTimer: number | undefined;
let tabHoverId: string | null = null;
let popupHovered = false;
let popupFocused = false;
function closeTabPopover(): void {
  window.clearTimeout(hoverTimer);
  window.clearTimeout(closeTimer);
  hoveredTabId.value = null;
  popupHovered = popupFocused = false;
}
function openTabPopover(id: string, anchor: HTMLElement): void {
  closeTabPopover();
  const rect = anchor.getBoundingClientRect();
  popoverPosition.value = {
    left: `${Math.max(8, Math.min(rect.left, window.innerWidth - 268))}px`,
    top: `${rect.top - 6}px`,
  };
  hoveredTabId.value = id;
}
function hoverTab(event: MouseEvent, id: string): void {
  if (!editing.value || dragging.value) return;
  tabHoverId = id;
  window.clearTimeout(hoverTimer);
  window.clearTimeout(closeTimer);
  const anchor = event.currentTarget as HTMLElement;
  hoverTimer = window.setTimeout(() => openTabPopover(id, anchor), 180);
}
function schedulePopoverClose(): void {
  window.clearTimeout(hoverTimer);
  window.clearTimeout(closeTimer);
  closeTimer = window.setTimeout(() => {
    if (!popupHovered && !popupFocused && tabHoverId !== hoveredTabId.value) closeTabPopover();
  }, 160);
}
function leaveTab(): void {
  tabHoverId = null;
  schedulePopoverClose();
}
function focusPopover(event: FocusEvent): void {
  popupFocused = tabPopover.value?.contains(event.relatedTarget as Node) ?? false;
  schedulePopoverClose();
}
function beginEditing(): void {
  if (!canEdit.value) return;
  cancelSplit?.();
  savedActiveTab = activeTab.value;
  draft.value = copyDetailTabs(detailLayoutStore.tabs);
  if (!draft.value.length)
    draft.value.push({ id: detailLayoutId(), name: t("新 Tab"), columns: [] });
  editing.value = true;
}
function discardLayout(): void {
  cancelDrag();
  closeTabPopover();
  editing.value = false;
  draft.value = [];
  activeTab.value = detailLayoutStore.tabs.some((tab) => tab.id === savedActiveTab)
    ? savedActiveTab
    : (detailLayoutStore.tabs[0]?.id ?? "");
}
function saveLayout(): void {
  const parsed = parseDetailTabs(draft.value);
  if (!parsed?.length) {
    reportError(t("请填写 Tab、分组名称和列脚本"));
    return;
  }
  try {
    detailLayoutStore.save(parsed);
    appStore.logDetailTab = activeTab.value;
    closeTabPopover();
    cancelDrag();
    editing.value = false;
    draft.value = [];
    appStore.toast(t("详情布局已保存"), "success");
  } catch (error) {
    reportError(error, t("保存详情布局失败"));
  }
}
function addTab(): void {
  const tab = { id: detailLayoutId(), name: t("新 Tab"), columns: [] };
  draft.value.push(tab);
  activeTab.value = tab.id;
  void nextTick(() => {
    const anchor = tabBar.value?.querySelector?.<HTMLElement>(`[data-tab-id="${tab.id}"]`);
    if (anchor) {
      anchor.scrollIntoView({ block: "nearest", inline: "nearest" });
      // Scroll events close old popovers before the next frame opens the new one.
      window.requestAnimationFrame(() => {
        if (!editing.value || activeTab.value !== tab.id || !anchor.isConnected) return;
        openTabPopover(tab.id, anchor);
        void nextTick(() => {
          tabNameInput.value?.focus({ preventScroll: true });
          tabNameInput.value?.select();
        });
      });
    }
  });
}
function removeTab(id: string): void {
  if (draft.value.length <= 1) return;
  const index = draft.value.findIndex((tab) => tab.id === id);
  if (index < 0) return;
  draft.value.splice(index, 1);
  if (id === activeTab.value)
    activeTab.value = draft.value[Math.min(index, draft.value.length - 1)]!.id;
  closeTabPopover();
}
watch(activeTab, cancelDrag, { flush: "sync" });
watch(dragging, (moving) => {
  if (moving) closeTabPopover();
});
watch([() => props.sessionId, () => props.logId, canEdit], () => {
  if (editing.value) discardLayout();
});
onBeforeUnmount(closeTabPopover);

const bodyTarget = computed<BodyTarget>(() => {
  if (breakpoint.value && props.breakpointId !== undefined) {
    return { kind: "breakpoint", id: props.breakpointId };
  }
  return {
    kind: "log",
    id: detail.value?.id ?? props.logId ?? 0,
    sessionId: detail.value?.session_id ?? props.sessionId ?? 0,
  };
});

// ---------- Weighted adjacent columns ----------
const splitting = ref(false);
let cancelSplit: (() => void) | undefined;
function startSplit(event: PointerEvent, index: number): void {
  if (event.button !== 0) return;
  cancelSplit?.();
  const tab = layouts.value.find((tab) => tab.id === activeTab.value);
  const left = tab?.columns[index];
  const right = tab?.columns[index + 1];
  const handle = event.currentTarget as HTMLElement;
  const pairWidth =
    (handle.previousElementSibling?.getBoundingClientRect().width ?? 0) +
    (handle.nextElementSibling?.getBoundingClientRect().width ?? 0);
  if (!tab || !left || !right || pairWidth <= 0) return;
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
  const finish = (commit: boolean) => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
    splitting.value = false;
    cancelSplit = undefined;
    if (!commit) [left.weight, right.weight] = weights;
    else if (configurable.value && layouts.value.includes(tab)) {
      try {
        detailLayoutStore.persistWeights();
      } catch (error) {
        [left.weight, right.weight] = weights;
        reportError(error, t("保存详情布局失败"));
      }
    }
  };
  const onUp = (next: PointerEvent) => {
    if (next.pointerId === event.pointerId) finish(true);
  };
  const onCancel = (next: PointerEvent) => {
    if (next.pointerId === event.pointerId) finish(false);
  };
  cancelSplit = () => finish(false);
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
}
watch([activeTab, layouts], () => cancelSplit?.());

// ---------- summary ----------

const methodClass = computed(() => {
  const method = detail.value?.request.method.toUpperCase();
  switch (method) {
    case "GET":
      return "m-get";
    case "POST":
      return "m-post";
    case "PUT":
      return "m-put";
    case "PATCH":
      return "m-patch";
    case "DELETE":
      return "m-delete";
    default:
      return "m-other";
  }
});

const outcomeLabels: Record<string, string> = {
  in_progress: t("进行中"),
  success: t("成功"),
  failed: t("失败"),
  tunneled: t("隧道"),
};

function outcomeLabel(outcome: string): string {
  if (stale.value) return t("已失效");
  return outcomeLabels[outcome] ?? outcome;
}

function statusClass(status: number): string {
  if (status >= 200 && status < 300) return "s-2xx";
  if (status >= 300 && status < 400) return "s-3xx";
  if (status >= 400 && status < 500) return "s-4xx";
  if (status >= 500) return "s-5xx";
  return "s-other";
}

const urlSegments = computed<UrlSegment[]>(() => {
  const uri = detail.value?.request.uri;
  if (!uri) return [];
  return buildUrlSegments(uri);
});

// ---------- copy ----------

function replayCurrent(): void {
  if (detail.value) openReplay(prefillFromLog(detail.value));
}

const copiedKey = ref<string | null>(null);
let copiedTimer: number | undefined;

async function copyText(key: string, text: string): Promise<void> {
  try {
    await writeClipboardText(text);
    copiedKey.value = key;
    if (copiedTimer !== undefined) window.clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => (copiedKey.value = null), 1200);
  } catch {
    appStore.toast(t("复制失败"), "error");
  }
}

function openCopyMenu(event: MouseEvent): void {
  if (!detail.value) return;
  const current = detail.value;
  const items = [
    {
      label: t("复制 URL"),
      icon: Io5Copy,
      action: () => void copyText("url", current.request.uri),
    },
  ];
  if (props.breakpointId === undefined) {
    items.push({
      label: t("复制完整 cURL"),
      icon: Io5Copy,
      action: () => void copyText("curl", fullCurl(current)),
    });
  }
  openDropdownMenu(event.currentTarget as HTMLElement, items);
}

// ---------- query params ----------

interface QueryParam {
  name: string;
  value: string;
}

const queryParams = computed<QueryParam[]>(() => {
  const uri = detail.value?.request.uri;
  if (!uri) return [];
  if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(uri)) return [];
  try {
    const url = new URL(uri);
    const params: QueryParam[] = [];
    url.searchParams.forEach((value, name) => params.push({ name, value }));
    return params;
  } catch {
    return [];
  }
});

// ---------- modifications ----------

const modificationKindLabels: Record<string, string> = {
  method_set: t("设置 Method"),
  uri_set: t("设置 URI"),
  status_set: t("设置状态码"),
  header_append: t("追加头"),
  header_set: t("设置头"),
  header_remove: t("删除头"),
  body_replace_string: t("替换 Body 为字符串"),
  body_replace_asset: t("替换 Body 为 Asset"),
  tag_set: t("设置 Tag"),
  snapshot: t("快照"),
};

function modificationLabel(mod: Modification): string {
  return modificationKindLabels[mod.kind] ?? mod.kind;
}

function modificationDetail(mod: Modification): string {
  switch (mod.kind) {
    case "method_set":
      return mod.method;
    case "uri_set":
      return mod.uri;
    case "status_set":
      return String(mod.status);
    case "header_append":
    case "header_set":
      return `${mod.name}: ${mod.value}`;
    case "header_remove":
      return mod.values.length > 0
        ? t("{name}（原值：{values}）", { name: mod.name, values: mod.values.join(", ") })
        : mod.name;
    case "body_replace_string":
      return mod.content;
    case "body_replace_asset":
      return mod.asset_id;
    case "tag_set":
      return `${mod.key}: ${mod.value}`;
    case "snapshot": {
      const sides = [mod.request !== null && t("请求"), mod.response !== null && t("响应")]
        .filter(Boolean)
        .join(" + ");
      return sides;
    }
    default:
      return "";
  }
}

const MOD_DETAIL_LIMIT = 200;

interface ModRow {
  mod: Modification;
  text: string;
  truncated: boolean;
}

function modificationRows(execution: InterceptorExecution): ModRow[] {
  return execution.modifications.map((mod) => {
    const full = modificationDetail(mod);
    const truncated = full.length > MOD_DETAIL_LIMIT;
    return {
      mod,
      text: truncated ? `${full.slice(0, MOD_DETAIL_LIMIT)}…` : full,
      truncated,
    };
  });
}

function openModDetail(execution: InterceptorExecution, index: number, row: ModRow): void {
  if (!row.truncated || !detail.value) return;
  openModificationValue(
    `${detail.value.session_id}-${detail.value.id}-${execution.execution_id}-${index}`,
    `${scriptTitle(execution)} · ${modificationLabel(row.mod)}`,
    modificationDetail(row.mod),
  );
}

async function openExecution(execution: InterceptorExecution): Promise<void> {
  if (!detail.value) return;
  const { session_id: sessionId, id } = detail.value;
  try {
    const { content } = await backend.getInterceptorContent(sessionId, id, execution.execution_id);
    openReadonlyViewer(
      `script-snapshot-${sessionId}-${id}-${execution.execution_id}`,
      t("{name} — 历史脚本", { name: scriptTitle(execution) }),
      content,
      "lua",
    );
  } catch (error) {
    reportError(error, t("加载历史脚本失败"));
  }
}

function openSnapshot(execution: InterceptorExecution): void {
  if (!detail.value || !execution.has_snapshot) return;
  openInterceptorSnapshot(detail.value.session_id, detail.value.id, execution);
}

function selectedTextWithin(element: HTMLElement): string {
  const selection = typeof window.getSelection === "function" ? window.getSelection() : null;
  const ranges = Array.from({ length: selection?.rangeCount ?? 0 }, (_, index) =>
    selection!.getRangeAt(index),
  )
    .filter(
      (range) =>
        !range.collapsed &&
        element.contains(range.startContainer) &&
        element.contains(range.endContainer),
    )
    .sort((a, b) => a.compareBoundaryPoints(Range.START_TO_START, b));
  // Capture the selection before the menu takes focus.
  return ranges.map((range) => range.toString()).join("\n");
}

const addingCustomColumn = ref(false);
const canAddCustomColumn = computed(
  () =>
    props.breakpointId === undefined &&
    detail.value?.session_id != null &&
    typeof backend.replaceSessionView === "function" &&
    typeof backend.createColumnScript === "function",
);

async function addDetailColumn(target: CustomColumnTarget): Promise<void> {
  const sessionId = detail.value?.session_id;
  if (sessionId == null || addingCustomColumn.value || !canAddCustomColumn.value) return;
  addingCustomColumn.value = true;
  try {
    const result = await addCustomColumn(backend, {
      sessionId,
      target,
      confirmOverwrite: (conflict) => confirmColumnScriptOverwrite(conflict),
    });
    if (result.status === "cancelled") return;
    if (result.status === "exists") {
      appStore.toast(t("该自定义列已存在：{name}", { name: result.scriptName }), "info");
      return;
    }
    appStore.toast(t("已添加自定义列：{name}", { name: result.scriptName }), "success");
  } catch (error) {
    reportError(error, t("添加自定义列失败"));
  } finally {
    addingCustomColumn.value = false;
  }
}

function detailFieldContextMenu(event: MouseEvent, target: CustomColumnTarget): void {
  const row = event.currentTarget as HTMLElement;
  const text = selectedTextWithin(row);
  const items: MenuItem[] = [
    {
      label: t("编解码"),
      children: [
        {
          label: t("编码base64"),
          disabled: !text,
          action: () => openBase64({ text, action: "encode" }),
        },
        {
          label: t("尝试base64解码"),
          disabled: !text,
          action: () => openBase64({ text, action: "decode" }),
        },
      ],
    },
  ];
  if (canAddCustomColumn.value) {
    items.push({
      label: t("添加为自定义列"),
      dividerBefore: true,
      action: () => void addDetailColumn(target),
    });
  }
  openContextMenu(event, items);
}

function headerCount(headers: HeaderItem[]): string {
  return headers.length > 0 ? String(headers.length) : "";
}
</script>

<template>
  <div class="log-detail">
    <!-- loading / error states -->
    <div v-if="loading && !detail" class="state-hint">{{ t("加载中…") }}</div>
    <div v-else-if="loadError && !detail" class="state-hint state-error">
      <Io5Warning :size="22" />
      <p>{{ t("加载失败：{error}", { error: loadError }) }}</p>
      <button class="btn" @click="load()">{{ t("重试") }}</button>
    </div>

    <template v-else-if="detail">
      <!-- 固定摘要栏 -->
      <header class="summary">
        <div class="summary-line">
          <span>{{ detail.request.version }}</span>
          <span class="outcome-chip" :class="stale ? 'o-stale' : 'o-' + detail.outcome">
            <span class="o-dot" />{{ outcomeLabel(detail.outcome) }}
          </span>
          <span class="method-chip" :class="methodClass">{{ detail.request.method }}</span>
          <span
            v-if="detail.response"
            class="status-chip mono"
            :class="statusClass(detail.response.status)"
          >
            {{ detail.response.status }} {{ detail.response.status_text }}
          </span>
          <span class="meta-item">
            <span class="meta-label">{{ t("来源") }}</span
            >{{ detail.source_addr ?? t("未知") }}
          </span>
          <span class="meta-item">
            <span class="meta-label">{{ t("阶段") }}</span
            >{{ detail.stage }}
          </span>
          <span v-if="loading" class="refreshing text-faint">{{ t("刷新中…") }}</span>
          <span class="summary-spacer" />
          <button
            v-if="backend.replay && !isWebSocket"
            class="btn icon"
            :title="t('重放此请求')"
            @click="replayCurrent"
          >
            <BsFillSendFill :size="14" />
          </button>
          <button
            v-if="!isWebSocket"
            class="btn icon copy-menu-button"
            :title="t('复制')"
            @click="openCopyMenu"
          >
            <Io5Checkmark
              v-if="copiedKey === 'url' || copiedKey === 'curl'"
              :size="14"
              class="text-success"
            />
            <Io5Copy v-else :size="14" />
            <Io5ChevronDown :size="10" />
          </button>
        </div>
        <SegmentedUrl :segments="urlSegments" :title="detail.request.uri" />
        <!-- 错误横幅 -->
        <div v-if="detail.error" class="error-banner">
          <Io5Warning :size="14" class="error-icon" />
          <div class="error-body">
            <div class="error-head mono">{{ detail.error.stage }} · {{ detail.error.kind }}</div>
            <div class="error-message mono">{{ detail.error.message }}</div>
          </div>
        </div>
      </header>
      <WebSocketDetail
        v-if="isWebSocket && hasWebSocketApi"
        :key="`${detail.session_id}-${detail.id}`"
        :detail="detail"
        :active="active"
      />
      <div v-else-if="isWebSocket" class="state-hint">
        {{ t("当前接口不支持读取 WebSocket 消息") }}
      </div>
      <section v-if="!isWebSocket && breakpoint" class="breakpoint-panel">
        <div class="breakpoint-actions">
          <span class="breakpoint-state">
            {{
              t("断点等待中 · {name} · 剩余 {time}", {
                name: breakpoint.display_name ?? breakpoint.interceptor_name,
                time: remainingLabel(),
              })
            }}
          </span>
          <span class="summary-spacer" />
          <input
            v-model.number="extensionSeconds"
            class="input extension-input mono"
            type="number"
            min="0"
            step="1"
            :aria-label="t('延长秒数')"
          />
          <span class="extension-unit">{{ t("秒") }}</span>
          <button class="btn" :disabled="extending" @click="extendBreakpoint">
            {{ extending ? t("延长中…") : t("延长") }}
          </button>
          <button class="btn" @click="scriptPanelOpen = !scriptPanelOpen">
            {{ scriptPanelOpen ? t("收起临时脚本") : t("执行临时脚本") }}
          </button>
          <button class="btn primary" :disabled="releasing" @click="releaseBreakpoint">
            {{ releasing ? t("放行中…") : t("放行") }}
          </button>
        </div>
        <div v-if="scriptPanelOpen" class="temporary-script">
          <div class="temporary-editor">
            <MonacoEditor v-model="temporaryScript" language="lua" />
          </div>
          <div class="temporary-footer">
            <span>{{ t("能力与当前阶段一致；临时脚本中不可再次调用 breakpoint()") }}</span>
            <button class="btn primary" :disabled="executingScript" @click="executeTemporaryScript">
              {{ executingScript ? t("执行中…") : t("应用修改（保持断点）") }}
            </button>
          </div>
        </div>
      </section>

      <!-- Configuration-driven HTTP tabs; WebSocket remains separate. -->
      <nav
        v-if="!isWebSocket"
        class="tab-bar"
        :class="{ editing }"
        @pointerdown.capture="resetClick"
        @click.capture="suppressClick"
      >
        <div
          ref="tabBar"
          class="tab-list"
          data-drag-scope
          data-drag-axis="x"
          @scroll="closeTabPopover"
        >
          <button
            v-for="(tab, index) in tabs"
            :key="tab.id"
            class="tab-btn"
            :class="{
              active: activeTab === tab.id,
              paused: hoveredTabId === tab.id || isDragSource(draft, index),
              'detail-drag-source': isDragSource(draft, index),
            }"
            :data-tab-id="tab.id"
            :data-drag-index="index"
            :disabled="tab.disabled"
            @click="selectTab(tab.id)"
            @pointerdown="startTabDrag($event, index)"
            @mouseenter="hoverTab($event, tab.id)"
            @mouseleave="leaveTab"
          >
            <span class="tab-name">{{ tab.label }}</span
            ><span v-if="tab.count" class="tab-count">{{ tab.count }}</span>
          </button>
          <button
            v-if="editing"
            class="btn icon"
            :title="t('添加 Tab')"
            :aria-label="t('添加 Tab')"
            @click="addTab"
          >
            <Io5Add :size="14" />
          </button>
        </div>
        <span class="summary-spacer" />
        <button
          v-if="canEdit"
          class="btn icon"
          :title="editing ? t('保存详情布局') : t('配置详情布局')"
          :aria-label="editing ? t('保存详情布局') : t('配置详情布局')"
          @click="editing ? saveLayout() : beginEditing()"
        >
          <Io5Checkmark v-if="editing" :size="14" />
          <Io5OptionsOutline v-else :size="14" />
        </button>
        <button
          v-if="editing"
          class="btn icon"
          :title="t('丢弃详情布局更改')"
          :aria-label="t('丢弃详情布局更改')"
          @click="discardLayout"
        >
          <Io5Close :size="14" />
        </button>
      </nav>
      <div
        v-if="editing && hoveredTab"
        ref="tabPopover"
        class="tab-popover"
        :style="popoverPosition"
        role="dialog"
        :aria-label="t('Tab 名称')"
        @mouseenter="popupHovered = true"
        @mouseleave="
          popupHovered = false;
          schedulePopoverClose();
        "
        @focusin="popupFocused = true"
        @focusout="focusPopover"
      >
        <input
          ref="tabNameInput"
          v-model="hoveredTab.name"
          class="input"
          :aria-label="t('Tab 名称')"
        />
        <button
          class="btn icon danger"
          :disabled="draft.length <= 1"
          :title="t('删除 Tab')"
          :aria-label="t('删除 Tab')"
          @click="removeTab(hoveredTab.id)"
        >
          <Io5Trash :size="14" />
        </button>
      </div>
      <DetailLayoutEditor v-if="editing && editableTab" :key="editableTab.id" :tab="editableTab" />
      <div v-else-if="!isWebSocket" class="detail-columns" :class="{ splitting }">
        <template v-if="currentTab">
          <template v-for="(column, index) in currentTab.columns" :key="column.id">
            <div class="detail-column" :style="{ flex: column.weight }">
              <div v-if="column.kind === 'request-meta'" class="pane-top">
                <section v-if="queryParams.length > 0" class="card">
                  <div class="card-title">
                    {{ t("Query 参数") }}
                    <span class="count-badge">{{ queryParams.length }}</span>
                  </div>
                  <table class="kv-table">
                    <tbody>
                      <tr
                        v-for="(p, i) in queryParams"
                        :key="i"
                        @contextmenu="
                          detailFieldContextMenu($event, { kind: 'query', name: p.name })
                        "
                      >
                        <td class="mono kv-name">{{ p.name }}</td>
                        <td class="mono kv-value">{{ p.value }}</td>
                      </tr>
                    </tbody>
                  </table>
                </section>

                <section class="card">
                  <div class="card-title">
                    {{ t("请求头") }}
                    <span class="count-badge">{{ headerCount(detail.request.headers) }}</span>
                  </div>
                  <table v-if="detail.request.headers.length > 0" class="kv-table">
                    <tbody>
                      <tr
                        v-for="(h, i) in detail.request.headers"
                        :key="i"
                        @contextmenu="
                          detailFieldContextMenu($event, {
                            kind: 'header',
                            side: 'request',
                            name: h.name,
                          })
                        "
                      >
                        <td class="mono kv-name">{{ h.name }}</td>
                        <td class="mono kv-value">{{ h.value }}</td>
                      </tr>
                    </tbody>
                  </table>
                  <div v-else class="empty-hint">{{ t("无请求头") }}</div>
                </section>
              </div>
              <BodyViewer
                v-else-if="column.kind === 'request-body'"
                :label="t('请求体')"
                :body="detail.request.body"
                :headers="detail.request.headers"
                side="request"
                :target="bodyTarget"
                :revision="bodyRevision"
                :add-custom-column="canAddCustomColumn ? addDetailColumn : undefined"
              />
              <div v-else-if="column.kind === 'response-headers'" class="pane-top">
                <template v-if="detail.response">
                  <section class="card">
                    <div class="card-title">
                      {{ t("响应头") }}
                      <span class="count-badge">{{ headerCount(detail.response.headers) }}</span>
                      <span class="card-title-extra mono">{{ detail.response.version }}</span>
                    </div>
                    <table v-if="detail.response.headers.length > 0" class="kv-table">
                      <tbody>
                        <tr
                          v-for="(h, i) in detail.response.headers"
                          :key="i"
                          @contextmenu="
                            detailFieldContextMenu($event, {
                              kind: 'header',
                              side: 'response',
                              name: h.name,
                            })
                          "
                        >
                          <td class="mono kv-name">{{ h.name }}</td>
                          <td class="mono kv-value">{{ h.value }}</td>
                        </tr>
                      </tbody>
                    </table>
                    <div v-else class="empty-hint">{{ t("无响应头") }}</div>
                  </section>
                </template>
                <div v-else class="empty-hint">{{ t("暂无响应") }}</div>
              </div>
              <template v-else-if="column.kind === 'response-body'">
                <BodyViewer
                  v-if="detail.response"
                  :label="t('响应体')"
                  :body="detail.response.body"
                  :headers="detail.response.headers"
                  side="response"
                  :target="bodyTarget"
                  :revision="bodyRevision"
                  :add-custom-column="canAddCustomColumn ? addDetailColumn : undefined"
                />
                <div v-else class="empty-hint">{{ t("暂无响应") }}</div>
              </template>
              <div v-else-if="column.kind === 'interceptors'" class="pane-top">
                <section
                  v-for="group in interceptorGroups"
                  :key="group.title"
                  class="execution-section"
                >
                  <div class="execution-section-title">{{ t(group.title) }}</div>
                  <article
                    v-for="execution in group.executions"
                    :key="execution.execution_id"
                    class="card execution-card"
                  >
                    <div class="execution-head">
                      <span class="execution-order">#{{ execution.position + 1 }}</span>
                      <span class="execution-name mono" :title="scriptTitle(execution)">{{
                        scriptLabel(execution)
                      }}</span>
                      <span v-if="execution.origin === 'temporary'" class="execution-origin">{{
                        t("临时")
                      }}</span>
                      <span v-else-if="!execution.completed" class="execution-origin waiting">{{
                        t("暂停中")
                      }}</span>
                      <span class="execution-hash mono">{{
                        execution.script_hash.slice(0, 12)
                      }}</span>
                      <span class="execution-actions">
                        <button class="execution-open" @click="openExecution(execution)">
                          {{ t("查看历史脚本") }}
                        </button>
                        <button
                          v-if="execution.has_snapshot"
                          class="execution-open"
                          @click="openSnapshot(execution)"
                        >
                          {{ t("查看进入拦截器前的快照") }}
                        </button>
                      </span>
                    </div>
                    <div v-if="execution.error" class="execution-error mono">
                      {{ execution.error }}
                    </div>
                    <div v-if="execution.modifications.length === 0" class="execution-no-change">
                      {{ t("已执行，未产生修改") }}
                    </div>
                    <ul v-else class="mod-list">
                      <li v-for="(row, i) in modificationRows(execution)" :key="i" class="mod-item">
                        <span class="mod-badge">{{ modificationLabel(row.mod) }}</span>
                        <span
                          class="mod-detail mono"
                          :class="{ clickable: row.truncated }"
                          :title="row.truncated ? t('点击查看完整内容') : undefined"
                          @click="openModDetail(execution, i, row)"
                          >{{ row.text }}</span
                        >
                      </li>
                    </ul>
                  </article>
                </section>
                <div v-if="interceptorCount === 0" class="empty-hint">
                  {{ t("无拦截器执行记录") }}
                </div>
              </div>
              <CustomDetailColumn
                v-else-if="column.kind === 'script' || column.kind === 'groups'"
                :column="column"
                :session-id="detail.session_id"
                :log-id="detail.id"
                :updated-at="detail.updated_at"
              />
            </div>
            <div
              v-if="index < currentTab.columns.length - 1"
              class="splitter"
              role="separator"
              aria-orientation="vertical"
              :title="t('拖动调整区域大小')"
              @pointerdown="startSplit($event, index)"
            />
          </template>
          <div v-if="currentTab.columns.length === 0" class="empty-hint">
            {{ t("此 Tab 暂无列，请添加内容") }}
          </div>
        </template>
        <div v-else class="empty-hint">{{ t("暂无详情 Tab，请配置布局") }}</div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.log-detail {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  user-select: text;
}

.state-hint {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-2);
  color: var(--text-faint);
}

.state-error {
  color: var(--danger);
}

.state-error p {
  margin: 0;
  color: var(--text-secondary);
  font-size: 12px;
  word-break: break-all;
  padding: 0 16px;
}

/* ---------- 摘要栏 ---------- */

.summary {
  flex: none;
  padding: 6px 10px 6px;
  background: var(--bg-panel);
}

.summary-line {
  display: flex;
  align-items: center;
  gap: 8px;
}

.summary-spacer {
  flex: 1;
}

.refreshing {
  font-size: 11px;
}

.method-chip {
  padding: 0 6px;
  border-radius: 8px;
  font-size: 10px;
  font-weight: 700;
  height: 16px;
  color: #fff;
}

.m-get {
  background: var(--success);
}

.m-post {
  background: var(--accent);
}

.m-put {
  background: var(--warning);
}

.m-patch {
  background: #8b5cf6;
}

.m-delete {
  background: var(--danger);
}

.m-other {
  background: var(--text-faint);
}

.status-chip {
  font-size: 10px;
  font-weight: 700;
}

.s-2xx {
  color: var(--success);
}

.s-3xx {
  color: var(--accent);
}

.s-4xx {
  color: var(--warning);
}

.s-5xx {
  color: var(--danger);
}

.s-other {
  color: var(--text-secondary);
}

.outcome-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 10px;
  padding: 2px 6px;
  border-radius: 10px;
  height: 16px;
  background: var(--bg-active);
  color: var(--text-secondary);
}

.o-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-faint);
}

.o-in_progress {
  color: var(--warning);
}

.o-in_progress .o-dot {
  background: var(--warning);
}

.o-success {
  color: var(--success);
}

.o-success .o-dot {
  background: var(--success);
}

.o-failed {
  color: var(--danger);
}

.o-failed .o-dot {
  background: var(--danger);
}

.o-stale {
  color: var(--text-faint);
}

.o-stale .o-dot {
  background: var(--text-faint);
}

.meta-item {
  font-size: 11px;
  color: var(--text);
  font-family: var(--font-mono);
}

.meta-label {
  color: var(--text-faint);
  font-family: var(--font-ui);
  margin-right: 6px;
}

/* ---------- 错误横幅 ---------- */

.error-banner {
  flex: none;
  display: flex;
  gap: 8px;
  margin: 8px 0;
  padding: 8px 10px;
  border: 1px solid var(--danger);
  border-radius: var(--radius-md);
  background: rgba(227, 77, 89, 0.07);
}

.error-icon {
  color: var(--danger);
  flex: none;
  margin-top: 2px;
}

.error-body {
  min-width: 0;
}

.error-head {
  font-size: 11px;
  font-weight: 600;
  color: var(--danger);
}

.error-message {
  font-size: 11px;
  word-break: break-all;
  color: var(--text);
  margin-top: 2px;
}

/* ---------- Tab 栏 ---------- */

.breakpoint-panel {
  flex: none;
  background: color-mix(in srgb, var(--warning) 8%, var(--bg-panel));
}

.breakpoint-actions {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 8px 10px;
}

.breakpoint-state {
  color: var(--warning);
  font-size: 11px;
  font-weight: 600;
}

.extension-input {
  width: 68px;
  padding: 4px 7px;
}

.extension-unit,
.temporary-footer {
  color: var(--text-faint);
  font-size: 10px;
}

.temporary-script {
  height: 210px;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--border);
  background: var(--bg-panel);
}

.temporary-editor {
  flex: 1;
  min-height: 0;
  display: flex;
}

.temporary-footer {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border-top: 1px solid var(--border);
}

.temporary-footer span {
  flex: 1;
}

.tab-bar {
  flex: none;
  display: flex;
  gap: 2px;
  padding: 0 4px 0;
  border-bottom: 1px solid var(--border);
  border-top: 1px solid var(--border);
}

.tab-btn {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 4px 16px 5px;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 12px;
  cursor: pointer;
  border-radius: 6px 6px 0 0;
}

.tab-btn:hover:not(:disabled):not(.active) {
  color: var(--text);
  background: var(--bg-hover);
}

.tab-btn.active {
  color: var(--accent);
  font-weight: 600;
  background: var(--bg-selected);
}

.tab-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.tab-list {
  min-width: 0;
  display: flex;
  overflow-x: auto;
  scrollbar-width: none;
}
.tab-list > .btn.icon {
  flex: none;
  align-self: center;
}
.tab-btn {
  flex: none;
}
.editing .tab-btn {
  cursor: grab;
  touch-action: none;
}
.editing .tab-name {
  display: inline-block;
  animation: tab-wiggle 0.28s ease-in-out infinite alternate;
}
.editing .tab-btn:nth-child(even) .tab-name {
  animation-delay: -0.14s;
}
.editing .tab-btn:hover .tab-name,
.editing .tab-btn.paused .tab-name {
  animation-play-state: paused;
}
@keyframes tab-wiggle {
  from {
    transform: rotate(-1.5deg);
  }
  to {
    transform: rotate(1.5deg);
  }
}
@media (prefers-reduced-motion: reduce) {
  .editing .tab-name {
    animation: none;
  }
}
.tab-popover {
  position: fixed;
  z-index: 100006;
  display: flex;
  gap: 6px;
  align-items: center;
  width: 260px;
  padding: 8px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  background: var(--bg-elevated);
  box-shadow: var(--shadow-popup);
  transform: translateY(-100%);
}
.tab-popover .input {
  flex: 1;
  min-width: 0;
}

.tab-count {
  font-size: 10px;
  padding: 0 5px;
  border-radius: 8px;
  background: var(--bg-active);
}

.tab-bar > .btn.icon {
  align-self: center;
  margin-right: 4px;
}

/* ---------- Tab 页：信息区 + 分隔条 + Body ---------- */

.detail-columns {
  flex: 1;
  min-height: 0;
  display: flex;
  padding: 10px;
  overflow-x: auto;
  overflow-y: hidden;
}
.detail-columns.splitting {
  user-select: none;
}
.detail-column {
  min-width: 120px;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.detail-column > .empty-hint {
  flex: 1;
  display: grid;
  place-items: center;
  padding: 0;
}

.pane-top {
  flex: 1;
  min-width: 0;
  min-height: 0;
  /* 滚动条浮于内容之上，不额外占用布局宽度 */
  overflow-y: overlay;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.splitter {
  flex: none;
  width: 8px;
  margin: 0 1px;
  cursor: col-resize;
  position: relative;
  touch-action: none;
}

.splitter::after {
  content: "";
  position: absolute;
  top: 40%;
  bottom: 40%;
  left: 3px;
  width: 2px;
  border-radius: 1px;
  background: var(--border-strong);
  transition: background 0.12s;
}

.splitter:hover::after,
.detail-columns.splitting .splitter::after {
  background: var(--accent);
}

/* 卡片 / 键值表基础样式在 base.css；这里只补详情页特有的布局。 */
.pane-top .card {
  flex: none;
}

.pane-top .card-title {
  position: sticky;
  top: 0;
  z-index: 1;
}

/* ---------- 拦截器执行记录 ---------- */

.execution-section {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.execution-section-title {
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 600;
}

.execution-card {
  overflow: visible;
}

.execution-head {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 9px;
  border: 0;
  border-bottom: 1px solid var(--border);
  border-radius: var(--radius-md) var(--radius-md) 0 0;
  background: var(--bg-app);
  color: var(--text);
  text-align: left;
}

.execution-order {
  color: var(--accent);
  font-size: 10px;
  font-weight: 700;
}

.execution-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 600;
}

.execution-hash {
  flex: none;
  color: var(--text-faint);
  font-size: 10px;
}

.execution-origin {
  flex: none;
  border-radius: 7px;
  padding: 1px 6px;
  background: color-mix(in srgb, var(--accent) 12%, transparent);
  color: var(--accent);
  font-size: 9px;
}

.execution-origin.waiting {
  background: color-mix(in srgb, var(--warning) 12%, transparent);
  color: var(--warning);
}

.execution-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-left: auto;
}

.execution-open {
  border: 0;
  padding: 0;
  background: transparent;
  color: var(--accent);
  cursor: pointer;
  font-size: 10px;
}

.execution-open:hover {
  text-decoration: underline;
}

.execution-error {
  padding: 7px 10px;
  border-bottom: 1px solid color-mix(in srgb, var(--danger) 28%, var(--border));
  background: color-mix(in srgb, var(--danger) 7%, transparent);
  color: var(--danger);
  font-size: 10px;
  word-break: break-all;
}

.execution-no-change {
  padding: 9px 10px;
  color: var(--text-faint);
  font-size: 11px;
}

.mod-list {
  list-style: none;
  margin: 0;
  padding: 6px 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.mod-item {
  display: flex;
  align-items: baseline;
  gap: 8px;
  font-size: 11px;
}

.mod-badge {
  flex: none;
  font-size: 10px;
  padding: 1px 7px;
  border-radius: 8px;
  background: rgba(51, 112, 255, 0.12);
  color: var(--accent);
}

.mod-detail {
  word-break: break-all;
  color: var(--text-secondary);
}

.mod-detail.clickable {
  cursor: pointer;
}

.mod-detail.clickable:hover {
  color: var(--accent);
}
</style>
