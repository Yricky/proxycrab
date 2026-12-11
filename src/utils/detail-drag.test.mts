import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { h } from "vue";
import { useDetailDrag } from "./detail-drag";
import { mountHost } from "./component-host.mts";

let mounted: Awaited<ReturnType<typeof mountHost>> | undefined;
let drag: ReturnType<typeof useDetailDrag>;
let frames: Map<number, FrameRequestCallback>;
let overlays: any[];
function rect(x: number, y: number, width: number, height: number) {
  return { left: x, top: y, right: x + width, bottom: y + height, width, height };
}
function element() {
  return { style: {} as any, classList: { add: vi.fn() }, setAttribute: vi.fn(), remove: vi.fn() };
}
function fixture(axis = "x") {
  const scope: any = {
    dataset: { dragAxis: axis },
    parentElement: null,
    overflowX: axis === "x" ? "auto" : "visible",
    overflowY: axis === "y" ? "auto" : "visible",
    scrollLeft: 0,
    scrollTop: 0,
    clientWidth: 300,
    clientHeight: 150,
    scrollWidth: 600,
    scrollHeight: 300,
    getBoundingClientRect: () => rect(0, 0, 300, 150),
  };
  const rows = [0, 1, 2].map((index) => ({
    dataset: { dragIndex: String(index) },
    isConnected: true,
    closest: (selector: string) => (selector === "[data-drag-scope]" ? scope : null),
    getBoundingClientRect: () =>
      axis === "x"
        ? rect(index * 100 - scope.scrollLeft, 0, 100, 30)
        : rect(0, index * 50 - scope.scrollTop, 300, 50),
    cloneNode: element,
  }));
  scope.querySelectorAll = () => rows;
  const handle: any = {
    closest: (selector: string) =>
      selector === "[data-drag-scope]" ? scope : selector === "[data-drag-index]" ? rows[0] : null,
  };
  const down: any = { button: 0, pointerId: 1, clientX: 25, clientY: 15, currentTarget: handle };
  return { scope, rows, down };
}
function pointer(type: string, x = 260, y = 15, pointerId = 1) {
  window.dispatchEvent(
    Object.assign(new Event(type, { cancelable: true }), { pointerId, clientX: x, clientY: y }),
  );
}
function frame(time: number) {
  const callbacks = [...frames.values()];
  frames.clear();
  callbacks.forEach((callback) => callback(time));
}
beforeEach(async () => {
  overlays = [];
  frames = new Map();
  let sequence = 0;
  vi.stubGlobal(
    "window",
    Object.assign(new EventTarget(), {
      requestAnimationFrame: (callback: FrameRequestCallback) => {
        const id = ++sequence;
        frames.set(id, callback);
        return id;
      },
      cancelAnimationFrame: (id: number) => frames.delete(id),
    }),
  );
  vi.stubGlobal("document", {
    body: { appendChild: (node: any) => overlays.push(node) },
    createElement: element,
  });
  vi.stubGlobal("getComputedStyle", (node: any) => ({
    overflowX: node.overflowX ?? "visible",
    overflowY: node.overflowY ?? "visible",
  }));
  mounted = await mountHost({
    setup() {
      drag = useDetailDrag();
      return () => h("div");
    },
  });
});
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.unstubAllGlobals();
});

test("dragging only previews insertion; release changes order once and suppresses the drag click", () => {
  const { down } = fixture();
  const items = ["a", "b", "c"];
  drag.startDrag(down, items, 0, 5);
  pointer("pointermove", 29);
  pointer("pointermove", 260, 15, 2);
  expect(drag.dragging.value).toBe(false);
  expect(overlays).toHaveLength(0);
  pointer("pointermove");
  expect(items).toEqual(["a", "b", "c"]);
  expect(drag.isDragSource(items, 0)).toBe(true);
  expect(drag.isDragSource(items, 1)).toBe(false);
  expect(overlays).toHaveLength(2);
  expect(overlays[0].inert).toBe(true);
  expect(overlays[1].style.display).not.toBe("none");
  pointer("pointerup", 260, 15, 2);
  expect(items).toEqual(["a", "b", "c"]);
  pointer("pointerup");
  expect(items).toEqual(["b", "c", "a"]);
  expect(drag.dragging.value).toBe(false);
  expect(overlays.every((node) => node.remove.mock.calls.length === 1)).toBe(true);
  expect(frames.size).toBe(0);
  const click = { preventDefault: vi.fn(), stopPropagation: vi.fn() };
  drag.suppressClick({ ...click, detail: 0 } as any);
  expect(click.stopPropagation).not.toHaveBeenCalled();
  drag.suppressClick(click as any);
  expect(click.stopPropagation).toHaveBeenCalledTimes(1);
  drag.resetClick();
  click.stopPropagation.mockClear();
  drag.suppressClick(click as any);
  expect(click.stopPropagation).not.toHaveBeenCalled();
});

