import { expect, test } from "vitest";
import {
  defaultDetailTabs,
  parseDetailTabs,
  resizeDetailPair,
  formatDetailValue,
  detailScriptNames,
} from "./detail-layout";

test("defaults preserve the three original tabs and five builtin contents", () => {
  const tabs = defaultDetailTabs();
  expect(tabs.map((tab) => tab.id)).toEqual(["request", "response", "modifications"]);
  expect(tabs.map((tab) => tab.columns.map((column) => column.kind))).toEqual([
    ["request-meta", "request-body"],
    ["response-headers", "response-body"],
    ["interceptors"],
  ]);
  tabs[0]!.columns[0]!.weight = 9;
  expect(defaultDetailTabs()[0]!.columns[0]!.weight).toBe(3);
});

test("layout parsing accepts mixed repeated builtins, named scripts and multiple groups", () => {
  const input = [
    {
      id: "custom",
      name: "业务",
      columns: [
        { id: "a", kind: "request-body", weight: 1 },
        { id: "b", kind: "request-body", weight: 2 },
        { id: "c", kind: "script", weight: 3, scriptName: "business/data", language: "xml" },
        {
          id: "d",
          kind: "groups",
          weight: 1,
          groups: [
            { id: "g1", name: "定位", scripts: ["trace", "status"] },
            { id: "g2", name: "其他", scripts: ["trace"] },
          ],
        },
      ],
    },
  ];
  expect(parseDetailTabs(input)).toEqual(input);
  expect(detailScriptNames(input[0]!.columns[3] as any)).toEqual(["status", "trace"]);
  expect(parseDetailTabs([])).toEqual([]);
  expect(parseDetailTabs([{ id: "empty", name: "空", columns: [] }])).not.toBeNull();
});

test.each([0, -1, NaN, Infinity, "1"])("rejects invalid weight %s", (weight) => {
  const tabs = defaultDetailTabs();
  (tabs[0]!.columns[0] as any).weight = weight;
  expect(parseDetailTabs(tabs)).toBeNull();
});

test("rejects duplicate IDs, unknown kinds, blank names and incomplete custom columns", () => {
  const tabs = defaultDetailTabs();
  tabs[1]!.id = tabs[0]!.id;
  expect(parseDetailTabs(tabs)).toBeNull();
  const column = { id: "c", weight: 1 };
  for (const content of [
    { kind: "unknown" },
    { kind: "script", scriptName: "", language: "json" },
    { kind: "script", scriptName: "data", language: "not-registered" },
    { kind: "groups", groups: [] },
    { kind: "groups", groups: [{ id: "g", name: "", scripts: ["a"] }] },
    { kind: "groups", groups: [{ id: "g", name: "组", scripts: [] }] },
  ])
    expect(
      parseDetailTabs([{ id: "t", name: "Tab", columns: [{ ...column, ...content }] }]),
    ).toBeNull();
});

test("parser copies only configuration, never script sources or capture values", () => {
  const tabs = [
    {
      id: "t",
      name: "Tab",
      columns: [
        {
          id: "c",
          weight: 1,
          kind: "script",
          scriptName: "x",
          language: "json",
          content: "secret source",
          value: "secret body",
        },
      ],
    },
  ];
  expect(JSON.stringify(parseDetailTabs(tabs))).not.toContain("secret");
});

test("divider conserves adjacent weights and clamps minimum widths", () => {
  expect(resizeDetailPair(1, 3, 100, 800)).toEqual([1.5, 2.5]);
  expect(resizeDetailPair(1, 3, -1000, 800)).toEqual([0.6, 3.4]);
  const pair = resizeDetailPair(1, 3, 1000, 800);
  expect(pair[0]).toBeCloseTo(3.4);
  expect(pair[0] + pair[1]).toBe(4);
});

test("formats valid JSON without changing non-JSON text", () => {
  expect(formatDetailValue('{"a":1}')).toBe('{\n  "a": 1\n}');
  expect(formatDetailValue("<data>hello</data>")).toBe("<data>hello</data>");
  expect(formatDetailValue("")).toBe("");
});
