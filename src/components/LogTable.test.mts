import { createSSRApp, nextTick, reactive } from "vue";
import { renderToString } from "vue/server-renderer";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Column } from "../api/generated/Column";
import type { LogsStore } from "../stores/logs";
import type { LogTableActions } from "./log-table-actions";
import type { Script } from "../api/types";

const { reportError } = vi.hoisted(() => ({ reportError: vi.fn() }));
vi.mock("../stores/app", () => ({ appStore: {}, reportError }));
vi.mock("../stores/proxy", () => ({ proxyStore: { isNetlogActive: () => false } }));
import LogTable from "./LogTable.vue";

let saved: Column[];
let logs: LogsStore;
let view: any;
let captured: Set<number>;
let actions: LogTableActions & Record<string, ReturnType<typeof vi.fn>>;

beforeEach(() => {
  vi.resetAllMocks();
  vi.useFakeTimers();
  vi.stubGlobal(
    "window",
    Object.assign(new EventTarget(), {
      requestAnimationFrame: vi.fn(() => 1),
      cancelAnimationFrame: vi.fn(),
      setTimeout,
      clearTimeout,
    }),
  );
  saved = [
    { kind: "method", width: 80 },
    { kind: "uri", width: 140 },
    { kind: "script", script_name: "business/status", width: 100 },
    { kind: "code", width: 60 },
  ];
  actions = {
    columnMenu: vi.fn(),
    addColumnMenu: vi.fn(),
    cellMenu: vi.fn(),
    rowClick: vi.fn(),
    saveColumns: vi.fn(async () => undefined),
    saveColumnWidth: vi.fn(async () => undefined),
  };
  logs = reactive({
    sessionId: 7,
    columns: [...saved],
    sortedIds: [],
    rowsById: new Map(),
    sortDesc: true,
    loading: false,
    appliedFilter: { option: null, input: "" },
    setViewportIds: vi.fn(),
    row: (id: number) => ({
      id,
      created_at: 1,
      updated_at: 1,
      outcome: "success",
      cells: new Map(),
    }),
    cellError: vi.fn(),
    syncSessionView: vi.fn(),
  }) as unknown as LogsStore;
  captured = new Set();
});

afterEach(() => {
  view?.cancelColumnDrag();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  view = undefined;
});

async function mount(options: { actions?: LogTableActions | null; columnScripts?: Script[] } = {}) {
  const app = createSSRApp(LogTable, {
    logs,
    actions: options.actions === null ? undefined : (options.actions ?? actions),
    columnScripts: options.columnScripts,
  });
  app.mixin({
    created() {
      if (this.$options.__name === "LogTable") view = this.$.setupState;
    },
  });
  await renderToString(app);
  view.canvas = {
    style: {},
    getBoundingClientRect: () => ({ left: 0, top: 0 }),
    setPointerCapture: (id: number) => captured.add(id),
    hasPointerCapture: (id: number) => captured.has(id),
    releasePointerCapture: (id: number) => captured.delete(id),
  };
  view.viewportWidth = 550;
  view.viewportHeight = 240;
}

function pointer(x: number, extra: Record<string, unknown> = {}) {
  return {
    clientX: x,
    clientY: 14,
    pointerId: 1,
    pointerType: "mouse",
    button: 0,
    type: "pointerup",
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
    ...extra,
  };
}

function drag(from = 100, to = 420) {
  view.onPointerDown(pointer(from));
  view.onPointerMove(pointer(to));
}

async function flush() {
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
  await nextTick();
}

function mockCanvasDrawing() {
  const fills: Array<{ color: string; y: number; height: number }> = [];
  const ctx: any = new Proxy(
    {
      measureText: () => ({ width: 20 }),
      fillRect: (_x: number, y: number, _width: number, height: number) =>
        fills.push({ color: ctx.fillStyle, y, height }),
    },
    { get: (target: any, key) => (key in target ? target[key] : () => {}) },
  );
  vi.stubGlobal("document", { documentElement: {} });
  vi.stubGlobal("getComputedStyle", () => ({
    getPropertyValue: (name: string) => (name === "--bg-selected" ? "blue" : "gray"),
  }));
  view.canvas.getContext = () => ctx;
  return fills;
}

