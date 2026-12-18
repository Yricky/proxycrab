import { afterEach, expect, test, vi } from "vitest";
import { compileHostComponent, flushHost, hostNodes, mountHost } from "../utils/component-host.mts";

const { windowsStore } = vi.hoisted(() => ({ windowsStore: { close: vi.fn(async () => true) } }));
vi.mock("../stores/windows", () => ({ windowsStore }));
vi.mock("../components/MonacoDiffEditor.vue", async () => {
  const { h } = await import("vue");
  return {
    default: {
      props: { original: String, modified: String, language: String, options: Object },
      setup: (props: any) => () =>
        h("monaco-diff", {
          original: props.original,
          modified: props.modified,
          language: props.language,
        }),
    },
  };
});
import ScriptOverwriteWindow from "./ScriptOverwriteWindow.vue";
compileHostComponent(
  ScriptOverwriteWindow,
  new URL("./ScriptOverwriteWindow.vue", import.meta.url),
);

let mounted: Awaited<ReturnType<typeof mountHost>> | undefined;
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.clearAllMocks();
});

async function mount(resolve = vi.fn()) {
  mounted = await mountHost(ScriptOverwriteWindow, {
    windowId: "overwrite-1",
    scriptName: "generated/demo-0123456789ab",
    existing: "return 'old'",
    replacement: "return 'new'",
    resolve,
  });
  await flushHost();
  return { root: mounted.root, resolve };
}

test("shows the side-by-side Lua diff and resolves true after confirming overwrite", async () => {
  const resolve = vi.fn();
  const { root } = await mount(resolve);
  expect(hostNodes(root).find((node) => node.tag === "monaco-diff")!.props).toMatchObject({
    original: "return 'old'",
    modified: "return 'new'",
    language: "lua",
  });
  const view = mounted!.view;
  view.decide(true);
  expect(resolve).toHaveBeenCalledWith(true);
  expect(windowsStore.close).toHaveBeenCalledWith("overwrite-1");
});

test("resolves false on cancel and when the window is closed/unmounted", async () => {
  const resolve = vi.fn();
  await mount(resolve);
  mounted!.view.decide(false);
  expect(resolve).toHaveBeenLastCalledWith(false);
  expect(windowsStore.close).toHaveBeenCalledWith("overwrite-1");

  vi.clearAllMocks();
  const resolveOnClose = vi.fn();
  mounted!.app.unmount();
  mounted = await mountHost(ScriptOverwriteWindow, {
    windowId: "overwrite-2",
    scriptName: "generated/demo-0123456789ab",
    existing: "old",
    replacement: "new",
    resolve: resolveOnClose,
  });
  await flushHost();
  mounted.app.unmount();
  mounted = undefined;
  expect(resolveOnClose).toHaveBeenCalledWith(false);
  expect(windowsStore.close).not.toHaveBeenCalled();
});
