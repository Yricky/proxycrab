import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { contextMenuState, openContextMenu, openDropdownMenu, openMenuAt } from "./dialog";

beforeEach(() => {
  vi.stubGlobal("window", { innerWidth: 800, innerHeight: 600 });
});

afterEach(() => {
  contextMenuState.visible = false;
  vi.unstubAllGlobals();
});

function event(): MouseEvent {
  return {
    clientX: 20,
    clientY: 30,
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
  } as unknown as MouseEvent;
}

test("openContextMenu stores an optional hint separately from menu actions", () => {
  const items = [{ label: "Copy" }];
  const mouse = event();
  openContextMenu(mouse, items, "#42 · GET");
  expect(contextMenuState.hint).toBe("#42 · GET");
  expect(contextMenuState.items).toEqual(items);
  expect(contextMenuState.visible).toBe(true);
  expect(mouse.preventDefault).toHaveBeenCalledOnce();
  expect(mouse.stopPropagation).toHaveBeenCalledOnce();
});

test.each(["context", "position", "dropdown"])(
  "a %s menu without a hint clears the previous hint",
  (kind) => {
    openContextMenu(event(), [{ label: "Copy" }], "#42 · GET");
    if (kind === "context") openContextMenu(event(), [{ label: "Other" }]);
    else if (kind === "position") openMenuAt(10, 20, [{ label: "Other" }]);
    else
      openDropdownMenu({ getBoundingClientRect: () => ({ left: 10, bottom: 20 }) } as HTMLElement, [
        { label: "Other" },
      ]);
    expect(contextMenuState.hint).toBe("");
    expect(contextMenuState.items).toEqual([{ label: "Other" }]);
  },
);
