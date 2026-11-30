<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch, watchEffect } from "vue";
import { useBackend } from "../api";
import { t } from "../i18n";
import type { CachedLogRow, LogsStore } from "../stores/logs";
import { sessionsStore } from "../stores/sessions";
import { proxyStore } from "../stores/proxy";
import { appStore, reportError } from "../stores/app";
import { openContextMenu, openMenuAt, confirmDialog, type MenuItem } from "../stores/dialog";
import { openColumnManager, openLogDetail } from "../windows/launcher";
import LogDetailWindow from "../windows/LogDetailWindow.vue";
import CellContentPopup from "./CellContentPopup.vue";
import type { Column } from "../api/generated/Column";
import type { HttpApiChange } from "../api/generated/HttpApiChange";
import { resourceKinds, useBackendChanges } from "../utils/api-changes";
import { columnKey } from "../utils/column-key";
import type { Script } from "../api/types";
import { scriptLabel, scriptLabelFor, scriptTitle } from "../utils/script-label";
import { isInactiveInProgress } from "../utils/capture-outcome";
import { copyText as writeClipboardText } from "../utils/clipboard";
import { formatDateTimeWithZone } from "../utils/format";
import { buildSessionShareLinks } from "../utils/session-share";
import {
  anchoredScrollTop,
  clamp,
  columnDragScrollDelta,
  columnInsertionIndex,
  fullyVisibleRowRange,
  moveColumn,
  reconcileUnseenIds,
} from "../utils/log-canvas";
import {
  Io5Checkmark,
  Io5Close,
  Io5CodeSlash,
  Io5Copy,
  Io5Create,
  Io5Link,
  Io5OpenOutline,
  Io5Trash,
} from "vue-icons-plus/io5";
import { FiMaximize } from "vue-icons-plus/fi";

const props = defineProps<{ logs: LogsStore }>();
// 实例由宿主组件（AppMain / AppReadonly）持有；同一实例贯穿本组件生命周期。
const logsStore = props.logs;

const backend = useBackend();
// 分享后端没有 Session 写入接口，表格据此进入只读模式。
const readonly = backend.replaceSessionView === undefined;

// 加载环形进度条：与 spinner 同尺寸（28px）、同配色，半径 12。
const PROGRESS_CIRCUMFERENCE = 2 * Math.PI * 12;
const progressDashOffset = computed(
  () => PROGRESS_CIRCUMFERENCE * (1 - (logsStore.loadProgress ?? 0)),
);

const ROW_HEIGHT = 26;
const HEADER_HEIGHT = 28;
const ID_COLUMN_WIDTH = 58;
const ADD_COLUMN_WIDTH = 84;
const MIN_COLUMN_WIDTH = 48;
const SCROLLBAR_SIZE = 8;
const MIN_THUMB_SIZE = 28;
const RESIZE_HIT_WIDTH = 7;

const wrap = ref<HTMLElement | null>(null);
const tableWrap = ref<HTMLElement | null>(null);
const canvas = ref<HTMLCanvasElement | null>(null);
const viewportWidth = ref(0);
const viewportHeight = ref(0);
const scrollTop = ref(0);
const scrollLeft = ref(0);
const hoverHit = ref<HitTarget | null>(null);
const hoveredRow = computed(() => {
  const hit = hoverHit.value;
  return hit?.type === "row" ? hit.rowIndex : null;
});
let pointerPosition: Pick<MouseEvent, "clientX" | "clientY"> | null = null;
const unseenIds = ref<Set<number>>(new Set());
const following = ref(true);
const cellPopup = ref<{ text: string; x: number; y: number } | null>(null);
watch(
  () => logsStore.sessionId,
  () => (cellPopup.value = null),
);

/**
 * Local width overrides (layout index → px), separate from shared content keys. 有 Session 写入接口时
 * 松手后写回视图；只读分享页没有写入接口，覆盖只保留在当前页面内存里。
 */
const widthOverrides = ref<Record<number, number>>({});
watch(
  [() => logsStore.sessionId, () => JSON.stringify(logsStore.columns)],
  () => {
    widthOverrides.value = {};
  },
  { flush: "sync" },
);

const columnScripts = ref<Script[]>([]);

/** Keep stable keys separate from labels derived from script metadata. */
type TableColumn = Column & { key: string; name: string };

const columns = computed<TableColumn[]>(() =>
  logsStore.columns.map((column) => {
    const key = columnKey(column);
    const name =
      column.kind === "script"
        ? scriptLabelFor(columnScripts.value, column.script_name)
        : column.kind;
    return { ...column, key, name };
  }),
);

const headerTitle = computed(() => {
  const hit = hoverHit.value;
  if (hit?.type !== "header-column") return undefined;
  const column = columns.value[hit.index];
  if (column?.kind !== "script") return undefined;
  const script = columnScripts.value.find((item) => item.name === column.script_name);
  return script ? scriptTitle(script) : column.script_name;
});

function columnWidth(index: number): number {
  const override = widthOverrides.value[index];
  if (override !== undefined) return override;
  const w = columns.value[index]?.width;
  return w && w > 0 ? w : 160;
}

const totalWidth = computed(() =>
  columns.value.reduce(
    (sum, _, i) => sum + columnWidth(i),
    ID_COLUMN_WIDTH + (readonly ? 0 : ADD_COLUMN_WIDTH),
  ),
);

const rowIds = computed(() => logsStore.sortedIds);

interface CanvasLayout {
  bodyWidth: number;
  bodyHeight: number;
  horizontal: boolean;
  vertical: boolean;
  maxScrollLeft: number;
  maxScrollTop: number;
}

const layout = computed<CanvasLayout>(() => {
  const width = viewportWidth.value;
  const height = viewportHeight.value;
  const contentHeight = rowIds.value.length * ROW_HEIGHT;
  let horizontal = false;
  let vertical = false;
  for (let i = 0; i < 2; i += 1) {
    const bodyWidth = Math.max(0, width - (vertical ? SCROLLBAR_SIZE : 0));
    const bodyHeight = Math.max(0, height - HEADER_HEIGHT - (horizontal ? SCROLLBAR_SIZE : 0));
    horizontal = totalWidth.value > bodyWidth;
    vertical = contentHeight > bodyHeight;
  }
  const bodyWidth = Math.max(0, width - (vertical ? SCROLLBAR_SIZE : 0));
  const bodyHeight = Math.max(0, height - HEADER_HEIGHT - (horizontal ? SCROLLBAR_SIZE : 0));
  return {
    bodyWidth,
    bodyHeight,
    horizontal,
    vertical,
    maxScrollLeft: Math.max(0, totalWidth.value - bodyWidth),
    maxScrollTop: Math.max(0, contentHeight - bodyHeight),
  };
});

const visibleIds = computed(() => {
  const start = Math.max(0, Math.floor(scrollTop.value / ROW_HEIGHT));
  const end = Math.min(
    rowIds.value.length,
    Math.ceil((scrollTop.value + layout.value.bodyHeight) / ROW_HEIGHT),
  );
  return rowIds.value.slice(start, end);
});

watch(visibleIds, (ids) => logsStore.setViewportIds(ids), { immediate: true });

function toggleSort(): void {
  logsStore.sortDesc = !logsStore.sortDesc;
}

function openRow(id: number): void {
  const sessionId = logsStore.sessionId;
  if (sessionId === null) return;
  // 再次点击已选中行则关闭底部面板。
  if (panelLogId.value === id) {
    closePanel();
    return;
  }
  openPanel(sessionId, id);
}

// ---------- bottom detail panel ----------

const MIN_PANEL_HEIGHT = 160;
const MIN_TABLE_HEIGHT = 120;

/** 面板按 log id 跟踪，新日志插入导致行位移不影响展示内容。 */
const panelSessionId = ref<number | null>(null);
const panelLogId = ref<number | null>(null);
/** 0 表示尚未初始化，首次打开时按容器高度 40% 计算。 */
const panelHeight = ref(0);
const panelDragging = ref(false);

function closePanel(): void {
  panelSessionId.value = null;
  panelLogId.value = null;
}

function openPanel(sessionId: number, id: number): void {
  panelSessionId.value = sessionId;
  panelLogId.value = id;
  if (panelHeight.value <= 0) {
    panelHeight.value = Math.round((wrap.value?.clientHeight ?? 0) * 0.4);
  }
}

/** 分享链接定位：滚动到目标行（尽量居中）并打开底部详情面板。 */
function focusLog(id: number): boolean {
  const sessionId = logsStore.sessionId;
  if (sessionId === null) return false;
  const index = rowIds.value.indexOf(id);
  if (index < 0) return false;
  const target = index * ROW_HEIGHT - (layout.value.bodyHeight - ROW_HEIGHT) / 2;
  setScrollOffsets(scrollLeft.value, target);
  openPanel(sessionId, id);
  return true;
}

