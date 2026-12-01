import { createSSRApp, reactive } from "vue";
import { renderToString } from "vue/server-renderer";
import { beforeEach, expect, test, vi } from "vitest";
import type { Column } from "../api/generated/Column";
import type { LogTableActions } from "./log-table-actions";

const { backend, reportError, openContextMenu, openCellPopup, appStore } = vi.hoisted(() => ({
  backend: {
    getSessionView: vi.fn(),
    replaceSessionView: vi.fn() as ReturnType<typeof vi.fn> | undefined,
    listColumnScripts: vi.fn(),
    subscribeChanges: vi.fn(),
  },
  reportError: vi.fn(),
  openContextMenu: vi.fn(),
  openCellPopup: vi.fn(),
  appStore: { toast: vi.fn() },
}));
vi.mock("../stores/app", () => ({ appStore, reportError }));
vi.mock("../stores/dialog", () => ({
  openContextMenu,
  openCellPopup,
  closeCellPopup: vi.fn(),
  openMenuAt: vi.fn(),
  confirmDialog: vi.fn(),
}));
vi.mock("../stores/sessions", () => ({ sessionsStore: { updateShare: vi.fn() } }));
vi.mock("../windows/launcher", () => ({ openColumnManager: vi.fn() }));
import { useLogTableActions } from "./log-table-actions";

let saved: Column[];
let logs: any;
let actions: LogTableActions;

beforeEach(() => {
  vi.resetAllMocks();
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
    applyFilter: vi.fn(async () => true),
    syncSessionView: vi.fn(async () => {
      logs.columns = saved;
    }),
  });
});

async function mount(): Promise<void> {
  let result: ReturnType<typeof useLogTableActions> | undefined;
  const app = createSSRApp({
    setup() {
      result = useLogTableActions(backend as any, logs);
      return () => null;
    },
  });
  await renderToString(app);
  actions = result!.actions;
}

test("saveColumns reorders server columns and retains a concurrent width-only change", async () => {
  await mount();
  const original = [...saved];
  saved = saved.map((column, index) => (index === 0 ? { ...column, width: 95 } : column));
  await actions.saveColumns!({ from: 0, insertion: 4 });
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, {
    columns: [original[1], original[2], original[3], { ...original[0], width: 95 }],
  });
  expect(logs.columns).toEqual(saved);
  expect(logs.syncSessionView).toHaveBeenCalledWith({ resources: [{ kind: "session_view" }] });
});

test("server-side column changes between drag and save cannot be overwritten", async () => {
  await mount();
  saved = [...saved].reverse();
  await actions.saveColumns!({ from: 0, insertion: 4 });
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
  expect(reportError).toHaveBeenCalledWith(expect.any(Error), "保存列顺序失败");
});

test("a Session switch while saving skips synchronization of the newly selected Session", async () => {
  await mount();
  const pending = actions.saveColumns!({ from: 0, insertion: 4 });
  logs.sessionId = 8;
  await pending;
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, expect.anything());
  expect(logs.syncSessionView).not.toHaveBeenCalled();
});

test("failed writes report the error and leave the displayed order unchanged", async () => {
  await mount();
  backend.replaceSessionView!.mockRejectedValueOnce(new Error("denied"));
  const before = [...logs.columns];
  await actions.saveColumns!({ from: 0, insertion: 4 });
  expect(reportError).toHaveBeenCalledWith(expect.any(Error), "保存列顺序失败");
  expect(logs.columns).toEqual(before);
});

test("saveColumnWidth writes the width into the server column at the same index", async () => {
  await mount();
  await actions.saveColumnWidth!(1, 160);
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, {
    columns: [saved[0], { kind: "uri", width: 160 }, saved[2], saved[3]],
  });
});

test("without a Session write API column mutation actions are unavailable", async () => {
  backend.replaceSessionView = undefined;
  await mount();
  expect(actions.columnMenu).toBeUndefined();
  expect(actions.addColumnMenu).toBeUndefined();
  expect(actions.saveColumns).toBeUndefined();
  expect(actions.saveColumnWidth).toBeUndefined();
  expect(actions.cellMenu).toEqual(expect.any(Function));
  expect(backend.getSessionView).not.toHaveBeenCalled();
});

