import { h, reactive } from "vue";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { compileHostComponent, flushHost, hostNodes, mountHost } from "../utils/component-host.mts";
import { defaultDetailTabs, reorder, type DetailTab } from "../utils/detail-layout";

const { backend, reportError } = vi.hoisted(() => ({
  backend: { listColumnScripts: vi.fn(), getLogViews: vi.fn() },
  reportError: vi.fn(),
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../stores/app", () => ({ reportError }));
vi.mock("../utils/api-changes", () => ({ useBackendChanges: vi.fn(), resourceKinds: () => [] }));
vi.mock("./CustomSelect.vue", () => ({
  default: {
    props: ["modelValue", "options", "ariaLabel"],
    setup: (props: any) => () =>
      h("select", { value: props.modelValue, options: props.options, label: props.ariaLabel }),
  },
}));
import DetailLayoutEditor from "./DetailLayoutEditor.vue";
compileHostComponent(DetailLayoutEditor, new URL("./DetailLayoutEditor.vue", import.meta.url));
let mounted: Awaited<ReturnType<typeof mountHost>> | undefined;
beforeEach(() => {
  vi.clearAllMocks();
  backend.listColumnScripts.mockResolvedValue([
    { name: "business/data", display_name: "业务数据" },
    { name: "trace" },
  ]);
  vi.stubGlobal("window", new EventTarget());
});
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.unstubAllGlobals();
});
async function mount(tab: DetailTab = defaultDetailTabs()[0]!) {
  const draft = reactive(tab);
  mounted = await mountHost(DetailLayoutEditor, { tab: draft });
  await flushHost();
  return { ...mounted, draft };
}
test("every column has a config and each boundary inserts a default column in place", async () => {
  const { view, root, draft } = await mount();
  const inserts = hostNodes(root).filter((node) => node.props["aria-label"] === "添加列");
  expect(inserts).toHaveLength(3);
  inserts[1]!.props.onClick();
  expect(draft.columns.map((column) => column.kind)).toEqual([
    "request-meta",
    "request-meta",
    "request-body",
  ]);
  expect(draft.columns[1]!.weight).toBe(1);
  view.addColumn(0);
  view.addColumn(draft.columns.length);
  await flushHost();
  expect(hostNodes(root).filter((node) => node.props.label === "内容类型")).toHaveLength(5);
  while (draft.columns.length) view.removeColumn(0);
  await flushHost();
  expect(hostNodes(root).filter((node) => node.props["aria-label"] === "添加列")).toHaveLength(1);
});
test("column deletion belongs to the title and is separate from the drag button", async () => {
  const { root, draft } = await mount();
  const titles = hostNodes(root).filter((node) => node.props.class === "dl-seg");
  const deletes = hostNodes(root).filter((node) => node.props["aria-label"] === "删除列");
  expect(deletes).toHaveLength(2);
  expect(titles.every((title) => title.tag === "div")).toBe(true);
  expect(deletes[0]!.parent).toBe(titles[0]);
  expect(
    hostNodes(titles[0]!).some(
      (node) => node.props.class === "dl-seg-drag" && node.props.onPointerdown,
    ),
  ).toBe(true);
  const stopPropagation = vi.fn();
  deletes[0]!.props.onPointerdown({ stopPropagation });
  expect(stopPropagation).toHaveBeenCalledTimes(1);
  deletes[0]!.props.onClick();
  await flushHost();
  expect(draft.columns.map((column) => column.kind)).toEqual(["request-body"]);
  const panel = hostNodes(root).find((node) => node.props.class === "dl-panel-head")!;
  expect(hostNodes(panel).some((node) => node.props["aria-label"] === "删除列")).toBe(false);
});

test("script languages and groups use existing names without reading computed values", async () => {
  const { view, root, draft } = await mount();
  view.setKind(0, "script");
  view.setKind(1, "groups");
  const script = draft.columns[0] as any;
  const groups = draft.columns[1] as any;
  script.language = "xml";
  groups.groups.push(view.newGroup());
  groups.groups[0].scripts.push("trace");
  reorder(groups.groups[0].scripts, 1, 0);
  await flushHost();
  expect(hostNodes(root).find((node) => node.props.label === "高亮语言")?.props.value).toBe("xml");
  expect(script.scriptName).toBe("business/data");
  expect(groups.groups[0].scripts).toEqual(["trace", "business/data"]);
  expect(view.scriptOptions("gone")[0].label).toContain("脚本不存在");
  expect(backend.getLogViews).not.toHaveBeenCalled();
});
test("script options are absent when the backend does not provide the corresponding API", async () => {
  const list = backend.listColumnScripts;
  backend.listColumnScripts = undefined as any;
  try {
    const { view } = await mount();
    expect(view.kindOptions.map((option: any) => option.value)).not.toContain("script");
    expect(view.kindOptions.map((option: any) => option.value)).not.toContain("groups");
  } finally {
    backend.listColumnScripts = list;
  }
});
test("adjacent resize stays in the draft, preserves the pair and rolls back on cancellation", async () => {
  const { view, draft } = await mount();
  let captured = false;
  const handle = {
    parentElement: {
      previousElementSibling: { getBoundingClientRect: () => ({ width: 300 }) },
      nextElementSibling: { getBoundingClientRect: () => ({ width: 200 }) },
    },
    setPointerCapture: () => {
      captured = true;
    },
    hasPointerCapture: () => captured,
    releasePointerCapture: () => {
      captured = false;
    },
  };
  view.startResize(
    { button: 0, pointerId: 1, clientX: 300, currentTarget: handle, preventDefault: vi.fn() },
    0,
  );
  window.dispatchEvent(Object.assign(new Event("pointermove"), { pointerId: 1, clientX: 250 }));
  expect(draft.columns.map((column) => column.weight)).toEqual([2.5, 2.5]);
  window.dispatchEvent(Object.assign(new Event("pointerup"), { pointerId: 1 }));
  expect(captured).toBe(false);
  view.startResize(
    { button: 0, pointerId: 1, clientX: 300, currentTarget: handle, preventDefault: vi.fn() },
    0,
  );
  window.dispatchEvent(Object.assign(new Event("pointermove"), { pointerId: 1, clientX: 350 }));
  window.dispatchEvent(Object.assign(new Event("pointercancel"), { pointerId: 1 }));
  expect(draft.columns.map((column) => column.weight)).toEqual([2.5, 2.5]);
});
