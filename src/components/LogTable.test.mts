import { createSSRApp, nextTick, reactive } from "vue";
import { renderToString } from "vue/server-renderer";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Column } from "../api/generated/Column";
import type { LogsStore } from "../stores/logs";

const { backend, openMenuAt, reportError } = vi.hoisted(() => ({
  backend: {
    getSessionView: vi.fn(),
    replaceSessionView: vi.fn() as ReturnType<typeof vi.fn> | undefined,
    listColumnScripts: vi.fn(),
  },
  openMenuAt: vi.fn(),
  reportError: vi.fn(),
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../stores/app", () => ({ appStore: {}, reportError }));
vi.mock("../stores/proxy", () => ({ proxyStore: {} }));
vi.mock("../stores/sessions", () => ({ sessionsStore: {} }));
vi.mock("../stores/dialog", () => ({
  openMenuAt,
  openContextMenu: vi.fn(),
  confirmDialog: vi.fn(),
}));
vi.mock("../windows/launcher", () => ({ openColumnManager: vi.fn(), openLogDetail: vi.fn() }));
vi.mock("../windows/LogDetailWindow.vue", () => ({ default: { render: () => null } }));
import LogTable from "./LogTable.vue";

let saved: Column[];
let logs: LogsStore;
let view: any;
let captured: Set<number>;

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
  backend.getSessionView.mockImplementation(async () => ({ columns: saved }));
  backend.replaceSessionView = vi.fn(async (_sessionId, payload) => {
    saved = payload.columns;
    return { columns: saved };
  });
  backend.listColumnScripts.mockResolvedValue([]);
  logs = reactive({
    sessionId: 7,
    columns: [...saved],
    sortedIds: [],
    rowsById: new Map(),
    sortDesc: true,
    loading: false,
    appliedFilter: { option: null, input: "" },
    setViewportIds: vi.fn(),
    cellError: vi.fn(),
    syncSessionView: vi.fn(async () => {
      logs.columns = saved;
    }),
  }) as unknown as LogsStore;
  captured = new Set();
});

afterEach(() => {
  view?.cancelColumnDrag();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  view = undefined;
});

async function mount() {
  const app = createSSRApp(LogTable, { logs });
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

test("drag saves ordered server column objects and widths, without sorting rows or opening a menu", async () => {
  await mount();
  const original = [...saved];
  drag();
  expect(captured.has(1)).toBe(true);
  expect(view.canvas.style.cursor).toBe("grabbing");
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
  // A concurrent width-only change must be retained rather than overwritten by the gesture snapshot.
  saved = saved.map((column, index) => (index === 0 ? { ...column, width: 95 } : column));
  view.onPointerUp(pointer(420));
  view.onCanvasClick(pointer(420));
  await flush();
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, {
    columns: [original[1], original[2], original[3], { ...original[0], width: 95 }],
  });
  expect(logs.columns).toEqual(saved);
  expect(logs.sortDesc).toBe(true);
  expect(captured.size).toBe(0);
  expect(openMenuAt).not.toHaveBeenCalled();
});

test("a sub-threshold move remains a header click and opens the existing menu", async () => {
  await mount();
  drag(100, 106);
  view.onPointerUp(pointer(106));
  view.onCanvasClick(pointer(106));
  await flush();
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
  expect(openMenuAt).toHaveBeenCalledTimes(1);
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
  expect(openMenuAt).not.toHaveBeenCalled();
  view.onPointerDown(pointer(100));
  view.onPointerUp(pointer(100));
  view.onCanvasClick(pointer(100));
  await flush();
  expect(openMenuAt).toHaveBeenCalledTimes(1);
});

test("dragging within the original insertion slots is a no-op", async () => {
  await mount();
  drag(100, 120);
  view.onPointerUp(pointer(120));
  await flush();
  expect(backend.getSessionView).not.toHaveBeenCalled();
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
});

test("ID and add-column headers and secondary mouse buttons cannot start reordering", async () => {
  await mount();
  for (const event of [pointer(20), pointer(470), pointer(100, { button: 2 })]) {
    view.onPointerDown(event);
    view.onPointerMove(pointer(420));
    view.onPointerUp(pointer(420));
  }
  await flush();
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
});

test("readonly backends cannot reorder but retain local width adjustment", async () => {
  backend.replaceSessionView = undefined;
  await mount();
  drag();
  view.onPointerUp(pointer(420));
  expect(captured.size).toBe(0);
  view.onPointerDown(pointer(138));
  const move = new Event("pointermove");
  Object.assign(move, { clientX: 158 });
  window.dispatchEvent(move);
  window.dispatchEvent(new Event("pointerup"));
  await flush();
  expect(view.columnWidth(0)).toBe(100);
  expect(backend.getSessionView).not.toHaveBeenCalled();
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
    expect(backend.replaceSessionView).not.toHaveBeenCalled();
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
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
});

test("server-side column changes between press and save cannot be overwritten", async () => {
  await mount();
  drag();
  saved = [...saved].reverse();
  view.onPointerUp(pointer(420));
  await flush();
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
  expect(reportError).toHaveBeenCalledWith(expect.any(Error), "保存列顺序失败");
});

test("a Session switch while saving skips synchronization of the newly selected Session", async () => {
  await mount();
  drag();
  view.onPointerUp(pointer(420));
  logs.sessionId = 8;
  await flush();
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, expect.anything());
  expect(logs.syncSessionView).not.toHaveBeenCalled();
});

test("failed writes report the error and leave the displayed order unchanged", async () => {
  await mount();
  backend.replaceSessionView!.mockRejectedValueOnce(new Error("denied"));
  const before = [...logs.columns];
  drag();
  view.onPointerUp(pointer(420));
  await flush();
  expect(reportError).toHaveBeenCalledWith(expect.any(Error), "保存列顺序失败");
  expect(logs.columns).toEqual(before);
  expect(captured.size).toBe(0);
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
  expect(saved.map((column) => column.kind)).toEqual(["uri", "method", "script", "code"]);
});