test.each(["method", "uri", "code", "source", "stage", "script"] as const)(
  "cellMenu applies the %s column and verbatim cell text with regex disabled",
  async (kind) => {
    const column =
      kind === "script"
        ? { kind, script_name: "business/status", width: 120 }
        : { kind, width: 120 };
    logs.columns = [column];
    await mount();
    const value = "a.*[x]\n尾部 ";
    actions.cellMenu!({
      event: {} as MouseEvent,
      rowId: 3,
      cellIndex: 0,
      value,
      anchor: { x: 10, y: 20 },
    });
    const items = openContextMenu.mock.calls[0]![1] as Array<{ label: string; action: () => void }>;
    const item = items.find((item) => item.label === "作为过滤条件");
    expect(item).toBeDefined();
    expect(logs.applyFilter).not.toHaveBeenCalled();
    item!.action();
    expect(logs.applyFilter).toHaveBeenCalledExactlyOnceWith({
      option: {
        kind: "column",
        column: kind === "script" ? { kind, script_name: "business/status" } : { kind },
        regex: false,
      },
      input: value,
    });
  },
);

test("cellMenu keeps filtering available on a readonly share", async () => {
  backend.replaceSessionView = undefined;
  await mount();
  actions.cellMenu!({
    event: {} as MouseEvent,
    rowId: 3,
    cellIndex: 1,
    value: "/a",
    anchor: { x: 10, y: 20 },
  });
  const items = openContextMenu.mock.calls[0]![1] as Array<{ label: string; action: () => void }>;
  const item = items.find((item) => item.label === "作为过滤条件");
  expect(item).toBeDefined();
  item!.action();
  expect(logs.applyFilter).toHaveBeenCalledExactlyOnceWith({
    option: { kind: "column", column: { kind: "uri" }, regex: false },
    input: "/a",
  });
});

test.each([
  { label: "ID", cellIndex: -1, value: "3" },
  { label: "outside columns", cellIndex: null, value: null },
  { label: "missing column", cellIndex: 99, value: "text" },
  { label: "created_at", cellIndex: 0, value: "date" },
  { label: "updated_at", cellIndex: 1, value: "date" },
  { label: "no cell value", cellIndex: 2, value: null },
])("cellMenu hides filtering for $label", async ({ cellIndex, value }) => {
  logs.columns = [
    { kind: "created_at", width: 200 },
    { kind: "updated_at", width: 200 },
    { kind: "uri", width: 140 },
  ];
  await mount();
  actions.cellMenu!({
    event: {} as MouseEvent,
    rowId: 3,
    cellIndex,
    value,
    anchor: { x: 10, y: 20 },
  });
  const items = openContextMenu.mock.calls[0]![1] as Array<{ label: string }>;
  expect(items.map((item) => item.label)).not.toContain("作为过滤条件");
  expect(logs.applyFilter).not.toHaveBeenCalled();
});

test.each([null, "", "GET <tag>\nlong content"])(
  "cellMenu shows log ID and cell content in its hint (value=%j)",
  async (value) => {
    await mount();
    const event = {} as MouseEvent;
    actions.cellMenu!({
      event,
      rowId: 42,
      cellIndex: value === null ? null : 0,
      value,
      anchor: { x: 10, y: 20 },
    });
    expect(openContextMenu).toHaveBeenCalledExactlyOnceWith(
      event,
      expect.any(Array),
      value === null ? "#42" : `#42 · ${value}`,
    );
  },
);

test("cellMenu offers copy / full content / filtering for cells and the share link for the row", async () => {
  await mount();
  const event = { clientX: 1, clientY: 2 } as MouseEvent;
  actions.cellMenu!({ event, rowId: 3, cellIndex: 2, value: "boom", anchor: { x: 10, y: 20 } });
  const items = openContextMenu.mock.calls[0]![1] as Array<{ label: string; action?: () => void }>;
  expect(items.map((item) => item.label)).toEqual([
    "复制",
    "展示完整内容",
    "作为过滤条件",
    "复制聚焦到此行的分享链接",
  ]);
  items[1]!.action!();
  expect(openCellPopup).toHaveBeenCalledWith("boom", 10, 20);

  actions.cellMenu!({ event, rowId: 3, cellIndex: null, value: null, anchor: { x: 10, y: 20 } });
  const rowItems = openContextMenu.mock.calls[1]![1] as Array<{ label: string }>;
  expect(rowItems.map((item) => item.label)).toEqual(["复制聚焦到此行的分享链接"]);
});
