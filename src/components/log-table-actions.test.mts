import { createSSRApp, reactive } from "vue";
import { renderToString } from "vue/server-renderer";
import { beforeEach, expect, test, vi } from "vitest";
import type { Column } from "../api/generated/Column";
import type { LogTableActions } from "./log-table-actions";
import type { MenuItem } from "../stores/dialog";
import type { SessionFilter } from "../api/generated/SessionFilter";
import { dslString } from "../utils/filter-dsl";

const { backend, reportError, openContextMenu, openCellPopup, appStore } = vi.hoisted(() => ({
  backend: {
    getSessionView: vi.fn(),
    replaceSessionView: vi.fn() as ReturnType<typeof vi.fn> | undefined,
    listColumnScripts: vi.fn(),
    validateFilterDsl: vi.fn() as ReturnType<typeof vi.fn> | undefined,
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
  backend.validateFilterDsl = vi.fn();
  logs = reactive({
    sessionId: 7,
    columns: [...saved],
    appliedFilter: { option: null, input: "" },
    rowsById: new Map([[3, { id: 3, created_at: 1796128571123, updated_at: 1796128571987 }]]),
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

function filterMenu(cellIndex: number | null, value: string | null): MenuItem | undefined {
  actions.cellMenu!({
    event: {} as MouseEvent,
    rowId: 3,
    cellIndex,
    value,
    anchor: { x: 10, y: 20 },
  });
  const items = openContextMenu.mock.lastCall![1] as MenuItem[];
  return items.find((item) => item.label === "作为过滤条件");
}

const textLabels = [
  "精确匹配",
  "精确排除",
  "当前条件&精确匹配",
  "当前条件&精确排除",
  "当前条件 or 精确匹配",
  "当前条件 or 精确排除",
];
const numericLabels = [
  "≥此项",
  "≤此项",
  "当前条件&≥此项",
  "当前条件&≤此项",
  "当前条件 or ≥此项",
  "当前条件 or ≤此项",
];

test.each(["method", "uri", "code", "source", "stage", "script"] as const)(
  "cellMenu offers six exact predicates for %s, preserving literal contents",
  async (kind) => {
    logs.columns = [
      kind === "script"
        ? { kind, script_name: "business/status", width: 120 }
        : { kind, width: 120 },
    ];
    logs.appliedFilter = { option: { kind: "dsl" }, input: "@uri('old') | @method('POST')" };
    await mount();
    const value = "a.*[x]'\"\\\n尾部 ";
    const item = filterMenu(0, value)!;
    expect(item.children?.map((child) => child.label)).toEqual(textLabels);
    expect(item.action).toBeUndefined();
    expect(logs.applyFilter).not.toHaveBeenCalled();
    const id = kind === "script" ? "business/status" : `@${kind}`;
    const exact = `${id}(ext${dslString(value)})`;
    const conditions = [
      exact,
      `!${exact}`,
      `(${logs.appliedFilter.input}) & ${exact}`,
      `(${logs.appliedFilter.input}) & !${exact}`,
      `(${logs.appliedFilter.input}) | ${exact}`,
      `(${logs.appliedFilter.input}) | !${exact}`,
    ];
    item.children!.forEach((child, index) => {
      child.action!();
      expect(logs.applyFilter).toHaveBeenLastCalledWith({
        option: { kind: "dsl" },
        input: conditions[index],
      });
    });
  },
);

test.each(["id", "created_at", "updated_at"] as const)(
  "cellMenu generates inclusive raw numeric bounds for %s",
  async (kind) => {
    logs.columns = [{ kind: kind === "id" ? "uri" : kind, width: 200 }];
    logs.appliedFilter = { option: { kind: "dsl" }, input: "@method(ext'POST')" };
    await mount();
    const item = filterMenu(
      kind === "id" ? -1 : 0,
      kind === "id" ? "3" : "2026-12-01 20:36:11 GMT+08:00",
    )!;
    expect(item.children?.map((child) => child.label)).toEqual(numericLabels);
    const value = kind === "id" ? 3 : logs.rowsById.get(3)[kind];
    const higher = `@${kind} >= ${value}`;
    const lower = `@${kind} <= ${value}`;
    const conditions = [
      higher,
      lower,
      `(${logs.appliedFilter.input}) & ${higher}`,
      `(${logs.appliedFilter.input}) & ${lower}`,
      `(${logs.appliedFilter.input}) | ${higher}`,
      `(${logs.appliedFilter.input}) | ${lower}`,
    ];
    item.children!.forEach((child, index) => {
      child.action!();
      expect(logs.applyFilter).toHaveBeenLastCalledWith({
        option: { kind: "dsl" },
        input: conditions[index],
      });
    });
  },
);

test.each([
  { filter: { option: null, input: "unused" }, expression: "" },
  { filter: { option: { kind: "dsl" }, input: "  \n " }, expression: "" },
  {
    filter: { option: { kind: "column", column: { kind: "uri" }, regex: false }, input: "" },
    expression: "",
  },
  {
    filter: { option: { kind: "column", column: { kind: "uri" }, regex: false }, input: "old" },
    expression: "@uri('old')",
  },
  {
    filter: { option: { kind: "column", column: { kind: "uri" }, regex: true }, input: "^old" },
    expression: "@uri(reg'^old')",
  },
  {
    filter: { option: { kind: "script", script_name: "business/filter" }, input: "" },
    expression: "#business/filter('')",
  },
] as Array<{ filter: SessionFilter; expression: string }>)(
  "combination converts the applied filter: $filter",
  async ({ filter, expression }) => {
    logs.appliedFilter = filter;
    await mount();
    const children = filterMenu(1, "/a")!.children!;
    const atom = "@uri(ext'/a')";
    for (const [index, op, exclude] of [
      [2, "&", false],
      [3, "&", true],
      [4, "|", false],
      [5, "|", true],
    ] as const) {
      children[index]!.action!();
      const condition = `${exclude ? "!" : ""}${atom}`;
      expect(logs.applyFilter).toHaveBeenLastCalledWith({
        option: { kind: "dsl" },
        input: expression ? `(${expression}) ${op} ${condition}` : condition,
      });
    }
  },
);

test("cellMenu keeps local DSL filtering on readonly shares", async () => {
  backend.replaceSessionView = undefined;
  await mount();
  filterMenu(1, "/a")!.children![0]!.action!();
  expect(logs.applyFilter).toHaveBeenCalledExactlyOnceWith({
    option: { kind: "dsl" },
    input: "@uri(ext'/a')",
  });
});

test("missing DSL API hides filtering and switching Sessions invalidates an open filter menu", async () => {
  backend.validateFilterDsl = undefined;
  await mount();
  expect(filterMenu(1, "/a")).toBeUndefined();
  backend.validateFilterDsl = vi.fn();
  const item = filterMenu(1, "/a")!;
  logs.sessionId = 8;
  item.children![0]!.action!();
  expect(logs.applyFilter).not.toHaveBeenCalled();
});

test.each([
  { label: "outside columns", cellIndex: null, value: null },
  { label: "missing column", cellIndex: 99, value: "text" },
  { label: "no cell value", cellIndex: 2, value: null },
])("cellMenu hides filtering for $label", async ({ cellIndex, value }) => {
  await mount();
  expect(filterMenu(cellIndex, value)).toBeUndefined();
  expect(logs.applyFilter).not.toHaveBeenCalled();
});

test("time filtering requires cached raw metadata; zero timestamps and empty strings are valid", async () => {
  logs.columns = [{ kind: "created_at", width: 200 }];
  logs.rowsById.clear();
  await mount();
  expect(filterMenu(0, "date")).toBeUndefined();
  logs.rowsById.set(3, { id: 3, created_at: 0 });
  filterMenu(0, "date")!.children![0]!.action!();
  expect(logs.applyFilter).toHaveBeenLastCalledWith({
    option: { kind: "dsl" },
    input: "@created_at >= 0",
  });
  logs.columns = [{ kind: "uri", width: 140 }];
  filterMenu(0, "")!.children![0]!.action!();
  expect(logs.applyFilter).toHaveBeenLastCalledWith({
    option: { kind: "dsl" },
    input: "@uri(ext'')",
  });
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
