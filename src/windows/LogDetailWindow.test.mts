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

const { backend, app, openLayout } = vi.hoisted(() => ({
  backend: {
    getLog: vi.fn(),
    getBreakpoint: vi.fn(),
    getLogViews: vi.fn(),
    listColumnScripts: vi.fn(),
  },
  app: { logDetailTab: "request", toast: vi.fn() },
  openLayout: vi.fn(),
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../stores/app", () => ({ appStore: app, reportError: vi.fn() }));
vi.mock("../stores/proxy", () => ({ proxyStore: { isNetlogActive: () => false } }));
vi.mock("../utils/api-changes", () => ({ useBackendChanges: vi.fn(), resourceKinds: () => [] }));
vi.mock("./launcher", () => ({
  openDetailLayout: openLayout,
  openBase64: vi.fn(),
  openInterceptorSnapshot: vi.fn(),
  openModificationValue: vi.fn(),
  openReadonlyViewer: vi.fn(),
  openReplay: vi.fn(),
}));
vi.mock("../components/BodyViewer.vue", () => ({
  default: {
    props: ["side", "label", "body", "headers", "target", "revision"],
    setup: (props: any) => () => h("body-viewer", { side: props.side, target: props.target }),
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
  detailLayoutStore.tabs = defaultDetailTabs();
  app.logDetailTab = "request";
  storage = vi.fn();
  vi.stubGlobal("localStorage", { setItem: storage });
  vi.stubGlobal(
    "window",
    Object.assign(new EventTarget(), { setTimeout, clearTimeout, setInterval, clearInterval }),
  );
  vi.stubGlobal("document", { hasFocus: () => false });
});
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.unstubAllGlobals();
});
async function mount(props: Record<string, unknown> = { sessionId: 3, logId: 9 }) {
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
  expect(openLayout).toHaveBeenCalled();
});

test("breakpoint detail is isolated from client configuration and retains phase/body targets", async () => {
  detailLayoutStore.tabs = [];
  backend.getBreakpoint.mockResolvedValue({
    breakpoint: { id: 4, phase: "response", remaining_ms: 5000 },
    log: log(),
  });
  const { view, root } = await mount({ breakpointId: 4 });
  expect(view.activeTab).toBe("response");
  expect(view.tabs.map((tab: any) => tab.id)).toEqual(["request", "response", "modifications"]);
  expect(hostNodes(root).find((node) => node.tag === "body-viewer")!.props.target).toEqual({
    kind: "breakpoint",
    id: 4,
  });
  expect(hostNodes(root).some((node) => node.props["aria-label"] === "配置详情布局")).toBe(false);
  expect(detailLayoutStore.tabs).toEqual([]);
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