test("vertical sorting filters nested scopes and preserves object identities and weights", () => {
  const { scope, rows, down } = fixture("y");
  scope.querySelectorAll = () => [
    ...rows,
    { closest: () => ({}), getBoundingClientRect: () => rect(0, 0, 300, 10) },
  ];
  const items = [
    { id: "a", weight: 3 },
    { id: "b", weight: 2 },
    { id: "c", weight: 1 },
  ];
  const original = [...items];
  drag.startDrag(down, items, 0);
  pointer("pointermove", 20, 125);
  expect(items).toEqual(original);
  pointer("pointerup", 20, 125);
  expect(items).toEqual([original[1], original[2], original[0]]);
  expect(items[2]).toBe(original[0]);
});

for (const action of ["Escape", "pointercancel", "outside", "blur", "cancel", "unmount"]) {
  test(`${action} cancels the gesture without changing order or leaving overlays/listeners`, () => {
    const { down } = fixture();
    const items = ["a", "b", "c"];
    drag.startDrag(down, items, 0);
    pointer("pointermove");
    if (action === "Escape")
      window.dispatchEvent(Object.assign(new Event("keydown"), { key: "Escape" }));
    else if (action === "outside") pointer("pointerup", 350);
    else if (action === "cancel") drag.cancelDrag();
    else if (action === "unmount") {
      mounted!.app.unmount();
      mounted = undefined;
    } else window.dispatchEvent(Object.assign(new Event(action), { pointerId: 1 }));
    pointer("pointermove");
    pointer("pointerup");
    expect(items).toEqual(["a", "b", "c"]);
    expect(drag.dragging.value).toBe(false);
    expect(frames.size).toBe(0);
    expect(overlays.every((node) => node.remove.mock.calls.length === 1)).toBe(true);
  });
}

test("scope/list changes invalidate the gesture before committing", () => {
  const { down } = fixture();
  const items = ["a", "b", "c"];
  drag.startDrag(down, items, 0);
  pointer("pointermove");
  items.splice(1, 1);
  frame(16);
  pointer("pointerup");
  expect(items).toEqual(["a", "c"]);
  expect(drag.dragging.value).toBe(false);
});

test("a stationary pointer near the edge scrolls and updates insertion without reordering", () => {
  const { scope, down } = fixture();
  const items = ["a", "b", "c"];
  drag.startDrag(down, items, 0);
  pointer("pointermove", 295);
  frame(0);
  frame(16);
  expect(scope.scrollLeft).toBeGreaterThan(0);
  expect(items).toEqual(["a", "b", "c"]);
  pointer("pointercancel", 295);
  const scroll = scope.scrollLeft;
  frame(32);
  expect(scope.scrollLeft).toBe(scroll);
  expect(frames.size).toBe(0);
});

test("nested groups scroll their clipping panel instead of the whole page", () => {
  const { scope, rows, down } = fixture("y");
  const panel: any = {
    overflowY: "auto",
    scrollTop: 0,
    scrollLeft: 0,
    scrollWidth: 300,
    clientWidth: 300,
    scrollHeight: 500,
    clientHeight: 100,
    parentElement: null,
    getBoundingClientRect: () => rect(0, 0, 300, 100),
  };
  scope.overflowY = "visible";
  scope.parentElement = panel;
  scope.getBoundingClientRect = () => rect(0, -panel.scrollTop, 300, 150);
  rows.forEach((row, index) => {
    row.getBoundingClientRect = () => rect(0, index * 50 - panel.scrollTop, 300, 50);
  });
  const items = ["a", "b", "c"];
  drag.startDrag(down, items, 0);
  pointer("pointermove", 25, 95);
  frame(0);
  frame(16);
  expect(panel.scrollTop).toBeGreaterThan(0);
  expect(scope.scrollTop).toBe(0);
  expect(items).toEqual(["a", "b", "c"]);
  pointer("pointercancel", 25, 95);
});

test("releasing outside a clipping ancestor cancels even when inside the sorting scope", () => {
  const { scope, down } = fixture();
  scope.parentElement = {
    overflowX: "hidden",
    parentElement: null,
    getBoundingClientRect: () => rect(0, 0, 150, 150),
  };
  const items = ["a", "b", "c"];
  drag.startDrag(down, items, 0);
  pointer("pointermove");
  expect(overlays[1].style.display).toBe("none");
  pointer("pointerup");
  expect(items).toEqual(["a", "b", "c"]);
});

test("detaching the source cancels pending preview frames", () => {
  const { rows, down } = fixture();
  const items = ["a", "b", "c"];
  drag.startDrag(down, items, 0);
  pointer("pointermove");
  rows[0]!.isConnected = false;
  frame(16);
  expect(frames.size).toBe(0);
  expect(drag.dragging.value).toBe(false);
  pointer("pointerup");
  expect(items).toEqual(["a", "b", "c"]);
});

test("release coordinates determine the final slot, not the last pointermove", () => {
  const { down } = fixture();
  const items = ["a", "b", "c"];
  drag.startDrag(down, items, 0);
  pointer("pointermove");
  pointer("pointerup", 120);
  expect(items).toEqual(["a", "b", "c"]);
});