defineExpose({ focusLog });

function openPanelInWindow(): void {
  if (panelSessionId.value === null || panelLogId.value === null) return;
  openLogDetail(panelSessionId.value, panelLogId.value);
  closePanel();
}

watch(() => logsStore.sessionId, closePanel);

function maxPanelHeight(): number {
  const container = wrap.value?.clientHeight ?? 0;
  return Math.max(MIN_PANEL_HEIGHT, container - MIN_TABLE_HEIGHT);
}

function startPanelDrag(event: PointerEvent): void {
  event.preventDefault();
  panelDragging.value = true;
  const startY = event.clientY;
  const startHeight = panelHeight.value;
  const onMove = (e: PointerEvent) => {
    panelHeight.value = clamp(
      startHeight + (startY - e.clientY),
      MIN_PANEL_HEIGHT,
      maxPanelHeight(),
    );
  };
  const onUp = () => {
    panelDragging.value = false;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

async function copyCell(value: string): Promise<void> {
  try {
    await writeClipboardText(value);
    appStore.toast(t("单元格内容已复制"), "success");
  } catch (error) {
    reportError(error, t("复制单元格失败"));
  }
}

function showCellMenu(
  event: MouseEvent,
  value: string | null,
  rowId: number,
  anchor?: { x: number; y: number },
): void {
  const items: MenuItem[] = [];
  if (value !== null) {
    items.push({
      label: t("复制"),
      icon: Io5Copy,
      action: () => void copyCell(value),
    });
    items.push({
      label: t("展示完整内容"),
      icon: FiMaximize,
      action: () => {
        cellPopup.value = {
          text: value,
          x: anchor?.x ?? event.clientX,
          y: anchor?.y ?? event.clientY,
        };
      },
    });
  }
  items.push({
    label: t("复制聚焦到此行的分享链接"),
    icon: Io5Link,
    action: () => void copyFocusedShareLink(rowId),
  });
  openContextMenu(event, items);
}

/** 复制带 `id` 定位参数的分享链接；未分享时先弹窗确认开启分享。 */
async function copyFocusedShareLink(id: number): Promise<void> {
  // 分享页本身即为只读分享，直接基于当前 URL 设置聚焦 id。
  if (readonly) {
    const url = new URL(window.location.href);
    url.searchParams.set("id", String(id));
    try {
      await writeClipboardText(url.toString());
      appStore.toast(t("分享链接已复制"), "success");
    } catch (error) {
      reportError(error, t("复制分享链接失败"));
    }
    return;
  }
  const sessionId = logsStore.sessionId;
  if (sessionId === null) return;
  try {
    const [current, status, addresses] = await Promise.all([
      backend.getSessionShare(sessionId),
      backend.getHttpServiceStatus(),
      backend.listLocalIps?.() ?? [],
    ]);
    if (!status.running) {
      appStore.toast(t("HTTP 服务未运行，无法生成分享链接"), "error");
      return;
    }
    let share = current;
    if (!share.enabled || !share.token) {
      const confirmed = await confirmDialog({
        title: t("开启 Session 分享"),
        message: t("开启后，任何获得链接的人都可以只读查看此会话的抓包内容。"),
        confirmText: t("开启并复制"),
      });
      if (!confirmed) return;
      share = await backend.enableSessionShare(sessionId);
    }
    sessionsStore.updateShare(share);
    const link = share.token
      ? buildSessionShareLinks(addresses, status.port, share.token)[0]
      : undefined;
    if (!link) {
      appStore.toast(t("暂无可用的本机地址，无法生成分享链接"), "error");
      return;
    }
    const url = new URL(link);
    url.searchParams.set("id", String(id));
    await writeClipboardText(url.toString());
    appStore.toast(t("分享链接已复制"), "success");
  } catch (error) {
    reportError(error, t("复制分享链接失败"));
  }
}

// ---------- column menu ----------

interface ColumnChoice {
  title?: string;
  key: string;
  label?: string;
  icon?: unknown;
  defaultWidth: number;
  create: (width: number) => Column;
}

const BUILTIN_COLUMN_CHOICES: ColumnChoice[] = [
  {
    key: "method",
    defaultWidth: 80,
    create: (width) => ({ kind: "method", width }),
  },
  {
    key: "uri",
    defaultWidth: 300,
    create: (width) => ({ kind: "uri", width }),
  },
  {
    key: "code",
    defaultWidth: 50,
    create: (width) => ({ kind: "code", width }),
  },
  {
    key: "source",
    defaultWidth: 130,
    create: (width) => ({ kind: "source", width }),
  },
  {
    key: "stage",
    defaultWidth: 70,
    create: (width) => ({ kind: "stage", width }),
  },
  {
    key: "created_at",
    defaultWidth: 200,
    create: (width) => ({ kind: "created_at", width }),
  },
  {
    key: "updated_at",
    defaultWidth: 200,
    create: (width) => ({ kind: "updated_at", width }),
  },
];

async function refreshColumnScripts(): Promise<void> {
  try {
    columnScripts.value = await backend.listColumnScripts();
  } catch (error) {
    reportError(error, t("加载列脚本失败"));
  }
}

function onScriptChange(change: HttpApiChange): void {
  const resources = resourceKinds(change);
  if (resources.includes("all") || resources.includes("column_scripts"))
    void refreshColumnScripts();
}

async function columnChoices(): Promise<ColumnChoice[]> {
  await refreshColumnScripts();
  return [
    ...BUILTIN_COLUMN_CHOICES,
    ...columnScripts.value.map((script) => ({
      key: `script:${script.name}`,
      label: scriptLabel(script),
      icon: Io5CodeSlash,
      title: scriptTitle(script),
      defaultWidth: 100,
      create: (width: number): Column => ({
        kind: "script",
        script_name: script.name,
        width,
      }),
    })),
  ];
}

async function updateColumns(
  update: (columns: Column[]) => Column[],
  errorMessage: string,
): Promise<void> {
  const sessionId = logsStore.sessionId;
  const replaceView = backend.replaceSessionView;
  if (sessionId === null || !replaceView) return;
  try {
    const view = await backend.getSessionView(sessionId);
    const next = update(view.columns);
    if (next === view.columns) return;
    await replaceView(sessionId, { columns: next });
    if (logsStore.sessionId === sessionId) {
      widthOverrides.value = {};
      await logsStore.syncSessionView({ resources: [{ kind: "session_view" }] });
    }
  } catch (error) {
    reportError(error, errorMessage);
  }
}

function currentChoiceKey(index: number): string {
  return columns.value[index]?.key ?? "";
}

async function showColumnMenu(index: number, x: number, y: number): Promise<void> {
  const choices = await columnChoices();
  const currentKey = currentChoiceKey(index);
  const column = columns.value[index];
  const items: MenuItem[] = [
    ...(column?.kind === "script"
      ? [
          {
            label: t("编辑脚本"),
            icon: Io5Create,
            action: () => openColumnManager(column.script_name, logsStore.sessionId),
          },
        ]
      : []),
    {
      label: t("移除列"),
      icon: Io5Trash,
      danger: true,
      dividerBefore: column?.kind === "script",
      action: () => {
        void updateColumns(
          (viewColumns) => viewColumns.filter((_, itemIndex) => itemIndex !== index),
          t("移除列失败"),
        );
      },
    },
    ...choices.map((choice, choiceIndex) => ({
      label: choice.label ?? choice.key,
      title: choice.title,
      icon: choice.key === currentKey ? Io5Checkmark : choice.icon,
      disabled: choice.key === currentKey,
      dividerBefore: choiceIndex === 0,
      action: () => {
        void updateColumns((viewColumns) => {
          const current = viewColumns[index];
          if (!current) return viewColumns;
          const next = [...viewColumns];
          next[index] = choice.create(current.width);
          return next;
        }, t("更新列失败"));
      },
    })),
  ];
  openMenuAt(x, y, items);
}

async function showAddColumnMenu(x: number, y: number): Promise<void> {
  const choices = await columnChoices();
  openMenuAt(
    x,
    y,
    choices.map((choice) => ({
      label: choice.label ?? choice.key,
      title: choice.title,
      icon: choice.icon,
      action: () => {
        void updateColumns(
          (viewColumns) => [...viewColumns, choice.create(choice.defaultWidth)],
          t("添加列失败"),
        );
      },
    })),
  );
}

// ---------- column resize ----------

function startResize(index: number, event: PointerEvent): void {
  event.preventDefault();
  event.stopPropagation();
  const startX = event.clientX;
  const startWidth = columnWidth(index);
  let width = startWidth;
  const onMove = (e: PointerEvent) => {
    width = Math.max(startWidth + e.clientX - startX, MIN_COLUMN_WIDTH);
    widthOverrides.value = { ...widthOverrides.value, [index]: width };
  };
  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    void persistWidth(index, width);
    window.setTimeout(() => {
      ignoreNextClick = false;
    }, 0);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

async function persistWidth(payloadIndex: number, width: number): Promise<void> {
  const sessionId = logsStore.sessionId;
  const replaceView = backend.replaceSessionView;
  // 没有 Session 写入接口（只读分享页）时，宽度只由 widthOverrides 本地生效。
  if (sessionId === null || !replaceView) return;
  const column = columns.value[payloadIndex];
  if (!column) return;
  try {
    const view = await backend.getSessionView(sessionId);
    const current = view.columns[payloadIndex];
    if (!current) return;
    const next = [...view.columns];
    next[payloadIndex] = { ...current, width };
    await replaceView(sessionId, { columns: next });
  } catch (error) {
    reportError(error, t("保存列宽失败"));
  }
}

function cellClass(index: number, value: string): string {
  const kind = columns.value[index]?.kind;
  if (kind === "code") {
    if (value.startsWith("2")) return "code-2xx";
    if (value.startsWith("3")) return "code-3xx";
    if (value.startsWith("4")) return "code-4xx";
    if (value.startsWith("5")) return "code-5xx";
  }
  return "";
}

function displayCellValue(row: CachedLogRow, index: number): string {
  const rawValue = row.cells.get(columns.value[index]?.key ?? "")?.value ?? "…";
  if (rawValue === "…") return rawValue;
  const kind = columns.value[index]?.kind;
  if (kind === "created_at") return formatDateTimeWithZone(row.created_at);
  if (kind === "updated_at") return formatDateTimeWithZone(row.updated_at);
  return rawValue;
}

function outcomeDotClass(row: CachedLogRow): string {
  const active = proxyStore.isNetlogActive(logsStore.sessionId, row.id);
  if (isInactiveInProgress(row.outcome, active)) return "stale";
  if (active) return "active";
  if (row.outcome === "failed") return "failed";
  return "";
}

type HitTarget =
  | { type: "header-id" }
  | { type: "header-column"; index: number }
  | { type: "header-add" }
  | { type: "resize"; index: number }
  | { type: "row"; rowIndex: number; cellIndex: number | null }
  | { type: "pill" }
  | { type: "vertical-thumb" }
  | { type: "vertical-track" }
  | { type: "horizontal-thumb" }
  | { type: "horizontal-track" };

interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface DragState {
  axis: "x" | "y";
  pointerStart: number;
  scrollStart: number;
  scrollRange: number;
  thumbRange: number;
  pointerId: number;
}

/** 触屏平移滚动：按下后手指拖动直接滚动内容，位移超过阈值才判定为拖拽。 */
interface PanState {
  pointerId: number;
  startX: number;
  startY: number;
  scrollStartLeft: number;
  scrollStartTop: number;
  moved: boolean;
}

const PAN_THRESHOLD = 8;

interface ColumnDragState {
  pointerId: number;
  sessionId: number;
  signature: string;
  from: number;
  insertion: number;
  startX: number;
  offsetX: number;
  x: number;
  y: number;
  active: boolean;
  lastFrame: number | null;
}

interface Palette {
  app: string;
  panel: string;
  elevated: string;
  hover: string;
  selected: string;
  border: string;
  borderStrong: string;
  text: string;
  textSecondary: string;
  textFaint: string;
  accent: string;
  accentText: string;
  success: string;
  warning: string;
  danger: string;
  stripe: string;
  uiFont: string;
  monoFont: string;
}

let resizeObserver: ResizeObserver | null = null;
let themeObserver: MutationObserver | null = null;
let drawFrame: number | undefined;
let pillRect: Rect | null = null;
let dragState: DragState | null = null;
let panState: PanState | null = null;
let columnDrag: ColumnDragState | null = null;
let savingColumnOrder = false;
const columnOrderSignature = computed(() =>
  JSON.stringify(columns.value.map((column) => column.key)),
);
let ignoreNextClick = false;
let suppressColumnClick = false;
let capturedPointerId: number | null = null;
let previousIds = new Set<number>();
let previousSortDesc = logsStore.sortDesc;

function isCurrentColumnDrag(state: ColumnDragState): boolean {
  return logsStore.sessionId === state.sessionId && columnOrderSignature.value === state.signature;
}

function finishColumnDrag(commit = false): void {
  const state = columnDrag;
  if (!state) return;
  const valid = isCurrentColumnDrag(state);
  columnDrag = null;
  capturedPointerId = null;
  if (canvas.value?.hasPointerCapture(state.pointerId)) {
    canvas.value.releasePointerCapture(state.pointerId);
  }
  if (state.active) {
    // Cancellation may happen long before release; retain this until click or a fresh gesture.
    suppressColumnClick = true;
    ignoreNextClick = true;
    window.setTimeout(() => {
      ignoreNextClick = false;
    }, 0);
  }
  if (canvas.value) canvas.value.style.cursor = "default";
  scheduleDraw();
  if (
    !commit ||
    !state.active ||
    !valid ||
    state.insertion === state.from ||
    state.insertion === state.from + 1
  )
    return;
  savingColumnOrder = true;
  void updateColumns((current) => {
    const signature = JSON.stringify(current.map(columnKey));
    if (signature !== state.signature) throw new Error(t("列已变更，请重新拖动"));
    return moveColumn(current, state.from, state.insertion);
  }, t("保存列顺序失败")).finally(() => {
    savingColumnOrder = false;
  });
}

function cancelColumnDrag(event?: PointerEvent): void {
  if (!event || event.pointerId === columnDrag?.pointerId) finishColumnDrag();
}

function onColumnDragKeyDown(event: KeyboardEvent): void {
  if (event.key === "Escape" && columnDrag) {
    event.preventDefault();
    cancelColumnDrag();
  }
}

watch([() => logsStore.sessionId, columnOrderSignature], () => cancelColumnDrag(), {
  flush: "sync",
});

function advanceColumnDrag(timestamp: number): void {
  const state = columnDrag;
  if (!state?.active) return;
  if (!isCurrentColumnDrag(state)) {
    cancelColumnDrag();
    return;
  }
  const elapsed = state.lastFrame === null ? 0 : timestamp - state.lastFrame;
  state.lastFrame = timestamp;
  if (state.y >= 0 && state.y < HEADER_HEIGHT) {
    const delta = columnDragScrollDelta(state.x, layout.value.bodyWidth, elapsed);
    if (delta !== 0) setScrollOffsets(scrollLeft.value + delta, scrollTop.value, false);
  }
  state.insertion = columnInsertionIndex(
    columns.value.map((_, index) => columnWidth(index)),
    state.x + scrollLeft.value - ID_COLUMN_WIDTH,
  );
}

function cssValue(style: CSSStyleDeclaration, name: string): string {
  return style.getPropertyValue(name).trim();
}

function palette(): Palette {
  const style = getComputedStyle(document.documentElement);
  return {
    app: cssValue(style, "--bg-app"),
    panel: cssValue(style, "--bg-panel"),
    elevated: cssValue(style, "--bg-elevated"),
    hover: cssValue(style, "--bg-hover"),
    selected: cssValue(style, "--bg-selected"),
    border: cssValue(style, "--border"),
    borderStrong: cssValue(style, "--border-strong"),
    text: cssValue(style, "--text"),
    textSecondary: cssValue(style, "--text-secondary"),
    textFaint: cssValue(style, "--text-faint"),
    accent: cssValue(style, "--accent"),
    accentText: cssValue(style, "--accent-text"),
    success: cssValue(style, "--success"),
    warning: cssValue(style, "--warning"),
    danger: cssValue(style, "--danger"),
    stripe: cssValue(style, "--stripe"),
    uiFont: cssValue(style, "--font-ui"),
    monoFont: cssValue(style, "--font-mono"),
  };
}

function roundedRect(ctx: CanvasRenderingContext2D, rect: Rect, radius: number): void {
  const r = Math.min(radius, rect.width / 2, rect.height / 2);
  ctx.beginPath();
  ctx.moveTo(rect.x + r, rect.y);
  ctx.arcTo(rect.x + rect.width, rect.y, rect.x + rect.width, rect.y + rect.height, r);
  ctx.arcTo(rect.x + rect.width, rect.y + rect.height, rect.x, rect.y + rect.height, r);
  ctx.arcTo(rect.x, rect.y + rect.height, rect.x, rect.y, r);
  ctx.arcTo(rect.x, rect.y, rect.x + rect.width, rect.y, r);
  ctx.closePath();
}

function pointInRect(x: number, y: number, rect: Rect | null): boolean {
  return (
    !!rect && x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
  );
}

function verticalThumb(targetLayout = layout.value): Rect | null {
  if (!targetLayout.vertical || targetLayout.bodyHeight <= 0) return null;
  const contentHeight = rowIds.value.length * ROW_HEIGHT;
  const height = Math.min(
    targetLayout.bodyHeight,
    Math.max(MIN_THUMB_SIZE, (targetLayout.bodyHeight * targetLayout.bodyHeight) / contentHeight),
  );
  const travel = Math.max(0, targetLayout.bodyHeight - height);
  return {
    x: targetLayout.bodyWidth,
    y:
      HEADER_HEIGHT +
      (targetLayout.maxScrollTop > 0 ? (scrollTop.value / targetLayout.maxScrollTop) * travel : 0),
    width: SCROLLBAR_SIZE,
    height,
  };
}

function horizontalThumb(targetLayout = layout.value): Rect | null {
  if (!targetLayout.horizontal || targetLayout.bodyWidth <= 0) return null;
  const width = Math.min(
    targetLayout.bodyWidth,
    Math.max(MIN_THUMB_SIZE, (targetLayout.bodyWidth * targetLayout.bodyWidth) / totalWidth.value),
  );
  const travel = Math.max(0, targetLayout.bodyWidth - width);
  return {
    x:
      targetLayout.maxScrollLeft > 0 ? (scrollLeft.value / targetLayout.maxScrollLeft) * travel : 0,
    y: HEADER_HEIGHT + targetLayout.bodyHeight,
    width,
    height: SCROLLBAR_SIZE,
  };
}

function setScrollOffsets(left: number, top: number, updateFollowing = true): void {
  const targetLayout = layout.value;
  scrollLeft.value = clamp(left, 0, targetLayout.maxScrollLeft);
  scrollTop.value = clamp(top, 0, targetLayout.maxScrollTop);
  if (updateFollowing) updateVisibilityState();
  scheduleDraw();
}

function fullyVisibleRange(ids = rowIds.value): { start: number; end: number } {
  return fullyVisibleRowRange(scrollTop.value, layout.value.bodyHeight, ROW_HEIGHT, ids.length);
}

function maxIdFullyVisible(ids = rowIds.value): boolean {
  if (ids.length === 0) return true;
  const range = fullyVisibleRange(ids);
  const maxIndex = logsStore.sortDesc ? 0 : ids.length - 1;
  return maxIndex >= range.start && maxIndex < range.end;
}

function updateVisibilityState(): void {
  if (maxIdFullyVisible()) {
    following.value = true;
    if (unseenIds.value.size > 0) unseenIds.value = new Set();
    return;
  }
  following.value = false;
  if (unseenIds.value.size === 0) return;
  const range = fullyVisibleRange();
  const next = new Set(unseenIds.value);
  for (let index = range.start; index < range.end; index += 1) {
    next.delete(rowIds.value[index]);
  }
  if (next.size !== unseenIds.value.size) unseenIds.value = next;
}

function scrollToMax(): void {
  unseenIds.value = new Set();
  following.value = true;
  setScrollOffsets(scrollLeft.value, logsStore.sortDesc ? 0 : layout.value.maxScrollTop, false);
}

function resetFollowState(): void {
  unseenIds.value = new Set();
  previousIds = new Set(rowIds.value);
  previousSortDesc = logsStore.sortDesc;
  following.value = maxIdFullyVisible();
  scheduleDraw();
}

watch(
  [() => logsStore.sessionId, () => JSON.stringify(logsStore.appliedFilter)],
  resetFollowState,
  { immediate: true, flush: "sync" },
);

watch(
  rowIds,
  (ids, oldIds) => {
    const current = new Set(ids);
    const sortChanged = previousSortDesc !== logsStore.sortDesc;
    previousSortDesc = logsStore.sortDesc;

    if (logsStore.loading || sortChanged) {
      previousIds = current;
      setScrollOffsets(scrollLeft.value, scrollTop.value);
      return;
    }

    const shouldFollow = following.value;
    const additions = ids.some((id) => !previousIds.has(id));
    const oldRange = fullyVisibleRange(oldIds);
    const fallbackIndex = clamp(
      Math.floor(scrollTop.value / ROW_HEIGHT),
      0,
      Math.max(0, oldIds.length - 1),
    );
    let anchorIndex = oldRange.start < oldRange.end ? oldRange.start : fallbackIndex;
    while (anchorIndex < oldIds.length && !current.has(oldIds[anchorIndex])) {
      anchorIndex += 1;
    }
    const anchorId = oldIds[anchorIndex];

    unseenIds.value = reconcileUnseenIds(unseenIds.value, previousIds, ids);
    previousIds = current;

    if (shouldFollow && additions) {
      scrollToMax();
      return;
    }

    const nextAnchorIndex = anchorId === undefined ? -1 : ids.indexOf(anchorId);
    if (nextAnchorIndex >= 0) {
      scrollTop.value = anchoredScrollTop(
        scrollTop.value,
        anchorIndex,
        nextAnchorIndex,
        ROW_HEIGHT,
        layout.value.maxScrollTop,
      );
    }
    setScrollOffsets(scrollLeft.value, scrollTop.value);
  },
  { flush: "sync" },
);

watch(
  () => logsStore.loading,
  (loading) => {
    if (!loading) resetFollowState();
  },
);

watch(
  layout,
  () => {
    setScrollOffsets(scrollLeft.value, scrollTop.value);
  },
  { deep: true },
);

function scheduleDraw(): void {
  if (drawFrame !== undefined) return;
  drawFrame = window.requestAnimationFrame((timestamp) => {
    drawFrame = undefined;
    advanceColumnDrag(timestamp);
    drawCanvas();
    if (columnDrag?.active) scheduleDraw();
  });
}

function drawText(
  ctx: CanvasRenderingContext2D,
  value: string,
  x: number,
  y: number,
  width: number,
  color: string,
  leftPadding = 8,
): void {
  void width;
  ctx.fillStyle = color;
  ctx.fillText(value, x + leftPadding, y + ROW_HEIGHT / 2);
}

function drawArrow(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  direction: "up" | "down",
  color: string,
): void {
  const sign = direction === "down" ? 1 : -1;
  ctx.strokeStyle = color;
  ctx.lineWidth = 1.4;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  ctx.moveTo(x, y - 4 * sign);
  ctx.lineTo(x, y + 4 * sign);
  ctx.moveTo(x - 3, y + sign);
  ctx.lineTo(x, y + 4 * sign);
  ctx.lineTo(x + 3, y + sign);
  ctx.stroke();
}

function drawHeader(ctx: CanvasRenderingContext2D, colors: Palette): void {
  const targetLayout = layout.value;
  ctx.fillStyle = colors.panel;
  ctx.fillRect(0, 0, viewportWidth.value, HEADER_HEIGHT);
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, 0, targetLayout.bodyWidth, HEADER_HEIGHT);
  ctx.clip();
  ctx.fillStyle = colors.panel;
  ctx.fillRect(0, 0, targetLayout.bodyWidth, HEADER_HEIGHT);
  ctx.font = `600 12px ${colors.uiFont}`;
  ctx.textBaseline = "middle";

  let globalX = 0;
  const drawHeaderCell = (
    width: number,
    label: string,
    hovered: boolean,
    icon?: "sort" | "menu" | "add",
    drawRightBorder = true,
    disabled = false,
  ) => {
    const x = globalX - scrollLeft.value;
    if (x + width > 0 && x < targetLayout.bodyWidth) {
      if (hovered) {
        ctx.fillStyle = colors.hover;
        ctx.fillRect(x, 0, width, HEADER_HEIGHT);
      }
      ctx.save();
      ctx.beginPath();
      ctx.rect(x, 0, width, HEADER_HEIGHT);
      ctx.clip();
      ctx.fillStyle = disabled ? colors.textFaint : colors.textSecondary;
      ctx.globalAlpha = disabled ? 0.45 : 1;
      if (icon === "add") {
        ctx.font = `12px ${colors.uiFont}`;
        ctx.fillText("+", x + 9, HEADER_HEIGHT / 2);
        ctx.font = `600 12px ${colors.uiFont}`;
        ctx.fillText(label, x + 24, HEADER_HEIGHT / 2);
      } else {
        ctx.fillText(label, x + 8, HEADER_HEIGHT / 2);
        if (icon === "sort") {
          drawArrow(
            ctx,
            x + Math.min(width - 9, 25),
            HEADER_HEIGHT / 2,
            logsStore.sortDesc ? "down" : "up",
            colors.textSecondary,
          );
        } else if (icon === "menu") {
          ctx.globalAlpha = 1;
          ctx.fillStyle = colors.panel;
          ctx.fillRect(x + width - 21, 0, 21, HEADER_HEIGHT);
          if (hovered) {
            ctx.fillStyle = colors.hover;
            ctx.fillRect(x + width - 21, 0, 21, HEADER_HEIGHT);
          }
          ctx.strokeStyle = colors.textFaint;
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(x + width - 13, HEADER_HEIGHT / 2 - 2);
          ctx.lineTo(x + width - 9, HEADER_HEIGHT / 2 + 2);
          ctx.lineTo(x + width - 5, HEADER_HEIGHT / 2 - 2);
          ctx.stroke();
        }
      }
      ctx.restore();
      if (drawRightBorder) {
        ctx.strokeStyle = colors.border;
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(x + width - 0.5, 0);
        ctx.lineTo(x + width - 0.5, HEADER_HEIGHT);
        ctx.stroke();
      }
    }
    globalX += width;
  };

  drawHeaderCell(
    ID_COLUMN_WIDTH,
    "id",
    hoverHit.value?.type === "header-id",
    "sort",
    columns.value.length > 0 || !readonly,
  );
  columns.value.forEach((column, index) => {
    const x = globalX - scrollLeft.value;
    drawHeaderCell(
      columnWidth(index),
      column.name,
      hoverHit.value?.type === "header-column" && hoverHit.value.index === index,
      readonly ? undefined : "menu",
      !readonly || index < columns.value.length - 1,
    );
    if (columnDrag?.active && columnDrag.from === index) {
      ctx.save();
      ctx.globalAlpha = 0.2;
      ctx.fillStyle = colors.accent;
      ctx.fillRect(x, 0, columnWidth(index), HEADER_HEIGHT);
      ctx.restore();
    }
  });
  if (!readonly) {
    drawHeaderCell(
      ADD_COLUMN_WIDTH,
      t("添加列"),
      hoverHit.value?.type === "header-add",
      "add",
      false,
      logsStore.sessionId === null,
    );
  }

  if (columnDrag?.active) {
    const state = columnDrag;
    const width = columnWidth(state.from);
    const x = state.x - state.offsetX;
    ctx.save();
    ctx.globalAlpha = 0.9;
    ctx.fillStyle = colors.elevated;
    ctx.fillRect(x, 1, width, HEADER_HEIGHT - 2);
    ctx.strokeStyle = colors.accent;
    ctx.lineWidth = 1;
    ctx.strokeRect(x + 0.5, 1.5, width - 1, HEADER_HEIGHT - 3);
    ctx.beginPath();
    ctx.rect(x, 0, width, HEADER_HEIGHT);
    ctx.clip();
    ctx.fillStyle = colors.text;
    ctx.fillText(columns.value[state.from]?.name ?? "", x + 8, HEADER_HEIGHT / 2);
    ctx.restore();
    let boundary = ID_COLUMN_WIDTH;
    for (let index = 0; index < state.insertion; index += 1) boundary += columnWidth(index);
    ctx.strokeStyle = colors.accent;
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(boundary - scrollLeft.value, 0);
    ctx.lineTo(boundary - scrollLeft.value, HEADER_HEIGHT);
    ctx.stroke();
  }

  if (hoverHit.value?.type === "resize") {
    let boundary = ID_COLUMN_WIDTH;
    for (let index = 0; index <= hoverHit.value.index; index += 1) {
      boundary += columnWidth(index);
    }
    const x = boundary - scrollLeft.value;
    ctx.strokeStyle = colors.accent;
    ctx.globalAlpha = 0.5;
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(x, 0);
    ctx.lineTo(x, HEADER_HEIGHT);
    ctx.stroke();
  }
  ctx.restore();
  ctx.strokeStyle = colors.borderStrong;
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(0, HEADER_HEIGHT - 0.5);
  ctx.lineTo(viewportWidth.value, HEADER_HEIGHT - 0.5);
  ctx.stroke();
}

function codeColor(index: number, value: string, colors: Palette): string {
  switch (cellClass(index, value)) {
    case "code-2xx":
      return colors.success;
    case "code-3xx":
      return colors.accent;
    case "code-4xx":
      return colors.warning;
    case "code-5xx":
      return colors.danger;
    default:
      return colors.text;
  }
}

function drawRows(ctx: CanvasRenderingContext2D, colors: Palette): void {
  const targetLayout = layout.value;
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, HEADER_HEIGHT, targetLayout.bodyWidth, targetLayout.bodyHeight);
  ctx.clip();
  ctx.font = `12px ${colors.monoFont}`;
  ctx.textBaseline = "middle";

  const start = clamp(Math.floor(scrollTop.value / ROW_HEIGHT), 0, rowIds.value.length);
  const end = clamp(
    Math.ceil((scrollTop.value + targetLayout.bodyHeight) / ROW_HEIGHT) + 1,
    start,
    rowIds.value.length,
  );

  for (let index = start; index < end; index += 1) {
    const id = rowIds.value[index];
    const row = logsStore.row(id);
    const y = HEADER_HEIGHT + index * ROW_HEIGHT - scrollTop.value;
    const selected = id === panelLogId.value;

    if (hoveredRow.value === index) {
      ctx.fillStyle = colors.selected;
      ctx.fillRect(0, y, targetLayout.bodyWidth, ROW_HEIGHT);
    } else if (selected) {
      ctx.save();
      ctx.globalAlpha = 0.14;
      ctx.fillStyle = colors.accent;
      ctx.fillRect(0, y, targetLayout.bodyWidth, ROW_HEIGHT);
      ctx.restore();
    } else if (index % 2 === 1) {
      ctx.fillStyle = colors.stripe;
      ctx.fillRect(0, y, targetLayout.bodyWidth, ROW_HEIGHT);
    }

    let globalX = 0;
    const drawCell = (
      width: number,
      value: string,
      color: string,
      error: boolean,
      dotClass = "",
      drawRightBorder = true,
    ) => {
      const x = globalX - scrollLeft.value;
      if (x + width > 0 && x < targetLayout.bodyWidth) {
        if (error) {
          ctx.save();
          ctx.globalAlpha = 0.18;
          ctx.fillStyle = colors.danger;
          ctx.fillRect(x, y, width, ROW_HEIGHT);
          ctx.globalAlpha = 0.6;
          ctx.strokeStyle = colors.danger;
          ctx.strokeRect(x + 0.5, y + 0.5, width - 1, ROW_HEIGHT - 1);
          ctx.restore();
        }
        if (dotClass) {
          ctx.fillStyle =
            dotClass === "active"
              ? colors.accent
              : dotClass === "failed"
                ? colors.danger
                : colors.textFaint;
          ctx.beginPath();
          ctx.arc(x + 4, y + ROW_HEIGHT / 2, 2, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.save();
        ctx.beginPath();
        ctx.rect(x, y, width, ROW_HEIGHT);
        ctx.clip();
        drawText(ctx, value, x, y, width, color);
        ctx.restore();
        if (drawRightBorder) {
          ctx.strokeStyle = colors.border;
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(x + width - 0.5, y);
          ctx.lineTo(x + width - 0.5, y + ROW_HEIGHT);
          ctx.stroke();
        }
      }
      globalX += width;
    };

    drawCell(ID_COLUMN_WIDTH, String(id), colors.text, false, outcomeDotClass(row));
    columns.value.forEach((_, columnIndex) => {
      const value = displayCellValue(row, columnIndex);
      const isLast = readonly && columnIndex === columns.value.length - 1;
      drawCell(
        columnWidth(columnIndex),
        value,
        codeColor(columnIndex, value, colors),
        logsStore.cellError(id, columns.value[columnIndex]!.key) !== undefined,
        "",
        !isLast,
      );
    });
    if (!readonly) drawCell(ADD_COLUMN_WIDTH, "", colors.text, false, "", false);

    ctx.strokeStyle = colors.border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, y + ROW_HEIGHT - 0.5);
    ctx.lineTo(targetLayout.bodyWidth, y + ROW_HEIGHT - 0.5);
    ctx.stroke();
  }

  if (!logsStore.loading && rowIds.value.length === 0) {
    const message =
      logsStore.sessionId === null
        ? t("请选择或创建一个会话")
        : logsStore.filterActive
          ? t("没有匹配过滤条件的记录")
          : t("暂无抓包记录");
    ctx.fillStyle = colors.textFaint;
    ctx.font = `13px ${colors.uiFont}`;
    ctx.textAlign = "center";
    ctx.fillText(message, targetLayout.bodyWidth / 2, HEADER_HEIGHT + 48);
    ctx.textAlign = "start";
  }
  ctx.restore();
}

function drawScrollbars(ctx: CanvasRenderingContext2D, colors: Palette): void {
  const targetLayout = layout.value;
  const vertical = verticalThumb(targetLayout);
  const horizontal = horizontalThumb(targetLayout);

  if (targetLayout.vertical) {
    ctx.fillStyle = colors.app;
    ctx.fillRect(targetLayout.bodyWidth, HEADER_HEIGHT, SCROLLBAR_SIZE, targetLayout.bodyHeight);
  }
  if (vertical) {
    roundedRect(ctx, vertical, SCROLLBAR_SIZE / 2);
    ctx.fillStyle =
      hoverHit.value?.type === "vertical-thumb" ? colors.textFaint : colors.borderStrong;
    ctx.fill();
  }
  if (targetLayout.horizontal) {
    ctx.fillStyle = colors.app;
    ctx.fillRect(
      0,
      HEADER_HEIGHT + targetLayout.bodyHeight,
      targetLayout.bodyWidth,
      SCROLLBAR_SIZE,
    );
  }
  if (horizontal) {
    roundedRect(ctx, horizontal, SCROLLBAR_SIZE / 2);
    ctx.fillStyle =
      hoverHit.value?.type === "horizontal-thumb" ? colors.textFaint : colors.borderStrong;
    ctx.fill();
  }
  if (targetLayout.horizontal && targetLayout.vertical) {
    ctx.fillStyle = colors.app;
    ctx.fillRect(
      targetLayout.bodyWidth,
      HEADER_HEIGHT + targetLayout.bodyHeight,
      SCROLLBAR_SIZE,
      SCROLLBAR_SIZE,
    );
  }
}

function updatePillRect(ctx: CanvasRenderingContext2D, colors: Palette): void {
  pillRect = null;
  if (following.value || unseenIds.value.size === 0 || logsStore.loading) return;
  const targetLayout = layout.value;
  const count = String(unseenIds.value.size);
  ctx.font = `600 12px ${colors.uiFont}`;
  const width = Math.ceil(ctx.measureText(count).width) + 34;
  const height = 24;
  const y = logsStore.sortDesc
    ? HEADER_HEIGHT + 8
    : HEADER_HEIGHT + targetLayout.bodyHeight - height - 8;
  pillRect = {
    x: Math.max(8, (targetLayout.bodyWidth - width) / 2),
    y,
    width,
    height,
  };
}

function drawNewLogsPill(ctx: CanvasRenderingContext2D, colors: Palette): void {
  if (!pillRect) return;
  const count = String(unseenIds.value.size);
  const height = pillRect.height;
  ctx.font = `600 12px ${colors.uiFont}`;
  ctx.save();
  ctx.shadowColor = "rgba(0, 0, 0, 0.2)";
  ctx.shadowBlur = 8;
  ctx.shadowOffsetY = 2;
  roundedRect(ctx, pillRect, height / 2);
  ctx.fillStyle = colors.accent;
  ctx.fill();
  ctx.restore();

  drawArrow(
    ctx,
    pillRect.x + 13,
    pillRect.y + height / 2,
    logsStore.sortDesc ? "up" : "down",
    colors.accentText,
  );
  ctx.fillStyle = colors.accentText;
  ctx.textBaseline = "middle";
  ctx.fillText(count, pillRect.x + 24, pillRect.y + height / 2);
}

function drawCanvas(): void {
  const target = canvas.value;
  if (!target || viewportWidth.value <= 0 || viewportHeight.value <= 0) return;
  const ratio = Math.max(1, window.devicePixelRatio || 1);
  const pixelWidth = Math.round(viewportWidth.value * ratio);
  const pixelHeight = Math.round(viewportHeight.value * ratio);
  if (target.width !== pixelWidth || target.height !== pixelHeight) {
    target.width = pixelWidth;
    target.height = pixelHeight;
  }
  const ctx = target.getContext("2d");
  if (!ctx) return;
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, viewportWidth.value, viewportHeight.value);
  const colors = palette();
  updatePillRect(ctx, colors);
  updateHover();
  ctx.fillStyle = colors.app;
  ctx.fillRect(0, 0, viewportWidth.value, viewportHeight.value);
  drawRows(ctx, colors);
  drawHeader(ctx, colors);
  drawNewLogsPill(ctx, colors);
  drawScrollbars(ctx, colors);
}

function canvasPoint(event: Pick<MouseEvent, "clientX" | "clientY">): { x: number; y: number } {
  const rect = canvas.value?.getBoundingClientRect();
  return {
    x: rect ? event.clientX - rect.left : 0,
    y: rect ? event.clientY - rect.top : 0,
  };
}

function hitTest(x: number, y: number): HitTarget | null {
  if (x < 0 || y < 0 || x >= viewportWidth.value || y >= viewportHeight.value) return null;
  const targetLayout = layout.value;
  if (pointInRect(x, y, pillRect)) return { type: "pill" };

  const vertical = verticalThumb(targetLayout);
  if (
    targetLayout.vertical &&
    x >= targetLayout.bodyWidth &&
    y >= HEADER_HEIGHT &&
    y <= HEADER_HEIGHT + targetLayout.bodyHeight
  ) {
    return pointInRect(x, y, vertical) ? { type: "vertical-thumb" } : { type: "vertical-track" };
  }
  const horizontal = horizontalThumb(targetLayout);
  if (
    targetLayout.horizontal &&
    y >= HEADER_HEIGHT + targetLayout.bodyHeight &&
    x <= targetLayout.bodyWidth
  ) {
    return pointInRect(x, y, horizontal)
      ? { type: "horizontal-thumb" }
      : { type: "horizontal-track" };
  }

  const globalX = x + scrollLeft.value;
  if (y < HEADER_HEIGHT && x < targetLayout.bodyWidth) {
    // 列宽允许只读分享页本地调整，因此不跟随 readonly 关闭。
    let boundary = ID_COLUMN_WIDTH;
    for (let index = 0; index < columns.value.length; index += 1) {
      boundary += columnWidth(index);
      if (Math.abs(globalX - boundary) <= RESIZE_HIT_WIDTH / 2) {
        return { type: "resize", index };
      }
    }
    if (globalX < ID_COLUMN_WIDTH) return { type: "header-id" };
    let columnX = ID_COLUMN_WIDTH;
    for (let index = 0; index < columns.value.length; index += 1) {
      columnX += columnWidth(index);
      if (globalX < columnX) return { type: "header-column", index };
    }
    if (!readonly && globalX < totalWidth.value) return { type: "header-add" };
    return null;
  }

  if (
    y >= HEADER_HEIGHT &&
    y < HEADER_HEIGHT + targetLayout.bodyHeight &&
    x < targetLayout.bodyWidth
  ) {
    const rowIndex = Math.floor((scrollTop.value + y - HEADER_HEIGHT) / ROW_HEIGHT);
    if (rowIndex < 0 || rowIndex >= rowIds.value.length) return null;
    if (globalX < ID_COLUMN_WIDTH) return { type: "row", rowIndex, cellIndex: -1 };
    let columnX = ID_COLUMN_WIDTH;
    for (let index = 0; index < columns.value.length; index += 1) {
      columnX += columnWidth(index);
      if (globalX < columnX) return { type: "row", rowIndex, cellIndex: index };
    }
    return { type: "row", rowIndex, cellIndex: null };
  }
  return null;
}

function hitCursor(hit: HitTarget | null): string {
  if (!hit) return "default";
  if (hit.type === "resize") return "col-resize";
  if (hit.type.endsWith("thumb")) return dragState ? "grabbing" : "grab";
  if (
    hit.type === "header-id" ||
    hit.type === "header-column" ||
    hit.type === "row" ||
    hit.type === "pill"
  ) {
    return "pointer";
  }
  if (hit.type === "header-add") {
    return logsStore.sessionId === null ? "default" : "pointer";
  }
  return "default";
}

function rememberPointer(event: PointerEvent): void {
  pointerPosition =
    event.pointerType === "touch" || event.type === "pointercancel"
      ? null
      : { clientX: event.clientX, clientY: event.clientY };
}

/** Resolve the current target after scroll/layout updates, never anchor hover to a log ID. */
function updateHover(): void {
  let hit: HitTarget | null = null;
  if (!columnDrag?.active && !panState) {
    if (dragState) hit = { type: dragState.axis === "x" ? "horizontal-thumb" : "vertical-thumb" };
    else if (pointerPosition && canvas.value) {
      const point = canvasPoint(pointerPosition);
      hit = hitTest(point.x, point.y);
    }
  }
  if (JSON.stringify(hit) !== JSON.stringify(hoverHit.value)) hoverHit.value = hit;
  if (canvas.value) canvas.value.style.cursor = columnDrag?.active ? "grabbing" : hitCursor(hit);
}

function onPointerMove(event: PointerEvent): void {
  if (columnDrag && event.pointerId !== columnDrag.pointerId) return;
  rememberPointer(event);
  scheduleDraw();
  if (columnDrag) {
    if (!isCurrentColumnDrag(columnDrag)) {
      cancelColumnDrag();
      return;
    }
    const point = canvasPoint(event);
    columnDrag.x = point.x;
    columnDrag.y = point.y;
    if (!columnDrag.active && Math.abs(point.x - columnDrag.startX) > PAN_THRESHOLD) {
      columnDrag.active = true;
      ignoreNextClick = true;
    }
    if (columnDrag.active) {
      columnDrag.insertion = columnInsertionIndex(
        columns.value.map((_, index) => columnWidth(index)),
        point.x + scrollLeft.value - ID_COLUMN_WIDTH,
      );
      if (canvas.value) canvas.value.style.cursor = "grabbing";
    }
    return;
  }
  if (panState && event.pointerId === panState.pointerId) {
    const point = canvasPoint(event);
    const dx = point.x - panState.startX;
    const dy = point.y - panState.startY;
    if (!panState.moved && Math.hypot(dx, dy) > PAN_THRESHOLD) {
      panState.moved = true;
    }
    if (panState.moved) {
      setScrollOffsets(panState.scrollStartLeft - dx, panState.scrollStartTop - dy);
    }
    return;
  }
  if (dragState) {
    const point = canvasPoint(event);
    const pointer = dragState.axis === "x" ? point.x : point.y;
    const delta = pointer - dragState.pointerStart;
    const scroll =
      dragState.scrollStart +
      (dragState.thumbRange > 0 ? (delta / dragState.thumbRange) * dragState.scrollRange : 0);
    setScrollOffsets(
      dragState.axis === "x" ? scroll : scrollLeft.value,
      dragState.axis === "y" ? scroll : scrollTop.value,
    );
    return;
  }
}

function onPointerLeave(): void {
  if (dragState || columnDrag) return;
  pointerPosition = null;
  updateHover();
  scheduleDraw();
}

function beginScrollbarDrag(axis: "x" | "y", event: PointerEvent, thumb: Rect): void {
  const targetLayout = layout.value;
  const point = canvasPoint(event);
  dragState = {
    axis,
    pointerStart: axis === "x" ? point.x : point.y,
    scrollStart: axis === "x" ? scrollLeft.value : scrollTop.value,
    scrollRange: axis === "x" ? targetLayout.maxScrollLeft : targetLayout.maxScrollTop,
    thumbRange:
      axis === "x" ? targetLayout.bodyWidth - thumb.width : targetLayout.bodyHeight - thumb.height,
    pointerId: event.pointerId,
  };
  capturedPointerId = event.pointerId;
  canvas.value?.setPointerCapture(event.pointerId);
}

function jumpScrollbar(axis: "x" | "y", event: PointerEvent, thumb: Rect): void {
  const targetLayout = layout.value;
  const point = canvasPoint(event);
  if (axis === "x") {
    const travel = targetLayout.bodyWidth - thumb.width;
    const ratio = travel > 0 ? (point.x - thumb.width / 2) / travel : 0;
    setScrollOffsets(targetLayout.maxScrollLeft * ratio, scrollTop.value);
  } else {
    const travel = targetLayout.bodyHeight - thumb.height;
    const ratio = travel > 0 ? (point.y - HEADER_HEIGHT - thumb.height / 2) / travel : 0;
    setScrollOffsets(scrollLeft.value, targetLayout.maxScrollTop * ratio);
  }
}

function onPointerDown(event: PointerEvent): void {
  if (columnDrag) return;
  rememberPointer(event);
  scheduleDraw();
  if (event.button === 0) suppressColumnClick = false;
  const point = canvasPoint(event);
  const hit = hitTest(point.x, point.y);
  // 触屏在内容区按下时进入平移滚动（滚动条拖拽与列宽调整仍走原有逻辑）。
  if (
    event.pointerType === "touch" &&
    !panState &&
    (!hit || (hit.type !== "resize" && !hit.type.endsWith("thumb") && !hit.type.endsWith("track")))
  ) {
    panState = {
      pointerId: event.pointerId,
      startX: point.x,
      startY: point.y,
      scrollStartLeft: scrollLeft.value,
      scrollStartTop: scrollTop.value,
      moved: false,
    };
    capturedPointerId = event.pointerId;
    canvas.value?.setPointerCapture(event.pointerId);
    return;
  }
  if (!hit) return;
  if (
    hit.type === "header-column" &&
    !readonly &&
    !savingColumnOrder &&
    logsStore.sessionId !== null &&
    event.button === 0
  ) {
    let left = ID_COLUMN_WIDTH;
    for (let index = 0; index < hit.index; index += 1) left += columnWidth(index);
    columnDrag = {
      pointerId: event.pointerId,
      sessionId: logsStore.sessionId,
      signature: columnOrderSignature.value,
      from: hit.index,
      insertion: hit.index,
      startX: point.x,
      offsetX: point.x + scrollLeft.value - left,
      x: point.x,
      y: point.y,
      active: false,
      lastFrame: null,
    };
    capturedPointerId = event.pointerId;
    canvas.value?.setPointerCapture(event.pointerId);
    return;
  }
  if (hit.type === "resize") {
    ignoreNextClick = true;
    startResize(hit.index, event);
    return;
  }
  const vertical = verticalThumb();
  const horizontal = horizontalThumb();
  if (hit.type === "vertical-thumb" && vertical) {
    ignoreNextClick = true;
    beginScrollbarDrag("y", event, vertical);
  } else if (hit.type === "horizontal-thumb" && horizontal) {
    ignoreNextClick = true;
    beginScrollbarDrag("x", event, horizontal);
  } else if (hit.type === "vertical-track" && vertical) {
    ignoreNextClick = true;
    capturedPointerId = event.pointerId;
    canvas.value?.setPointerCapture(event.pointerId);
    jumpScrollbar("y", event, vertical);
  } else if (hit.type === "horizontal-track" && horizontal) {
    ignoreNextClick = true;
    capturedPointerId = event.pointerId;
    canvas.value?.setPointerCapture(event.pointerId);
    jumpScrollbar("x", event, horizontal);
  }
}

function onPointerUp(event: PointerEvent): void {
  if (columnDrag) {
    if (event.pointerId !== columnDrag.pointerId) return;
    onPointerMove(event);
    const point = canvasPoint(event);
    finishColumnDrag(
      event.type !== "pointercancel" &&
        point.x >= 0 &&
        point.x < layout.value.bodyWidth &&
        point.y >= 0 &&
        point.y < viewportHeight.value,
    );
    onPointerMove(event);
    return;
  }
  if (capturedPointerId !== null && canvas.value?.hasPointerCapture(capturedPointerId)) {
    canvas.value.releasePointerCapture(capturedPointerId);
  }
  dragState = null;
  capturedPointerId = null;
  if (panState && event.pointerId === panState.pointerId) {
    // 拖拽滑动后抑制随后的 click，避免误触打开行详情。
    if (panState.moved) ignoreNextClick = true;
    panState = null;
  }
  if (ignoreNextClick) {
    window.setTimeout(() => {
      ignoreNextClick = false;
    }, 0);
  }
  onPointerMove(event);
}

function onCanvasClick(event: MouseEvent): void {
  if (ignoreNextClick || suppressColumnClick) {
    ignoreNextClick = false;
    suppressColumnClick = false;
    return;
  }
  const point = canvasPoint(event);
  const hit = hitTest(point.x, point.y);
  if (!hit) return;
  if (hit.type === "pill") {
    scrollToMax();
  } else if (hit.type === "header-id") {
    toggleSort();
  } else if (hit.type === "header-column" && !readonly) {
    const rect = canvas.value?.getBoundingClientRect();
    let x = ID_COLUMN_WIDTH;
    for (let index = 0; index < hit.index; index += 1) x += columnWidth(index);
    void showColumnMenu(
      hit.index,
      (rect?.left ?? 0) + Math.max(0, x - scrollLeft.value),
      (rect?.top ?? 0) + HEADER_HEIGHT + 4,
    );
  } else if (hit.type === "header-add" && logsStore.sessionId !== null) {
    const rect = canvas.value?.getBoundingClientRect();
    void showAddColumnMenu(
      (rect?.left ?? 0) + Math.max(0, totalWidth.value - ADD_COLUMN_WIDTH - scrollLeft.value),
      (rect?.top ?? 0) + HEADER_HEIGHT + 4,
    );
  } else if (hit.type === "row") {
    openRow(rowIds.value[hit.rowIndex]);
  }
}

function onCanvasContextMenu(event: MouseEvent): void {
  const point = canvasPoint(event);
  const hit = hitTest(point.x, point.y);
  if (hit?.type !== "row") return;
  const rowId = rowIds.value[hit.rowIndex];
  if (hit.cellIndex === null) {
    showCellMenu(event, null, rowId);
    return;
  }
  const row = logsStore.row(rowId);
  const value = hit.cellIndex === -1 ? String(row.id) : displayCellValue(row, hit.cellIndex);
  const rect = canvas.value!.getBoundingClientRect();
  let x = hit.cellIndex === -1 ? 0 : ID_COLUMN_WIDTH;
  for (let index = 0; index < hit.cellIndex; index += 1) x += columnWidth(index);
  showCellMenu(event, value, rowId, {
    x: rect.left + x - scrollLeft.value,
    y: rect.top + HEADER_HEIGHT + hit.rowIndex * ROW_HEIGHT - scrollTop.value,
  });
}

function normalizeWheelDelta(value: number, mode: number, pageSize: number): number {
  if (mode === WheelEvent.DOM_DELTA_LINE) return value * ROW_HEIGHT;
  if (mode === WheelEvent.DOM_DELTA_PAGE) return value * pageSize;
  return value;
}

function onWheel(event: WheelEvent): void {
  const targetLayout = layout.value;
  let x = normalizeWheelDelta(event.deltaX, event.deltaMode, targetLayout.bodyWidth);
  let y = normalizeWheelDelta(event.deltaY, event.deltaMode, targetLayout.bodyHeight);
  if (event.shiftKey && x === 0) {
    x = y;
    y = 0;
  }
  if (targetLayout.maxScrollLeft > 0 || targetLayout.maxScrollTop > 0) {
    event.preventDefault();
    setScrollOffsets(scrollLeft.value + x, scrollTop.value + y);
  }
}

watchEffect(() => {
  const targetLayout = layout.value;
  const start = clamp(Math.floor(scrollTop.value / ROW_HEIGHT), 0, rowIds.value.length);
  const end = clamp(
    Math.ceil((scrollTop.value + targetLayout.bodyHeight) / ROW_HEIGHT) + 1,
    start,
    rowIds.value.length,
  );
  for (let index = start; index < end; index += 1) {
    const id = rowIds.value[index];
    const row = logsStore.rowsById.get(id);
    if (row) {
      void row.updated_at;
      for (const cell of row.cells.values()) {
        void cell.value;
        void cell.error;
      }
    }
    for (let columnIndex = 0; columnIndex < columns.value.length; columnIndex += 1) {
      void logsStore.cellError(id, columns.value[columnIndex]!.key);
    }
    void proxyStore.isNetlogActive(logsStore.sessionId, id);
  }
  void appStore.theme;
  void logsStore.loading;
  void unseenIds.value.size;
  void panelLogId.value;
  scheduleDraw();
});

useBackendChanges(backend, onScriptChange);

onMounted(() => {
  window.addEventListener("keydown", onColumnDragKeyDown);
  void refreshColumnScripts();
  const updateSize = () => {
    const rect = tableWrap.value?.getBoundingClientRect();
    if (!rect) return;
    viewportWidth.value = rect.width;
    viewportHeight.value = rect.height;
    setScrollOffsets(scrollLeft.value, scrollTop.value);
    if (panelHeight.value > maxPanelHeight()) {
      panelHeight.value = maxPanelHeight();
    }
    // ResizeObserver 在绘制前触发，这里同步重绘，避免 canvas 的 CSS 尺寸已变
    // 而位图仍待下一帧 rAF 更新，导致浏览器拉伸旧位图产生形变。
    if (drawFrame !== undefined) {
      window.cancelAnimationFrame(drawFrame);
      drawFrame = undefined;
    }
    drawCanvas();
  };
  if (tableWrap.value) {
    resizeObserver = new ResizeObserver(updateSize);
    resizeObserver.observe(tableWrap.value);
    updateSize();
  }
  themeObserver = new MutationObserver(scheduleDraw);
  themeObserver.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme"],
  });
});

