import { h } from "vue";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  compileHostComponent,
  flushHost,
  hostNodes,
  hostText,
  mountHost,
} from "../utils/component-host.mts";
import { defaultDetailTabs, reorder } from "../utils/detail-layout";
import { detailLayoutStore } from "../stores/detail-layout";

const { backend, confirm, reportError, toast } = vi.hoisted(() => ({
  backend: { listColumnScripts: vi.fn(), getLogViews: vi.fn() },
  confirm: vi.fn(),
  reportError: vi.fn(),
  toast: vi.fn(),
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../stores/app", () => ({ appStore: { toast }, reportError }));
vi.mock("../stores/dialog", () => ({ confirmDialog: confirm }));
vi.mock("../utils/api-changes", () => ({ useBackendChanges: vi.fn(), resourceKinds: () => [] }));
vi.mock("../components/CustomSelect.vue", () => ({
  default: {
    props: ["modelValue", "options", "ariaLabel"],
    setup: (props: any) => () =>
      h("select", { value: props.modelValue, options: props.options, label: props.ariaLabel }),
  },
}));
import DetailLayoutWindow from "./DetailLayoutWindow.vue";
compileHostComponent(DetailLayoutWindow, new URL("./DetailLayoutWindow.vue", import.meta.url));
let mounted: Awaited<ReturnType<typeof mountHost>> | undefined;
let saved: ReturnType<typeof vi.fn>;
beforeEach(() => {
  vi.clearAllMocks();
  detailLayoutStore.tabs = defaultDetailTabs();
  backend.listColumnScripts.mockResolvedValue([
    { name: "business/data", display_name: "业务数据", content: "not stored" },
    { name: "trace", content: "source" },
  ]);
  confirm.mockResolvedValue(false);
  saved = vi.fn();
  vi.stubGlobal("localStorage", { setItem: saved, getItem: () => null });
  vi.stubGlobal("window", new EventTarget());
  vi.stubGlobal("document", { activeElement: null });
  vi.stubGlobal("Document", class {});
  vi.stubGlobal("ShadowRoot", class {});
});
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.unstubAllGlobals();
});
async function mount() {
  mounted = await mountHost(DetailLayoutWindow);
  await flushHost();
  return mounted;
}

test("Monaco language is configured in a draft and saved locally with existing script names only", async () => {
  const { view, root } = await mount();
  view.addColumn();
  view.setKind(2, "script");
  view.selected.columns[2].language = "xml";
  await flushHost();
  expect(hostNodes(root).find((node) => node.props.label === "高亮语言")?.props.value).toBe("xml");
  expect(detailLayoutStore.tabs[0]!.columns).toHaveLength(2);
  await view.save();
  expect(detailLayoutStore.tabs[0]!.columns[2]).toMatchObject({
    kind: "script",
    scriptName: "business/data",
    language: "xml",
  });
  expect(saved).toHaveBeenCalledTimes(1);
  expect(saved.mock.calls[0]![1]).not.toContain("not stored");
  expect(backend.getLogViews).not.toHaveBeenCalled();
});

test("tabs, columns, groups and group script references support additions and ordering", async () => {
  const { view } = await mount();
  view.addTab();
  view.selected.name = "业务";
  view.addColumn();
  view.setKind(0, "groups");
  view.selected.columns[0].groups.push(view.newGroup());
  view.selected.columns[0].groups[0].scripts.push("trace");
  reorder(view.selected.columns[0].groups[0].scripts, 1, 0);
  reorder(view.draft, 3, 2);
  await view.save();
  const column = detailLayoutStore.tabs[2]!.columns[0]!;
  expect(detailLayoutStore.tabs[2]!.name).toBe("业务");
  expect(column.kind).toBe("groups");
  if (column.kind === "groups") {
    expect(column.groups).toHaveLength(2);
    expect(column.groups[0]!.scripts).toEqual(["trace", "business/data"]);
  }
});

test("invalid drafts are not saved and restore-defaults waits for explicit save", async () => {
  const { view } = await mount();
  view.selected.name = "";
  await view.save();
  expect(saved).not.toHaveBeenCalled();
  expect(reportError).toHaveBeenCalled();
  view.draft = [];
  view.restoreDefaults();
  expect(saved).not.toHaveBeenCalled();
  expect(view.draft).toEqual(defaultDetailTabs());
});

test("unsaved close and externally changed layouts require confirmation", async () => {
  const { view } = await mount();
  view.selected.name = "草稿";
  expect(await view.confirmClose()).toBe(false);
  detailLayoutStore.tabs[0]!.columns[0]!.weight = 7;
  expect(view.externalChanged).toBe(true);
  await view.save();
  expect(saved).not.toHaveBeenCalled();
  expect(view.selected.name).toBe("草稿");
  confirm.mockResolvedValue(true);
  await view.save();
  expect(saved).toHaveBeenCalledTimes(1);
});

test("reload preserves an unsaved draft until discard is confirmed", async () => {
  const { view } = await mount();
  view.selected.name = "草稿";
  detailLayoutStore.tabs[0]!.name = "外部修改";
  await view.reload();
  expect(view.selected.name).toBe("草稿");
  confirm.mockResolvedValue(true);
  await view.reload();
  expect(view.selected.name).toBe("外部修改");
});

test("saving retains the selected custom tab in the configuration editor", async () => {
  const { view } = await mount();
  view.addTab();
  view.selected.name = "业务";
  await view.save();
  expect(view.selected.name).toBe("业务");
});

test("missing scripts remain visible in the config rather than silently removed", async () => {
  detailLayoutStore.tabs[0]!.columns.push({
    id: "missing",
    weight: 1,
    kind: "script",
    scriptName: "gone",
    language: "json",
  });
  const { view, root } = await mount();
  expect(view.scriptOptions("gone")[0].label).toContain("脚本不存在");
  expect(hostText(root)).not.toContain("weight");
  expect(view.selected.columns[2].scriptName).toBe("gone");
});