test.each([
  {
    descending: false,
    follow: false,
    before: 520,
    after: 520,
    oldIndex: 21,
    newIndex: 21,
    oldId: 22,
    newId: 22,
  },
  {
    descending: false,
    follow: true,
    before: 2388,
    after: 2414,
    oldIndex: 93,
    newIndex: 94,
    oldId: 94,
    newId: 95,
  },
  {
    descending: true,
    follow: false,
    before: 520,
    after: 546,
    oldIndex: 21,
    newIndex: 22,
    oldId: 79,
    newId: 79,
  },
  {
    descending: true,
    follow: true,
    before: 0,
    after: 0,
    oldIndex: 1,
    newIndex: 1,
    oldId: 99,
    newId: 100,
  },
])(
  "stationary hover follows the pointer for descending=$descending follow=$follow",
  async (scenario) => {
    await mount();
    const ids = Array.from({ length: 100 }, (_, index) => index + 1);
    Object.assign(logs, {
      sortDesc: scenario.descending,
      sortedIds: scenario.descending ? [...ids].reverse() : ids,
    });
    view.following = scenario.follow;
    view.setScrollOffsets(0, scenario.before);
    view.onPointerMove(pointer(100, { clientY: 65 }));
    view.updateHover();
    expect(view.hoveredRow).toBe(scenario.oldIndex);
    expect(logs.sortedIds[view.hoveredRow]).toBe(scenario.oldId);
    const next = [...ids, 101];
    Object.assign(logs, { sortedIds: scenario.descending ? next.reverse() : next });
    view.setScrollOffsets(0, scenario.after);
    view.updateHover();
    expect(view.hoveredRow).toBe(scenario.newIndex);
    expect(logs.sortedIds[view.hoveredRow]).toBe(scenario.newId);
  },
);

test("painting recomputes the hovered row after scrolling without a pointer event", async () => {
  await mount();
  Object.assign(logs, { sortedIds: Array.from({ length: 100 }, (_, index) => index + 1) });
  const fills = mockCanvasDrawing();
  view.setScrollOffsets(0, 520);
  view.onPointerMove(pointer(100, { clientY: 65 }));
  view.drawCanvas();
  expect(fills.filter((fill) => fill.color === "blue")).toEqual([
    { color: "blue", y: 54, height: 26 },
  ]);
  fills.length = 0;
  view.setScrollOffsets(0, 546);
  view.drawCanvas();
  expect(fills.filter((fill) => fill.color === "blue")).toEqual([
    { color: "blue", y: 54, height: 26 },
  ]);
  expect(view.hoveredRow).toBe(22);
});

test("leaving repaints to clear hover even when the preceding frame was clean", async () => {
  await mount();
  logs.sortedIds = [3, 2, 1];
  const fills = mockCanvasDrawing();
  const event = pointer(100, { clientY: 65 });
  const paintFrame = () => vi.mocked(window.requestAnimationFrame).mock.lastCall![0](0);
  view.onPointerMove(event);
  await flush();
  paintFrame();
  expect(fills.filter((fill) => fill.color === "blue")).toEqual([
    { color: "blue", y: 54, height: 26 },
  ]);
  fills.length = 0;
  view.onPointerMove(event);
  paintFrame();
  expect(fills).toEqual([]);
  view.onPointerLeave();
  paintFrame();
  expect(view.hoverHit).toBeNull();
  expect(fills.length).toBeGreaterThan(0);
  expect(fills.filter((fill) => fill.color === "blue")).toEqual([]);
});

/** 记录 fillText 调用的 (x, text)，用于断言横向滚动后的内容偏移。 */
function recordText() {
  mockCanvasDrawing();
  const texts: Array<{ x: number; text: string }> = [];
  const ctx = new Proxy(
    { measureText: () => ({ width: 20 }), fillText: (text: string, x: number) => texts.push({ x, text }) },
    { get: (target: any, key) => (key in target ? target[key] : () => {}) },
  );
  view.canvas.getContext = () => ctx;
  return texts;
}

