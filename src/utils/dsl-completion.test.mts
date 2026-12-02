import { expect, test } from "vitest";
import { dslCompletions, dslCompletionContext } from "./dsl-completion";

const columns = [{ name: "business/id", display_name: "业务 ID", content: "" }];
const filters = [{ name: "business/check", display_name: "业务过滤", content: "" }];
const complete = (source: string) => dslCompletions(source, source.length, columns, filters);

test("column and filter paths have independent candidates and full-path replacement ranges", () => {
  expect(complete("bus")).toEqual([
    {
      kind: "column",
      start: 0,
      end: 3,
      label: "business/id",
      description: "业务 ID",
      insertText: "business/id",
    },
  ]);
  expect(complete("#bus")[0]).toMatchObject({
    kind: "filter",
    start: 1,
    end: 4,
    insertText: "business/check",
  });
  expect(complete("#")[0]).toMatchObject({ start: 1, end: 1, kind: "filter" });
  expect(dslCompletionContext("business/identifier('x')", 12)).toEqual({
    kind: "column",
    start: 0,
    end: 19,
  });
});

test("keywords are offered only in column conditions; strings and Lua parameters are opaque", () => {
  expect(complete("@uri(ex").map((x) => x.label)).toEqual(["ext", "reg", "error"]);
  expect(complete("@uri(('x' | er")[0].kind).toBe("keyword");
  for (const source of [
    "@uri('abc",
    "@uri('it\\'s ",
    "#filter(er",
    "#filter('abc",
    "@uri(@method",
    "@ur",
    "@uri('x')",
  ]) {
    expect(complete(source), source).toEqual([]);
  }
  expect(complete("@uri('x') & (")[0].kind).toBe("column");
  expect(complete("#filter('x') | bus")[0].kind).toBe("column");
});

test("timestamp completion is limited to time comparison values", () => {
  for (const op of [">", ">=", "<", "<=", "==", "!="]) {
    expect(complete(`@created_at ${op} ti`).map((x) => x.label)).toEqual(["timestamp"]);
    expect(complete(`@updated_at ${op} `).map((x) => x.label)).toEqual(["timestamp"]);
  }
  for (const source of [
    "@id > ",
    "@created_at >= 1000",
    "@id(",
    "@created_at(",
    "@created_at > timestamp'2026",
    "#filter('@created_at > ti",
  ]) {
    expect(complete(source), source).toEqual([]);
  }
});

test("structured reference ranges can replace an existing Unicode script identity", () => {
  const source = "@uri('🙂') & #鉴权()";
  const start = source.indexOf("鉴权");
  expect(
    dslCompletionContext(source, start + 1, [
      { kind: "filter", id: "鉴权", start, end: start + 2 },
    ]),
  ).toEqual({ kind: "filter", start, end: start + 2 });
});
