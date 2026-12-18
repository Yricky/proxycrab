import { h, reactive } from "vue";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  compileHostComponent,
  flushHost,
  hostNodes,
  hostText,
  mountHost,
} from "../utils/component-host.mts";
import { defaultDetailTabs } from "../utils/detail-layout";
import { detailLayoutStore } from "../stores/detail-layout";

const {
  backend,
  app,
  reportError,
  addCustomColumn,
  confirmColumnScriptOverwrite,
  openContextMenu,
  openDropdownMenu,
} = vi.hoisted(() => ({
  backend: {
    getLog: vi.fn(),
    getBreakpoint: vi.fn(),
    getLogViews: vi.fn(),
    listColumnScripts: vi.fn(),
    replaceSessionView: vi.fn() as ReturnType<typeof vi.fn> | undefined,
    createColumnScript: vi.fn() as ReturnType<typeof vi.fn> | undefined,
  },
  app: { logDetailTab: "request", toast: vi.fn() },
  reportError: vi.fn(),
  addCustomColumn: vi.fn(),
  confirmColumnScriptOverwrite: vi.fn(),
  openContextMenu: vi.fn(),
  openDropdownMenu: vi.fn(),
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../stores/app", () => ({ appStore: app, reportError }));
vi.mock("../stores/dialog", () => ({ openContextMenu, openDropdownMenu }));
vi.mock("../utils/custom-column-actions", () => ({ addCustomColumn }));
vi.mock("../stores/proxy", () => ({ proxyStore: { isNetlogActive: () => false } }));
vi.mock("../utils/api-changes", () => ({ useBackendChanges: vi.fn(), resourceKinds: () => [] }));
vi.mock("./launcher", () => ({
  openBase64: vi.fn(),
  openInterceptorSnapshot: vi.fn(),
  openModificationValue: vi.fn(),
  openReadonlyViewer: vi.fn(),
  openReplay: vi.fn(),
  confirmColumnScriptOverwrite,
}));
vi.mock("../components/BodyViewer.vue", () => ({
  default: {
    props: ["side", "label", "body", "headers", "target", "revision", "addCustomColumn"],
    setup: (props: any) => () =>
      h("body-viewer", {
        side: props.side,
        target: props.target,
        addCustomColumn: props.addCustomColumn,
      }),
  },
}));
vi.mock("../components/MonacoEditor.vue", () => ({
  default: {
    props: { modelValue: String, language: String, readonly: Boolean },
    setup: (props: any) => () => h("monaco", { value: props.modelValue, language: props.language }),
  },
}));
vi.mock("../components/WebSocketDetail.vue", () => ({
  default: { setup: () => () => h("websocket") },
}));
vi.mock("../components/SegmentedUrl.vue", () => ({ default: { setup: () => () => h("url") } }));
import LogDetailWindow from "./LogDetailWindow.vue";
import CustomDetailColumn from "../components/CustomDetailColumn.vue";
import DetailLayoutEditor from "../components/DetailLayoutEditor.vue";
compileHostComponent(
  DetailLayoutEditor,
  new URL("../components/DetailLayoutEditor.vue", import.meta.url),
);
compileHostComponent(LogDetailWindow, new URL("./LogDetailWindow.vue", import.meta.url));
compileHostComponent(
  CustomDetailColumn,
  new URL("../components/CustomDetailColumn.vue", import.meta.url),
);
let mounted: Awaited<ReturnType<typeof mountHost>> | undefined;
let storage: ReturnType<typeof vi.fn>;
const log = () => ({
  id: 9,
  session_id: 3,
  updated_at: 1,
  created_at: 1,
  outcome: "success",
  stage: "completed",
  error: null,
  source_addr: null,
  request: {
    uri: "https://example.test/?q=hello",
    method: "GET",
    version: "HTTP/2",
    headers: [{ name: "accept", value: "*/*" }],
    body: { type: "text", content: "request", size: 7 },
  },
  response: {
    status: 200,
    status_text: "OK",
    version: "HTTP/2",
    headers: [],
    body: { type: "empty" },
  },
  request_interceptors: [],
  response_interceptors: [],
});
beforeEach(() => {
  vi.clearAllMocks();
  backend.getLog.mockResolvedValue(log());
  backend.listColumnScripts.mockResolvedValue([{ name: "data" }]);
  backend.getLogViews.mockResolvedValue({ rows: [{ id: 9, cells: ["result"] }], exceptions: [] });
  backend.replaceSessionView = vi.fn();
  backend.createColumnScript = vi.fn();
  addCustomColumn.mockResolvedValue({
    status: "created",
    scriptName: "generated/request-body-data",
  });
  confirmColumnScriptOverwrite.mockResolvedValue(true);
  detailLayoutStore.tabs = defaultDetailTabs();
  app.logDetailTab = "request";
  storage = vi.fn();
  vi.stubGlobal("localStorage", { setItem: storage });
  vi.stubGlobal(
    "window",
    Object.assign(new EventTarget(), { setTimeout, clearTimeout, setInterval, clearInterval }),
  );
  vi.stubGlobal("document", {
    hasFocus: () => false,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  });
});
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.unstubAllGlobals();
});
async function mount(props: Record<string, unknown> = { sessionId: 3, logId: 9, editable: true }) {
  mounted = await mountHost(LogDetailWindow, props);
  await flushHost();
  return mounted;
}

test("configurable HTTP tabs render only selected body/custom content", async () => {
  detailLayoutStore.tabs.push({
    id: "custom",
    name: "业务",
    columns: [{ id: "data", kind: "script", scriptName: "data", language: "yaml", weight: 1 }],
  });
  const { view, root } = await mount();
  expect(
    hostNodes(root)
      .filter((node) => node.tag === "body-viewer")
      .map((node) => node.props.side),
  ).toEqual(["request"]);
  expect(backend.getLogViews).not.toHaveBeenCalled();
  view.selectTab("custom");
  await flushHost();
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
  expect(hostNodes(root).filter((node) => node.tag === "body-viewer")).toHaveLength(0);
  expect(hostNodes(root).find((node) => node.tag === "monaco")!.props.language).toBe("yaml");
});

test("mixed/repeated builtins show column-local empty response/interceptor states", async () => {
  backend.getLog.mockResolvedValue({ ...log(), response: null });
  detailLayoutStore.tabs = [
    {
      id: "mixed",
      name: "混合",
      columns: [
        { id: "req1", kind: "request-body", weight: 1 },
        { id: "req2", kind: "request-body", weight: 2 },
        { id: "resp", kind: "response-body", weight: 1 },
        { id: "ints", kind: "interceptors", weight: 1 },
      ],
    },
  ];
  const { root } = await mount();
  expect(hostNodes(root).filter((node) => node.tag === "body-viewer")).toHaveLength(2);
  expect(hostText(root)).toContain("暂无响应");
  expect(hostText(root)).toContain("无拦截器执行记录");
  expect(hostNodes(root).filter((node) => node.props.role === "separator")).toHaveLength(3);
});

test("deleting active tabs falls back and empty layouts keep the config entry", async () => {
  const { view, root } = await mount();
  detailLayoutStore.save([defaultDetailTabs()[1]!]);
  await flushHost();
  expect(view.activeTab).toBe("response");
  detailLayoutStore.save([]);
  await flushHost();
  expect(hostText(root)).toContain("暂无详情 Tab");
  const button = hostNodes(root).find((node) => node.props["aria-label"] === "配置详情布局")!;
  button.props.onClick();
  expect(view.editing).toBe(true);
  expect(view.draft).toHaveLength(1);
});

test("breakpoint detail is isolated from client configuration and retains phase/body targets", async () => {
  detailLayoutStore.tabs = [];
  backend.getBreakpoint.mockResolvedValue({
    breakpoint: { id: 4, phase: "response", remaining_ms: 5000 },
    log: log(),
  });
  const { view, root } = await mount({ breakpointId: 4, editable: true });
  expect(view.activeTab).toBe("response");
  expect(view.tabs.map((tab: any) => tab.id)).toEqual(["request", "response", "modifications"]);
  expect(hostNodes(root).find((node) => node.tag === "body-viewer")!.props.target).toEqual({
    kind: "breakpoint",
    id: 4,
  });
  expect(hostNodes(root).some((node) => node.props["aria-label"] === "配置详情布局")).toBe(false);
  expect(detailLayoutStore.tabs).toEqual([]);
});

test("adds a JSON path column from writable HTTP detail bodies", async () => {
  const { view, root } = await mount();
  const body = hostNodes(root).find((node) => node.tag === "body-viewer")!;
  const target = {
    kind: "json",
    side: "request",
    segments: [{ key: "data" }, { key: "code" }],
  };
  await body.props.addCustomColumn(target);
  expect(addCustomColumn).toHaveBeenCalledWith(backend, {
    sessionId: 3,
    target,
    confirmOverwrite: expect.any(Function),
  });
  const conflict = { scriptName: "generated/x", existing: "old", replacement: "new" };
  await addCustomColumn.mock.lastCall![1].confirmOverwrite(conflict);
  expect(confirmColumnScriptOverwrite).toHaveBeenCalledWith(conflict);
  expect(app.toast).toHaveBeenCalledWith("已添加自定义列：generated/request-body-data", "success");
  expect(view.addingCustomColumn).toBe(false);
});

test("uses existing/cancelled results to avoid duplicate or cancelled updates", async () => {
  const { root } = await mount();
  const body = hostNodes(root).find((node) => node.tag === "body-viewer")!;
  addCustomColumn.mockResolvedValueOnce({
    status: "exists",
    scriptName: "generated/request-body-data",
    column: { kind: "script", script_name: "generated/request-body-data", width: 100 },
  });
  await body.props.addCustomColumn({ kind: "json", side: "request", segments: [] });
  expect(app.toast).toHaveBeenLastCalledWith(
    "该自定义列已存在：generated/request-body-data",
    "info",
  );
  app.toast.mockClear();
  addCustomColumn.mockResolvedValueOnce({ status: "cancelled", scriptName: "generated/x" });
  await body.props.addCustomColumn({ kind: "json", side: "request", segments: [] });
  expect(app.toast).not.toHaveBeenCalled();
});

test("query and header rows expose app context menus with custom column actions", async () => {
  const detail = log();
  detail.request.headers = [{ name: "x-req", value: "1" }];
  detail.response.headers = [{ name: "x-resp", value: "2" }];
  backend.getLog.mockResolvedValue(detail);
  detailLayoutStore.tabs = [
    {
      id: "fields",
      name: "fields",
      columns: [
        { id: "meta", kind: "request-meta", weight: 1 },
        { id: "response-headers", kind: "response-headers", weight: 1 },
      ],
    },
  ];
  app.logDetailTab = "fields";
  const { root } = await mount();
  const rows = hostNodes(root).filter(
    (node) => node.tag === "tr" && typeof node.props.onContextmenu === "function",
  );
  expect(rows).toHaveLength(3);
  const event = {
    currentTarget: { contains: () => false },
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
    clientX: 10,
    clientY: 20,
  } as unknown as MouseEvent;
  const targets = [
    { kind: "query", name: "q" },
    { kind: "header", side: "request", name: "x-req" },
    { kind: "header", side: "response", name: "x-resp" },
  ];
  for (const [index, row] of rows.entries()) {
    row.props.onContextmenu(event);
    const items = openContextMenu.mock.lastCall![1];
    expect(items.map((item: any) => item.label)).toEqual(["编解码", "添加为自定义列"]);
    expect(items[0].children.map((item: any) => item.label)).toEqual([
      "编码base64",
      "尝试base64解码",
    ]);
    await items[1].action();
    expect(addCustomColumn).toHaveBeenLastCalledWith(backend, {
      sessionId: 3,
      target: targets[index],
      confirmOverwrite: expect.any(Function),
    });
  }
});

test("reports JSON column creation failures and hides the entry for breakpoints/readonly", async () => {
  addCustomColumn.mockRejectedValueOnce(new Error("denied"));
  const { root } = await mount();
  const body = hostNodes(root).find((node) => node.tag === "body-viewer")!;
  await body.props.addCustomColumn({
    kind: "json",
    side: "request",
    segments: [],
  });
  expect(reportError).toHaveBeenCalledWith(expect.any(Error), "添加自定义列失败");

  backend.getBreakpoint.mockResolvedValue({
    breakpoint: { id: 4, phase: "response", remaining_ms: 5000 },
    log: log(),
  });
  mounted?.app.unmount();
  mounted = undefined;
  const breakpointMount = await mount({ breakpointId: 4, editable: true });
  expect(
    hostNodes(breakpointMount.root).find((node) => node.tag === "body-viewer")!.props
      .addCustomColumn,
  ).toBeUndefined();
  mounted?.app.unmount();
  mounted = undefined;

  backend.replaceSessionView = undefined;
  const readonlyMount = await mount();
  expect(
    hostNodes(readonlyMount.root).find((node) => node.tag === "body-viewer")!.props.addCustomColumn,
  ).toBeUndefined();
  const readonlyRows = hostNodes(readonlyMount.root).filter(
    (node) => node.tag === "tr" && typeof node.props.onContextmenu === "function",
  );
  expect(readonlyRows.length).toBeGreaterThan(0);
  readonlyRows[0]!.props.onContextmenu({
    currentTarget: { contains: () => false },
  } as unknown as MouseEvent);
  expect(openContextMenu.mock.lastCall![1].map((item: any) => item.label)).toEqual(["编解码"]);
});

test("only inline ordinary HTTP detail exposes layout editing", async () => {
  const { view, root } = await mount({ sessionId: 3, logId: 9 });
  expect(hostNodes(root).some((node) => node.props["aria-label"] === "配置详情布局")).toBe(false);
  view.beginEditing();
  expect(view.editing).toBe(false);
});

test("WebSocket detail never exposes inline layout editing", async () => {
  backend.getLog.mockResolvedValue({
    ...log(),
    request: { ...log().request, version: "WebSocket/13" },
  });
  const { view, root } = await mount();
  view.beginEditing();
  expect(view.editing).toBe(false);
  expect(hostNodes(root).some((node) => node.props["aria-label"] === "配置详情布局")).toBe(false);
});

test("editing replaces real content with all column configs and saves an isolated draft", async () => {
  const { view, root } = await mount();
  hostNodes(root)
    .find((node) => node.props["aria-label"] === "配置详情布局")!
    .props.onClick();
  await flushHost();
  expect(view.editing).toBe(true);
  expect(hostNodes(root).filter((node) => node.tag === "body-viewer")).toHaveLength(0);
  expect(
    hostNodes(root).filter((node) => String(node.props.class).includes("dl-panel-head")),
  ).toHaveLength(2);
  expect(hostNodes(root).filter((node) => node.props["aria-label"] === "添加列")).toHaveLength(3);
  expect(hostNodes(root).some((node) => node.props["aria-label"] === "保存详情布局")).toBe(true);
  expect(hostNodes(root).some((node) => node.props["aria-label"] === "丢弃详情布局更改")).toBe(
    true,
  );
  view.draft[0].name = "草稿";
  expect(detailLayoutStore.tabs[0]!.name).toBe("请求");
  view.saveLayout();
  await flushHost();
  expect(view.editing).toBe(false);
  expect(detailLayoutStore.tabs[0]!.name).toBe("草稿");
  expect(storage).toHaveBeenCalledTimes(1);
  expect(hostNodes(root).filter((node) => node.tag === "body-viewer")).toHaveLength(1);
});

test("discard and switching requests leave storage and saved layouts unchanged", async () => {
  const props = reactive({ sessionId: 3, logId: 9, editable: true });
  const { view } = await mount(props);
  view.beginEditing();
  view.draft[0].name = "不要保存";
  view.discardLayout();
  expect(view.editing).toBe(false);
  expect(detailLayoutStore.tabs).toEqual(defaultDetailTabs());
  view.beginEditing();
  view.draft[0].name = "另一个草稿";
  props.logId = 10;
  await flushHost();
  expect(view.editing).toBe(false);
  expect(detailLayoutStore.tabs).toEqual(defaultDetailTabs());
  expect(storage).not.toHaveBeenCalled();
});

test("tab additions, duplicate names, deletion fallback and last-tab protection", async () => {
  const { view } = await mount();
  view.beginEditing();
  view.addTab();
  expect(view.currentTab.name).toBe("新 Tab");
  expect(view.currentTab.columns).toEqual([]);
  view.editableTab.name = "请求";
  view.saveLayout();
  expect(detailLayoutStore.tabs.filter((tab) => tab.name === "请求")).toHaveLength(2);
  view.beginEditing();
  const id = view.activeTab;
  view.removeTab(id);
  expect(view.activeTab).toBe("modifications");
  view.removeTab("request");
  view.removeTab("response");
  view.removeTab("modifications");
  expect(view.draft).toHaveLength(1);
  expect(view.activeTab).toBe("modifications");
  view.saveLayout();
  expect(detailLayoutStore.tabs).toHaveLength(1);
});

test("invalid names and storage failures keep editing open without changing saved layouts", async () => {
  const { view } = await mount();
  view.beginEditing();
  view.draft[0].name = "  ";
  view.saveLayout();
  expect(reportError).toHaveBeenCalled();
  expect(storage).not.toHaveBeenCalled();
  expect(view.editing).toBe(true);
  view.draft[0].name = "有效名称";
  storage.mockImplementation(() => {
    throw new Error("storage unavailable");
  });
  view.saveLayout();
  expect(view.editing).toBe(true);
  expect(detailLayoutStore.tabs).toEqual(defaultDetailTabs());
});

test("editing a custom tab config does not mount or evaluate custom content", async () => {
  detailLayoutStore.tabs[0]!.columns = [
    { id: "custom", kind: "script", scriptName: "data", language: "json", weight: 1 },
  ];
  const { view, root } = await mount();
  backend.getLogViews.mockClear();
  view.beginEditing();
  view.currentTab.columns[0].language = "xml";
  await flushHost();
  expect(backend.getLogViews).not.toHaveBeenCalled();
  expect(hostNodes(root).filter((node) => node.tag === "monaco")).toHaveLength(0);
  view.discardLayout();
  expect(detailLayoutStore.tabs[0]!.columns[0]).toMatchObject({ language: "json" });
});

function dragEvent() {
  let captured = false;
  const handle = {
    previousElementSibling: { getBoundingClientRect: () => ({ width: 200 }) },
    nextElementSibling: { getBoundingClientRect: () => ({ width: 400 }) },
    setPointerCapture: () => {
      captured = true;
    },
    hasPointerCapture: () => captured,
    releasePointerCapture: () => {
      captured = false;
    },
  };
  return { button: 0, pointerId: 1, clientX: 200, currentTarget: handle, preventDefault: vi.fn() };
}
function pointer(type: string, clientX = 300) {
  window.dispatchEvent(Object.assign(new Event(type), { pointerId: 1, clientX }));
}

test("divider changes only its adjacent weights and persists only on release", async () => {
  detailLayoutStore.tabs = [
    {
      id: "three",
      name: "三个",
      columns: [
        { id: "a", kind: "request-meta", weight: 1 },
        { id: "b", kind: "request-body", weight: 2 },
        { id: "c", kind: "response-body", weight: 4 },
      ],
    },
  ];
  const { view } = await mount();
  view.startSplit(dragEvent(), 0);
  pointer("pointermove");
  expect(detailLayoutStore.tabs[0]!.columns.map((column) => column.weight)).toEqual([1.5, 1.5, 4]);
  expect(storage).not.toHaveBeenCalled();
  pointer("pointerup");
  expect(storage).toHaveBeenCalledTimes(1);
});

test("cancelled/unmounted divider gestures restore weights without persistence", async () => {
  const { view } = await mount();
  view.startSplit(dragEvent(), 0);
  pointer("pointermove");
  pointer("pointercancel");
  expect(detailLayoutStore.tabs[0]!.columns.map((column) => column.weight)).toEqual([3, 2]);
  view.startSplit(dragEvent(), 0);
  pointer("pointermove");
  mounted!.app.unmount();
  mounted = undefined;
  expect(detailLayoutStore.tabs[0]!.columns.map((column) => column.weight)).toEqual([3, 2]);
  expect(storage).not.toHaveBeenCalled();
});