onBeforeUnmount(() => {
  pointerPosition = null;
  cancelColumnDrag();
  window.removeEventListener("keydown", onColumnDragKeyDown);
  resizeObserver?.disconnect();
  themeObserver?.disconnect();
  if (drawFrame !== undefined) window.cancelAnimationFrame(drawFrame);
});
</script>

<template>
  <div ref="wrap" class="lt-wrap">
    <CellContentPopup v-if="cellPopup" v-bind="cellPopup" @close="cellPopup = null" />
    <div ref="tableWrap" class="lt-table">
      <canvas
        ref="canvas"
        class="lt-canvas"
        :title="headerTitle"
        @pointerenter="onPointerMove"
        @pointermove="onPointerMove"
        @pointerleave="onPointerLeave"
        @pointerdown="onPointerDown"
        @pointerup="onPointerUp"
        @pointercancel="onPointerUp"
        @lostpointercapture="cancelColumnDrag"
        @click="onCanvasClick"
        @contextmenu="onCanvasContextMenu"
        @wheel="onWheel"
      />
      <div
        v-if="logsStore.loading"
        class="lt-loading"
        role="status"
        :aria-label="t('正在加载日志')"
      >
        <svg
          v-if="logsStore.loadProgress !== null"
          class="lt-progress"
          viewBox="0 0 28 28"
          aria-hidden="true"
        >
          <circle class="lt-progress-track" cx="14" cy="14" r="12" />
          <circle
            class="lt-progress-bar"
            cx="14"
            cy="14"
            r="12"
            :stroke-dasharray="PROGRESS_CIRCUMFERENCE"
            :stroke-dashoffset="progressDashOffset"
          />
        </svg>
        <span v-else class="lt-spinner" aria-hidden="true" />
      </div>
    </div>
    <template v-if="panelSessionId !== null && panelLogId !== null">
      <div class="lt-panel" :style="{ height: `${panelHeight}px` }">
        <div
          class="lt-splitter"
          :class="{ dragging: panelDragging }"
          :title="t('拖动调整详情面板高度')"
          @pointerdown="startPanelDrag"
        />
        <header class="lt-panel-bar">
          <span class="lt-panel-title mono">#{{ panelLogId }}</span>
          <span class="lt-panel-label">{{ t("详情") }}</span>
          <span class="lt-panel-spacer" />
          <button class="btn icon" :title="t('在窗口中打开')" @click="openPanelInWindow">
            <Io5OpenOutline :size="14" />
          </button>
          <button class="btn icon" :title="t('关闭')" @click="closePanel">
            <Io5Close :size="14" />
          </button>
        </header>
        <LogDetailWindow
          :key="panelLogId"
          :session-id="panelSessionId"
          :log-id="panelLogId"
          class="lt-panel-body"
        />
      </div>
    </template>
  </div>