test("cell text scrolls horizontally together with the grid", async () => {
  await mount();
  Object.assign(logs, { sortedIds: [1] });
  logs.row = (id: number) => ({
    id,
    created_at: 1,
    updated_at: 1,
    outcome: "success",
    cells: new Map([["method", { value: "GET" }], ["uri", { value: "/a" }]]),
  });
  view.viewportWidth = 240;
  const texts = recordText();
  view.setScrollOffsets(100, 0);
  view.drawCanvas();
  // ID 列（58px）已完全滚出可视区；method 列部分可见，uri 列从 x=38 开始；表头在其后绘制。
  expect(texts.slice(0, 3)).toEqual([
    { x: -34, text: "GET" },
    { x: 46, text: "/a" },
    { x: 186, text: "…" },
  ]);
});

test("pill hit testing uses the current paint geometry rather than the preceding frame", async () => {
  await mount();
  Object.assign(logs, { sortedIds: Array.from({ length: 100 }, (_, index) => index + 1) });
  mockCanvasDrawing();
  view.onPointerMove(pointer(260, { clientY: 45 }));
  view.drawCanvas();
  expect(view.hoveredRow).toBe(0);
  view.following = false;
  view.unseenIds = new Set([101]);
  view.drawCanvas();
  expect(view.hoverHit).toEqual({ type: "pill" });
  view.following = true;
  view.drawCanvas();
  expect(view.hoveredRow).toBe(0);
  logs.sortDesc = false;
  view.following = false;
  view.drawCanvas();
  expect(view.hoveredRow).toBe(0);
  view.onPointerMove(pointer(260, { clientY: 220 }));
  view.drawCanvas();
  expect(view.hoverHit).toEqual({ type: "pill" });
  view.viewportHeight = 180;
  view.drawCanvas();
  expect(view.hoverHit).toBeNull();
});

test("clicks hit current rows rather than the prior hover target", async () => {
  await mount();
  Object.assign(logs, { sortedIds: [3, 2, 1] });
  const event = pointer(100, { clientY: 65 });
  view.onPointerMove(event);
  view.updateHover();
  expect(logs.sortedIds[view.hoveredRow]).toBe(2);
  Object.assign(logs, { sortedIds: [4, 3, 2, 1] });
  view.onCanvasClick(event);
  expect(actions.rowClick).toHaveBeenCalledWith({ id: 3 });
});

test("hover uses current Canvas client geometry and clears outside its bounds", async () => {
  await mount();
  Object.assign(logs, { sortedIds: [3, 2, 1] });
  view.onPointerMove(pointer(100, { clientY: 65 }));
  view.updateHover();
  expect(view.hoveredRow).toBe(1);
  view.canvas.getBoundingClientRect = () => ({ left: 20, top: 26 });
  view.updateHover();
  expect(view.hoveredRow).toBe(0);
  view.canvas.getBoundingClientRect = () => ({ left: 20, top: 100 });
  view.updateHover();
  expect(view.hoverHit).toBeNull();
  expect(view.canvas.style.cursor).toBe("default");
  for (const [x, y] of [
    [-1, 14],
    [10, -1],
    [550, 65],
    [100, 240],
  ]) {
    expect(view.hitTest(x, y)).toBeNull();
  }
});

test("hover re-hits current cell/header widths and does not replace unchanged targets or schedule frames", async () => {
  await mount({
    columnScripts: [{ name: "business/status", content: "return 1", display_name: "Status" }],
  });
  Object.assign(logs, { sortedIds: [1] });
  view.onPointerMove(pointer(200, { clientY: 40 }));
  view.updateHover();
  expect(view.hoverHit).toEqual({ type: "row", rowIndex: 0, cellIndex: 1 });
  const hit = view.hoverHit;
  view.drawFrame = undefined;
  vi.mocked(window.requestAnimationFrame).mockClear();
  view.updateHover();
  expect(view.hoverHit).toBe(hit);
  expect(window.requestAnimationFrame).not.toHaveBeenCalled();
  logs.columns = [{ ...saved[0]!, width: 180 }, ...saved.slice(1)];
  view.updateHover();
  expect(view.hoverHit).toEqual({ type: "row", rowIndex: 0, cellIndex: 0 });
  view.onPointerMove(pointer(160));
  view.updateHover();
  expect(view.hoverHit).toEqual({ type: "header-column", index: 0 });
  logs.columns = [...saved];
  view.updateHover();
  expect(view.hoverHit).toEqual({ type: "header-column", index: 1 });
  view.viewportWidth = 240;
  view.onPointerMove(pointer(200));
  view.updateHover();
  expect(view.headerTitle).toBeUndefined();
  view.setScrollOffsets(150, 0);
  view.updateHover();
  expect(view.headerTitle).toBe("Status (business/status)");
  expect(view.canvas.style.cursor).toBe("pointer");
});

