import { expect, test } from "vitest";

import {
  anchoredScrollTop,
  clamp,
  columnDragScrollDelta,
  columnInsertionIndex,
  fullyVisibleRowRange,
  moveColumn,
  reconcileUnseenIds,
} from "./log-canvas.ts";

test("clamp keeps scroll offsets inside their range", () => {
  expect(clamp(-4, 0, 100)).toBe(0);
  expect(clamp(40, 0, 100)).toBe(40);
  expect(clamp(140, 0, 100)).toBe(100);
});

test("fully visible rows exclude partial rows at both edges", () => {
  expect(fullyVisibleRowRange(0, 52, 26, 10)).toEqual({ start: 0, end: 2 });
  expect(fullyVisibleRowRange(1, 52, 26, 10)).toEqual({ start: 1, end: 2 });
  expect(fullyVisibleRowRange(26, 51, 26, 10)).toEqual({ start: 1, end: 2 });
  expect(fullyVisibleRowRange(250, 52, 26, 10)).toEqual({
    start: 10,
    end: 10,
  });
});

test("anchored scrolling keeps the same row at the same viewport position", () => {
  expect(anchoredScrollTop(260, 10, 13, 26, 1_000)).toBe(338);
  expect(anchoredScrollTop(20, 4, 1, 26, 1_000)).toBe(0);
  expect(anchoredScrollTop(980, 10, 20, 26, 1_000)).toBe(1_000);
});

test("column insertion slots use midpoints and clamp to the configurable columns", () => {
  const widths = [100, 200, 60];
  expect(
    [-20, 49, 50, 199, 200, 329, 330, 500].map((x) => columnInsertionIndex(widths, x)),
  ).toEqual([0, 0, 1, 1, 2, 2, 3, 3]);
  expect(columnInsertionIndex([], 100)).toBe(0);
});

test("moving columns uses insertion boundaries without mutating objects or widths", () => {
  const columns = [
    { kind: "uri", width: 100 },
    { kind: "code", width: 60 },
    { kind: "uri", width: 200 },
  ];
  expect(moveColumn(columns, 0, 3)).toEqual([columns[1], columns[2], columns[0]]);
  expect(moveColumn(columns, 2, 0)).toEqual([columns[2], columns[0], columns[1]]);
  expect(moveColumn(columns, 0, 2)).toEqual([columns[1], columns[0], columns[2]]);
  expect(moveColumn(columns, 1, 0)[0]).toBe(columns[1]);
  expect(columns.map((column) => column.width)).toEqual([100, 60, 200]);
  for (const insertion of [1, 2]) expect(moveColumn(columns, 1, insertion)).toBe(columns);
  for (const from of [-1, 3]) expect(moveColumn(columns, from, 0)).toBe(columns);
  for (const insertion of [-1, 4]) expect(moveColumn(columns, 1, insertion)).toBe(columns);
});

test("column dragging scrolls only near edges with frame-rate-independent speed", () => {
  expect(columnDragScrollDelta(0, 400, 16)).toBe(-8);
  expect(columnDragScrollDelta(400, 400, 16)).toBe(8);
  expect(columnDragScrollDelta(16, 400, 16)).toBe(-4);
  expect(columnDragScrollDelta(384, 400, 32)).toBe(8);
  expect(columnDragScrollDelta(200, 400, 16)).toBe(0);
  expect(columnDragScrollDelta(200, 400, 1000)).toBe(0);
  expect(columnDragScrollDelta(0, 0, 16)).toBe(0);
  expect(columnDragScrollDelta(0, 20, 16)).toBe(-8);
  expect(columnDragScrollDelta(10, 20, 16)).toBe(0);
});

test("unseen IDs retain additions, discard removals, and count re-entry", () => {
  const first = reconcileUnseenIds(new Set([5]), new Set([5, 4]), [6, 5]);
  expect([...first]).toEqual([5, 6]);

  const removed = reconcileUnseenIds(first, new Set([6, 5]), [6]);
  expect([...removed]).toEqual([6]);

  const reentered = reconcileUnseenIds(removed, new Set([6]), [6, 5]);
  expect([...reentered]).toEqual([6, 5]);
});
