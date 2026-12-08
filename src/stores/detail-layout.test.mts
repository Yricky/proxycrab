import { beforeEach, afterEach, expect, test, vi } from "vitest";
import { defaultDetailTabs } from "../utils/detail-layout";

let storage: Map<string, string>;
const key = "proxycrab.detailLayout";
beforeEach(() => {
  vi.resetModules();
  storage = new Map();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
  });
  vi.stubGlobal("window", new EventTarget());
});
afterEach(() => vi.unstubAllGlobals());

test("save restores weights, groups and configured languages after reload", async () => {
  const { detailLayoutStore } = await import("./detail-layout");
  const tabs = defaultDetailTabs();
  tabs[0]!.columns.push({
    id: "script",
    kind: "script",
    weight: 7,
    scriptName: "data",
    language: "xml",
  });
  detailLayoutStore.save(tabs);
  expect(storage.size).toBe(1);
  vi.resetModules();
  const next = await import("./detail-layout");
  expect(next.detailLayoutStore.tabs).toEqual(tabs);
  tabs[0]!.columns[0]!.weight = 99;
  expect(next.detailLayoutStore.tabs[0]!.columns[0]!.weight).toBe(3);
});

test.each([
  "invalid json",
  JSON.stringify({ version: 2, tabs: [] }),
  JSON.stringify({ version: 1, tabs: null }),
])("invalid storage falls back without overwriting it", async (value) => {
  storage.set(key, value);
  const { detailLayoutStore } = await import("./detail-layout");
  expect(detailLayoutStore.tabs).toEqual(defaultDetailTabs());
  expect(storage.get(key)).toBe(value);
});

test("failed save preserves the current layout and rejects invalid drafts", async () => {
  const { detailLayoutStore } = await import("./detail-layout");
  expect(() => detailLayoutStore.save([{ id: "x", name: "", columns: [] }])).toThrow();
  localStorage.setItem = () => {
    throw new Error("quota");
  };
  expect(() => detailLayoutStore.save([])).toThrow("quota");
  expect(detailLayoutStore.tabs).toEqual(defaultDetailTabs());
});

test("same-origin storage changes synchronize the shared layout", async () => {
  const { detailLayoutStore } = await import("./detail-layout");
  const event = Object.assign(new Event("storage"), {
    key,
    newValue: JSON.stringify({ version: 1, tabs: [] }),
  });
  window.dispatchEvent(event);
  expect(detailLayoutStore.tabs).toEqual([]);
});
