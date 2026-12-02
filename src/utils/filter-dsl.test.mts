import { expect, test } from "vitest";
import { dslString, toDslFilter } from "./filter-dsl";

test("literal encoding preserves quotes, regex escapes and real newlines", () => {
  expect(dslString('it\'s "quoted"\\n\n')).toBe("'it\\'s \"quoted\"\\\\n\n'");
  expect(
    toDslFilter({
      option: { kind: "column", column: { kind: "uri" }, regex: true },
      input: "https://.*\\d+'\n",
    }),
  ).toEqual({ option: { kind: "dsl" }, input: "@uri(reg'https://.*\\\\d+\\'\n')" });
});

test("simple columns use their full identity; empty input means no filter", () => {
  expect(
    toDslFilter({
      option: {
        kind: "column",
        column: { kind: "script", script_name: "business/id" },
        regex: false,
      },
      input: "abc",
    }),
  ).toEqual({ option: { kind: "dsl" }, input: "business/id('abc')" });
  expect(
    toDslFilter({
      option: { kind: "column", column: { kind: "script", script_name: "broken" }, regex: true },
      input: "",
    }).input,
  ).toBe("");
  expect(toDslFilter({ option: null, input: "unused" }).input).toBe("");
  expect(
    toDslFilter({ option: { kind: "script", script_name: "filter" }, input: "argument" }).input,
  ).toBe("#filter('argument')");
});

test("Lua arguments including empty input migrate without changing their contents", () => {
  expect(
    toDslFilter({ option: { kind: "script", script_name: "business/filter" }, input: "" }).input,
  ).toBe("#business/filter('')");
  expect(
    toDslFilter({
      option: { kind: "script", script_name: "business/filter" },
      input: "it's\n\\path",
    }).input,
  ).toBe("#business/filter('it\\'s\n\\\\path')");
});