</template>

<style scoped>
.lt-wrap {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.lt-table {
  flex: 1;
  min-height: 0;
  position: relative;
  overflow: hidden;
}
.lt-splitter {
  position: absolute;
  top: -3px;
  left: 0;
  right: 0;
  height: 5px;
  z-index: 10;
  cursor: row-resize;
  touch-action: none;
}
.lt-splitter::after {
  content: "";
  position: absolute;
  top: 2px;
  left: 0;
  width: 100%;
  height: 2px;
  background: transparent;
  transition: background 0.12s;
}
.lt-splitter:hover::after,
.lt-splitter.dragging::after {
  background: var(--accent);
}
.lt-panel {
  flex: none;
  min-height: 0;
  position: relative;
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--border);
  background: var(--bg-panel);
}
.lt-panel-bar {
  flex: none;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  height: 30px;
  padding: 0 var(--space-2);
  border-bottom: 1px solid var(--border);
}
.lt-panel-title {
  font-weight: 600;
}
.lt-panel-label {
  color: var(--text-secondary);
  font-size: 12px;
}
.lt-panel-spacer {
  flex: 1;
}
.lt-panel-body {
  flex: 1;
  min-height: 0;
}
.lt-canvas {
  display: block;
  width: 100%;
  height: 100%;
  touch-action: none;
  -webkit-tap-highlight-color: transparent;
  user-select: none;
  -webkit-user-select: none;
}
.lt-loading {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  background: color-mix(in srgb, var(--bg-app) 55%, transparent);
  z-index: 6;
}
.lt-spinner {
  width: 28px;
  height: 28px;
  border: 3px solid color-mix(in srgb, var(--accent) 30%, transparent);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: lt-spin 0.8s linear infinite;
}
.lt-progress {
  width: 28px;
  height: 28px;
  transform: rotate(-90deg);
}
.lt-progress circle {
  fill: none;
  stroke-width: 3;
}
.lt-progress-track {
  stroke: color-mix(in srgb, var(--accent) 30%, transparent);
}
.lt-progress-bar {
  stroke: var(--accent);
  stroke-linecap: round;
  transition: stroke-dashoffset 0.15s;
}
@keyframes lt-spin {
  to {
    transform: rotate(360deg);
  }
}
@media (prefers-reduced-motion: reduce) {
  .lt-spinner {
    animation: none;
  }
}
</style>