test("leaving, pointer cancellation and touch input clear hover rather than reviving stale coordinates", async () => {
  await mount();
  Object.assign(logs, { sortedIds: [3, 2, 1] });
  const event = pointer(100, { clientY: 65 });
  view.onPointerMove(event);
  view.updateHover();
  expect(view.hoveredRow).toBe(1);
  view.onPointerLeave();
  view.setScrollOffsets(0, 26);
  view.updateHover();
  expect(view.hoverHit).toBeNull();
  view.onPointerMove(event);
  view.onPointerUp({ ...event, type: "pointercancel" });
  view.updateHover();
  expect(view.hoverHit).toBeNull();
  view.onPointerMove({ ...event, pointerType: "touch" });
  view.updateHover();
  expect(view.hoveredRow).toBeNull();
});

test("active column and scrollbar drags suppress row hover and preserve grabbing cursor", async () => {
  await mount();
  Object.assign(logs, { sortedIds: Array.from({ length: 100 }, (_, index) => index + 1) });
  view.onPointerDown(pointer(100));
  view.onPointerMove(pointer(180, { clientY: 65 }));
  view.updateHover();
  expect(view.hoveredRow).toBeNull();
  expect(view.canvas.style.cursor).toBe("grabbing");
  view.cancelColumnDrag();
  view.onPointerDown(pointer(546, { clientY: 40 }));
  view.onPointerMove(pointer(100, { clientY: 65 }));
  view.updateHover();
  expect(view.hoveredRow).toBeNull();
  expect(view.canvas.style.cursor).toBe("grabbing");
  view.onPointerUp(pointer(100, { clientY: 65 }));
  view.updateHover();
  expect(view.hoveredRow).not.toBeNull();
  expect(view.canvas.style.cursor).toBe("pointer");
});

test("drag hands the insertion to saveColumns without sorting rows or opening a menu", async () => {
  await mount();
  drag();
  expect(captured.has(1)).toBe(true);
  expect(view.canvas.style.cursor).toBe("grabbing");
  expect(actions.saveColumns).not.toHaveBeenCalled();
  view.onPointerUp(pointer(420));
  view.onCanvasClick(pointer(420));
  await flush();
  expect(actions.saveColumns).toHaveBeenCalledWith({ from: 0, insertion: 4 });
  expect(logs.sortDesc).toBe(true);
  expect(captured.size).toBe(0);
  expect(actions.columnMenu).not.toHaveBeenCalled();
});

test("a sub-threshold move remains a header click and opens the existing menu", async () => {
  await mount();
  drag(100, 106);
  view.onPointerUp(pointer(106));
  view.onCanvasClick(pointer(106));
  await flush();
  expect(actions.saveColumns).not.toHaveBeenCalled();
  expect(actions.columnMenu).toHaveBeenCalledTimes(1);
  expect(actions.columnMenu).toHaveBeenCalledWith({ index: 0, anchor: { x: 58, y: 32 } });
});

test("cancelled drags suppress the release click even after a delay, without swallowing a fresh click", async () => {
  await mount();
  drag();
  view.onColumnDragKeyDown({ key: "Escape", preventDefault: vi.fn() });
  await vi.advanceTimersByTimeAsync(30);
  view.onPointerUp(pointer(420));
  await vi.advanceTimersByTimeAsync(30);
  view.onCanvasClick(pointer(420));
  await flush();
  expect(actions.columnMenu).not.toHaveBeenCalled();
  view.onPointerDown(pointer(100));
  view.onPointerUp(pointer(100));
  view.onCanvasClick(pointer(100));
  await flush();
  expect(actions.columnMenu).toHaveBeenCalledTimes(1);
});

test("dragging within the original insertion slots is a no-op", async () => {
  await mount();
  drag(100, 120);
  view.onPointerUp(pointer(120));
  await flush();
  expect(actions.saveColumns).not.toHaveBeenCalled();
});

