import { expect, test } from "vitest";
import { appendDslCondition, dslString, toDslFilter } from "./filter-dsl";

test.each([
  { current: "@uri('a')", group: false },
  { current: "!@uri('a')", group: false },
  { current: "@uri('a') & @method('GET')", group: false },
  { current: "@id >= 20 && (@uri('a') | @method('GET'))", group: false },
  { current: "(@uri('a') | @method('GET'))", group: false },
  { current: "!(@uri('a') | @method('GET'))", group: false },
  { current: "((@uri('a') | @method('GET')))", group: false },
  { current: "@uri('a' | ext'b')", group: false },
  { current: "@uri(reg'[(|)]')", group: false },
  { current: `#business/filter('a | (b) \\' c')`, group: false },
  { current: `#business/filter("a | (b) \\\" c")`, group: false },
  { current: `@uri('a\\\\') | @method('GET')`, group: true },
  { current: `@uri('a\\n|b')`, group: false },
  { current: "@uri('a') | @method('GET')", group: true },
  { current: "(@uri('a')) || @method('GET') & @id > 20", group: true },
  { current: "@id > 20 & @uri('a') | @method('GET')", group: true },
  { current: "(@uri('a'))\n|\n(@method('GET'))", group: true },
])("appending predicates preserves precedence for $current", ({ current, group }) => {
  const condition = "!@code(ext'504')";
  expect(appendDslCondition(current, condition, "&")).toBe(
    `${group ? `(${current})` : current} & ${condition}`,
  );
  expect(appendDslCondition(current, condition, "|")).toBe(`${current} | ${condition}`);
  expect(appendDslCondition(current, condition)).toBe(condition);
});

test.each(["", "  ", "\n\t"])(
  "empty current condition %j needs no operator or parentheses",
  (current) => {
    expect(appendDslCondition(current, "@id >= 20", "&")).toBe("@id >= 20");
    expect(appendDslCondition(current, "@id >= 20", "|")).toBe("@id >= 20");
  },
);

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
