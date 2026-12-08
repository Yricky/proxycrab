import { h, reactive } from "vue";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  compileHostComponent,
  flushHost,
  hostNodes,
  hostText,
  mountHost,
} from "../utils/component-host.mts";
import type { CustomDetailColumn as Column } from "../utils/detail-layout";

const { backend, state } = vi.hoisted(() => ({
  backend: {
    getLogViews: vi.fn() as ReturnType<typeof vi.fn> | undefined,
    listColumnScripts: vi.fn(),
  },
  state: { change: null as ((change: any) => void) | null },
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../utils/api-changes", () => ({
  useBackendChanges: (_backend: unknown, handler: (change: any) => void) => {
    state.change = handler;
  },
  resourceKinds: (change: any) => change.resources.map((resource: any) => resource.kind),
}));
vi.mock("./MonacoEditor.vue", () => ({
  default: {
    props: { modelValue: String, language: String, readonly: Boolean },
    setup: (props: any) => () =>
      h("monaco", { value: props.modelValue, language: props.language, readonly: props.readonly }),
  },
}));
import CustomDetailColumn from "./CustomDetailColumn.vue";
compileHostComponent(CustomDetailColumn, new URL("./CustomDetailColumn.vue", import.meta.url));

let mounted: Awaited<ReturnType<typeof mountHost>> | undefined;
let props: { column: Column; sessionId: number; logId: number; updatedAt: number };
const payload = (cells: string[], exceptions: unknown[] = []) => ({
  rows: [{ id: 9, cells }],
  exceptions,
  columns: [],
});
beforeEach(() => {
  backend.getLogViews = vi.fn().mockResolvedValue(payload(['{"a":1}']));
  backend.listColumnScripts
    .mockReset()
    .mockResolvedValue([{ name: "data", display_name: "业务数据" }]);
  vi.stubGlobal("window", new EventTarget());
});
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.unstubAllGlobals();
});
async function mount(
  column: Column = { id: "c", kind: "script", scriptName: "data", language: "xml", weight: 1 },
) {
  props = reactive({ column, sessionId: 3, logId: 9, updatedAt: 1 });
  mounted = await mountHost(CustomDetailColumn, props);
  await flushHost();
  return mounted;
}

test("queries only existing script names and forwards configured language/read-only mode", async () => {
  const { root } = await mount();
  expect(backend.getLogViews).toHaveBeenCalledWith({
    session_id: 3,
    logs: [{ id: 9 }],
    view: { columns: [{ kind: "script", script_name: "data", width: 100 }] },
  });
  const editor = hostNodes(root).find((node) => node.tag === "monaco")!;
  expect(editor.props).toMatchObject({ language: "xml", readonly: true, value: '{\n  "a": 1\n}' });
  expect(hostText(root)).toContain("业务数据");
  props.column.weight = 7;
  if (props.column.kind === "script") props.column.language = "lua";
  await flushHost();
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
  expect(hostNodes(root).find((node) => node.tag === "monaco")!.props.language).toBe("lua");
});

test("multiple table groups retain duplicate references but compute unique names once", async () => {
  backend.getLogViews!.mockResolvedValue(payload(["OK", "trace-value"]));
  const { root } = await mount({
    id: "g",
    kind: "groups",
    weight: 1,
    groups: [
      { id: "one", name: "定位", scripts: ["trace", "status"] },
      { id: "two", name: "业务", scripts: ["trace"] },
    ],
  });
  expect(
    backend.getLogViews!.mock.calls[0]![0].view.columns.map((column: any) => column.script_name),
  ).toEqual(["status", "trace"]);
  expect(hostNodes(root).filter((node) => node.tag === "table")).toHaveLength(2);
  expect(hostNodes(root).filter((node) => node.tag === "monaco")).toHaveLength(0);
  expect(hostText(root).match(/trace-value/g)).toHaveLength(2);
  if (props.column.kind === "groups") {
    props.column.groups.reverse();
    props.column.groups[0]!.name = "改名";
    props.column.groups[0]!.scripts.push("trace");
  }
  await flushHost();
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
});

test("script errors are local to one row and missing scripts are not removed", async () => {
  backend.getLogViews!.mockResolvedValue(
    payload(
      ["", "42"],
      [{ id: 9, column_index: 0, code: "column_script_error", message: "missing script" }],
    ),
  );
  const { root } = await mount({
    id: "g",
    kind: "groups",
    weight: 1,
    groups: [{ id: "one", name: "组", scripts: ["missing", "valid"] }],
  });
  expect(hostText(root)).toContain("missing script");
  expect(hostText(root)).toContain("42");
  expect(hostNodes(root).filter((node) => node.tag === "tr")).toHaveLength(2);
});

test("capture updates reject old asynchronous values", async () => {
  let resolveOld!: (value: unknown) => void;
  backend.getLogViews!.mockReturnValueOnce(
    new Promise((resolve) => {
      resolveOld = resolve;
    }),
  );
  const { root } = await mount();
  props.updatedAt = 2;
  backend.getLogViews!.mockResolvedValue(payload(["new"]));
  await flushHost();
  resolveOld(payload(["old"]));
  await flushHost();
  expect(hostNodes(root).find((node) => node.tag === "monaco")!.props.value).toBe("new");
});

test("script changes refresh only relevant views; redaction immediately clears old values", async () => {
  const { root } = await mount();
  state.change!({ resources: [{ kind: "column_scripts", names: ["other"] }] });
  await flushHost();
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
  backend.getLogViews!.mockResolvedValue(payload(["changed"]));
  state.change!({ resources: [{ kind: "column_scripts", names: ["data"] }] });
  await flushHost();
  expect(backend.getLogViews).toHaveBeenCalledTimes(2);
  let resolve!: (value: unknown) => void;
  backend.getLogViews!.mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  window.dispatchEvent(new Event("proxycrab-redaction-changed"));
  await flushHost();
  expect(hostNodes(root).some((node) => node.tag === "monaco")).toBe(false);
  resolve(payload(["redacted"]));
  await flushHost();
  expect(hostNodes(root).find((node) => node.tag === "monaco")!.props.value).toBe("redacted");
});

test("missing API capability shows a local hint without calls", async () => {
  backend.getLogViews = undefined;
  const { root } = await mount();
  expect(hostText(root)).toContain("当前接口不支持自定义列");
  expect(hostNodes(root).some((node) => node.tag === "monaco")).toBe(false);
});
