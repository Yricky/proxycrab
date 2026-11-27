import { afterEach, expect, test, vi } from "vitest";
import { windowsStore } from "../stores/windows";
import { openBase64, openJwt, openQrCode, openReplay, openTextDiff } from "./launcher";

const { backend } = vi.hoisted(() => ({ backend: { replay: vi.fn() as unknown } }));
vi.mock("../api/runtime-backend", () => ({
  getBackend: () => backend,
  runtimeBackend: {},
}));
vi.mock("../stores/app", () => ({ appStore: {}, reportError: vi.fn() }));

afterEach(() => {
  windowsStore.windows = [];
  backend.replay = vi.fn();
  vi.unstubAllGlobals();
});

test("replay windows open independently without secure-context crypto", async () => {
  vi.stubGlobal("crypto", {});
  openReplay();
  openReplay();
  const ids = windowsStore.windows.map((win) => win.id);
  expect(ids).toHaveLength(2);
  expect(new Set(ids).size).toBe(2);
  expect(windowsStore.windows.every((win) => win.title === "发送请求")).toBe(true);
  await windowsStore.close(ids[0]!);
  openReplay();
  expect(windowsStore.windows).toHaveLength(2);
  expect(ids).not.toContain(windowsStore.windows[1]!.id);
});

test.each([openBase64, openJwt, openQrCode, openTextDiff])(
  "%s creates independent tool windows, including after closing a window",
  async (openTool) => {
    vi.stubGlobal("crypto", {});
    openTool();
    openTool();
    const [first, second] = windowsStore.windows;
    expect(first!.id).not.toBe(second!.id);
    expect(first!.title).toBe(second!.title);
    expect(first!.props).not.toBe(second!.props);
    first!.props.example = "first window";
    expect(second!.props.example).toBeUndefined();
    await windowsStore.close(first!.id);
    openTool();
    expect(windowsStore.windows).toHaveLength(2);
    expect(windowsStore.windows[1]!.id).not.toBe(first!.id);
    expect(windowsStore.windows[1]!.id).not.toBe(second!.id);
  },
);

test("Base64 prefill belongs to the new window only", () => {
  openBase64({ action: "encode", text: "你好" });
  openBase64({ action: "decode", text: "//4=" });
  openBase64();
  expect(windowsStore.windows.map((win) => win.props.prefill)).toEqual([
    { action: "encode", text: "你好" },
    { action: "decode", text: "//4=" },
    undefined,
  ]);
});

test("replay capability remains required to open a window", () => {
  backend.replay = undefined;
  openReplay();
  expect(windowsStore.windows).toHaveLength(0);
});

test("HAR opens a progress window without starting export and requires read/save capabilities", async () => {
  const { openHarExport } = await import("./launcher");
  const api = backend as typeof backend & Record<string, unknown>;
  const logs = { sessionId: 7, sortedIds: [9, 3], loading: false };
  api.getLog = vi.fn();
  api.fetchBody = vi.fn();
  api.saveFile = vi.fn();
  openHarExport(logs as any);
  expect(windowsStore.windows).toHaveLength(1);
  expect(windowsStore.windows[0]!.title).toBe("导出 HAR");
  expect(windowsStore.windows[0]!.props.logs).toEqual(logs);
  expect(api.getLog).not.toHaveBeenCalled();
  expect(api.saveFile).not.toHaveBeenCalled();
  windowsStore.windows = [];
  api.saveFile = undefined;
  openHarExport(logs as any);
  expect(windowsStore.windows).toHaveLength(0);
  delete api.getLog;
  delete api.fetchBody;
  delete api.saveFile;
});