test("ID and add-column headers and secondary mouse buttons cannot start reordering", async () => {
  await mount();
  for (const event of [pointer(20), pointer(470), pointer(100, { button: 2 })]) {
    view.onPointerDown(event);
    view.onPointerMove(pointer(420));
    view.onPointerUp(pointer(420));
  }
  await flush();
  expect(actions.saveColumns).not.toHaveBeenCalled();
});

test.each([true, false])(
  "without column mutation actions menus/reordering are unavailable and resize stays local (persist=%s)",
  async (persist) => {
    await mount({ actions: persist ? { saveColumnWidth: actions.saveColumnWidth } : {} });
    expect(view.hasColumnMenu).toBe(false);
    expect(view.hasAddColumn).toBe(false);
    expect(view.hitTest(470, 14)).toBeNull();
    view.onCanvasClick(pointer(100));
    expect(actions.columnMenu).not.toHaveBeenCalled();
    drag();
    view.onPointerUp(pointer(420));
    expect(captured.size).toBe(0);
    expect(actions.saveColumns).not.toHaveBeenCalled();
    view.onPointerDown(pointer(138));
    const move = new Event("pointermove");
    Object.assign(move, { clientX: 158 });
    window.dispatchEvent(move);
    window.dispatchEvent(new Event("pointerup"));
    await flush();
    expect(view.columnWidth(0)).toBe(100);
    if (persist) expect(actions.saveColumnWidth).toHaveBeenCalledWith(0, 100);
    else expect(actions.saveColumnWidth).not.toHaveBeenCalled();
  },
);

test("duplicate columns share content keys but resize independently", async () => {
  saved = [
    { kind: "uri", width: 140 },
    { kind: "uri", width: 200 },
  ];
  logs.columns = [...saved];
  await mount();
  view.onPointerDown(pointer(198));
  const move = new Event("pointermove");
  Object.assign(move, { clientX: 218 });
  window.dispatchEvent(move);
  expect(view.columnWidth(0)).toBe(160);
  expect(view.columnWidth(1)).toBe(200);
  window.dispatchEvent(new Event("pointerup"));
  await flush();
  expect(actions.saveColumnWidth).toHaveBeenCalledWith(0, 160);
  const row = {
    id: 1,
    created_at: 1,
    updated_at: 2,
    outcome: "success",
    cells: new Map([["uri", { value: "shared" }]]),
  };
  expect(view.displayCellValue(row, 0)).toBe("shared");
  expect(view.displayCellValue(row, 1)).toBe("shared");
});

test.each(["pointercancel", "capture", "escape", "outside"])(
  "%s cancels without saving or leaking pointer capture",
  async (reason) => {
    await mount();
    drag();
    if (reason === "capture") view.cancelColumnDrag(pointer(420));
    else if (reason === "escape")
      view.onColumnDragKeyDown({ key: "Escape", preventDefault: vi.fn() });
    else
      view.onPointerUp(
        pointer(reason === "outside" ? 600 : 420, {
          type: reason === "pointercancel" ? reason : "pointerup",
        }),
      );
    await flush();
    expect(captured.size).toBe(0);
    expect(actions.saveColumns).not.toHaveBeenCalled();
  },
);

test.each(["session", "columns"])("changing %s during a drag cancels it", async (reason) => {
  await mount();
  drag();
  if (reason === "session") logs.sessionId = 8;
  else logs.columns = [...logs.columns].reverse();
  view.onPointerUp(pointer(420));
  await flush();
  expect(captured.size).toBe(0);
  expect(actions.saveColumns).not.toHaveBeenCalled();
});

test("a rejected save releases the saving lock so a fresh drag can start", async () => {
  await mount();
  actions.saveColumns.mockRejectedValueOnce(new Error("denied"));
  drag();
  view.onPointerUp(pointer(420));
  await flush();
  expect(captured.size).toBe(0);
  drag();
  expect(captured.has(1)).toBe(true);
});

test("edge animation scrolls horizontally while keeping vertical position and updates the insertion slot", async () => {
  await mount();
  view.viewportWidth = 240;
  drag(100, 238);
  view.advanceColumnDrag(0);
  view.advanceColumnDrag(16);
  expect(view.scrollLeft).toBeGreaterThan(0);
  expect(view.scrollTop).toBe(0);
  view.onPointerUp(pointer(238));
  await flush();
  expect(actions.saveColumns).toHaveBeenCalledWith({ from: 0, insertion: 2 });
});
