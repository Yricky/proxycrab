import { expect, test } from "vitest";
import { formatJsonPath, jsonPathAtOffset } from "./json-path";

const text = JSON.stringify(
  {
    data: {
      items: [
        { id: 1, name: "first" },
        { id: 2, nested: { ok: false } },
      ],
    },
    "a.b": { "x y": [true, null] },
    empty: null,
  },
  null,
  2,
);

function at(needle: string, delta = 1): number {
  const index = text.indexOf(needle);
  if (index < 0) throw new Error(`missing ${needle}`);
  return index + delta;
}

test("locates values, keys and array elements by cursor offset", () => {
  expect(jsonPathAtOffset(text, at('"name"', 2))).toEqual({
    segments: [{ key: "data" }, { key: "items" }, { index: 0 }, { key: "name" }],
    displayPath: "$.data.items[0].name",
  });
  expect(jsonPathAtOffset(text, at('"first"', 3))).toEqual({
    segments: [{ key: "data" }, { key: "items" }, { index: 0 }, { key: "name" }],
    displayPath: "$.data.items[0].name",
  });
  expect(jsonPathAtOffset(text, at("false", 1))).toEqual({
    segments: [{ key: "data" }, { key: "items" }, { index: 1 }, { key: "nested" }, { key: "ok" }],
    displayPath: "$.data.items[1].nested.ok",
  });
});

test("falls back to the enclosing value and root", () => {
  expect(jsonPathAtOffset(text, text.indexOf("{"))).toEqual({
    segments: [],
    displayPath: "$",
  });
  expect(jsonPathAtOffset(text, text.lastIndexOf("null"))).toEqual({
    segments: [{ key: "empty" }],
    displayPath: "$.empty",
  });
  expect(jsonPathAtOffset(text, text.length + 10)).toEqual({
    segments: [],
    displayPath: "$",
  });
  expect(jsonPathAtOffset('"scalar"', 2)).toEqual({ segments: [], displayPath: "$" });
});

test("formats special keys and walks escaped keys", () => {
  expect(jsonPathAtOffset(text, at('"x y"', 2))).toEqual({
    segments: [{ key: "a.b" }, { key: "x y" }],
    displayPath: '$["a.b"]["x y"]',
  });
  const escaped = '{"line\\nbreak":{"quote\\"key":1}}';
  const match = jsonPathAtOffset(escaped, escaped.indexOf(":1") + 1);
  expect(match).toEqual({
    segments: [{ key: "line\nbreak" }, { key: 'quote"key' }],
    displayPath: '$["line\\nbreak"]["quote\\"key"]',
  });
  expect(formatJsonPath([{ key: "valid_$1" }, { index: 3 }])).toBe("$.valid_$1[3]");
});

test("rejects invalid JSON", () => {
  expect(jsonPathAtOffset("", 0)).toBeNull();
  expect(jsonPathAtOffset('{"a":}', 3)).toBeNull();
  expect(jsonPathAtOffset('{"a":1} trailing', 1)).toBeNull();
  expect(jsonPathAtOffset('{"a":1,}', 1)).toBeNull();
  expect(jsonPathAtOffset("01", 0)).toBeNull();
});
