import { expect, test } from "vitest";
import {
  customColumnDisplayName,
  customColumnHash,
  customColumnSourceKey,
  generatedColumnScript,
  generatedColumnScriptName,
  type CustomColumnTarget,
} from "./custom-column";

const jsonTarget = (side: "request" | "response" = "response"): CustomColumnTarget => ({
  kind: "json",
  side,
  segments: [{ key: "data" }, { key: "items" }, { index: 0 }, { key: "id" }],
});

test("hashes canonical targets instead of display labels or script templates", () => {
  expect(customColumnSourceKey(jsonTarget())).toBe(
    '["json","response",[["k","data"],["k","items"],["i",0],["k","id"]]]',
  );
  expect(customColumnSourceKey({ kind: "query", name: "Page" })).toBe('["query","Page"]');
  expect(customColumnSourceKey({ kind: "header", side: "request", name: "X-Trace-ID" })).toBe(
    '["header","request","x-trace-id"]',
  );
  expect(customColumnHash(jsonTarget())).toMatch(/^[0-9a-f]{12}$/);
  expect(customColumnHash({ kind: "query", name: "Page" })).not.toBe(
    customColumnHash({ kind: "query", name: "page" }),
  );
  expect(customColumnHash({ kind: "json", side: "request", segments: [{ key: "0" }] })).not.toBe(
    customColumnHash({ kind: "json", side: "request", segments: [{ index: 0 }] }),
  );
  expect(customColumnHash({ kind: "header", side: "request", name: "X-Trace-ID" })).toBe(
    customColumnHash({ kind: "header", side: "request", name: "x-trace-id" }),
  );
});

test("generates deterministic semantic names with a target hash suffix", () => {
  const target = jsonTarget();
  const name = generatedColumnScriptName(target);
  expect(name).toBe(`generated/response-body-data-items-index-0-id-${customColumnHash(target)}`);
  expect(generatedColumnScriptName(target)).toBe(name);
  expect(name).toMatch(/^generated\/response-body-data-items-index-0-id-[0-9a-f]{12}$/);

  const queryName = generatedColumnScriptName({ kind: "query", name: "page" });
  expect(queryName).toBe(
    `generated/request-query-page-${customColumnHash({ kind: "query", name: "page" })}`,
  );
  const headerName = generatedColumnScriptName({
    kind: "header",
    side: "response",
    name: "Set-Cookie",
  });
  expect(headerName).toBe(
    `generated/response-header-set-cookie-${customColumnHash({
      kind: "header",
      side: "response",
      name: "set-cookie",
    })}`,
  );
});

test("distinguishes targets whose sanitized semantic names collide", () => {
  const first = generatedColumnScriptName({ kind: "query", name: "a/b" });
  const second = generatedColumnScriptName({ kind: "query", name: "a-b" });
  expect(first.startsWith("generated/request-query-a-b-")).toBe(true);
  expect(second.startsWith("generated/request-query-a-b-")).toBe(true);
  expect(first).not.toBe(second);
});

test("keeps generated names within the backend byte limit", () => {
  const longKey = "数据".repeat(200);
  const target = { kind: "json" as const, side: "request" as const, segments: [{ key: longKey }] };
  const name = generatedColumnScriptName(target);
  const hash = customColumnHash(target);
  expect(new TextEncoder().encode(name).length).toBeLessThanOrEqual(128);
  expect(name.startsWith("generated/request-body-")).toBe(true);
  expect(name.endsWith(`-${hash}`)).toBe(true);
  const longQuery = generatedColumnScriptName({ kind: "query", name: longKey });
  expect(new TextEncoder().encode(longQuery).length).toBeLessThanOrEqual(128);
});

test("generates JSON body scripts returning standard JSON", () => {
  const request = generatedColumnScript({
    kind: "json",
    side: "request",
    segments: [{ key: "data" }, { key: "0" }, { index: 1 }],
  });
  expect(request).toContain('-- #display_name: 请求体 $.data["0"][1]');
  expect(request).toContain("local value = entry.req and entry.req.body:as_json()");
  expect(request).toContain('value = value["data"]');
  expect(request).toContain('value = value["0"]');
  expect(request).toContain("value = value[1]");
  expect(request.trimEnd().endsWith("return json.encode(value)")).toBe(true);

  const response = generatedColumnScript({ kind: "json", side: "response", segments: [] });
  expect(response).toContain("local value = entry.resp and entry.resp.body:as_json()");
  expect(response.trimEnd().endsWith("return json.encode(value)")).toBe(true);
  expect(customColumnDisplayName({ kind: "json", side: "response", segments: [] })).toBe(
    "响应体 $",
  );
});

test("escapes JSON path keys when embedding them into Lua strings", () => {
  const script = generatedColumnScript({
    kind: "json",
    side: "response",
    segments: [{ key: 'a"b\\c\nd\te\x01' }],
  });
  expect(script).toContain('value = value["a\\"b\\\\c\\nd\\te\\001"]');
});

test("generates query scripts decoding names/values and returning single raw or array JSON", () => {
  const script = generatedColumnScript({ kind: "query", name: 'a"b' });
  expect(script).toContain('-- #display_name: 请求 Query a"b');
  expect(script).toContain('local query = entry.req.uri.query or ""');
  expect(script).toContain('text = text:gsub("%+", " ")');
  expect(script).toContain('text:gsub("%%(%x%x)"');
  expect(script).toContain('if decode(name) == "a\\"b" then');
  expect(script).toContain("values[#values + 1] = decode(value)");
  expect(script).toContain("if #values == 0 then return nil end");
  expect(script).toContain("if #values == 1 then return values[1] end");
  expect(script.trimEnd().endsWith("return json.encode(values)")).toBe(true);
});

test("generates normalized header scripts using get_all and deterministic content", () => {
  const request = generatedColumnScript({
    kind: "header",
    side: "request",
    name: "X-Trace-Id",
  });
  expect(request).toContain("-- #display_name: 请求头 x-trace-id");
  expect(request).toContain('local values = entry.req.headers:get_all("x-trace-id")');
  expect(request).toContain("if values == nil or #values == 0 then return nil end");
  expect(request).toContain("if #values == 1 then return values[1] end");
  expect(request.trimEnd().endsWith("return json.encode(values)")).toBe(true);
  expect(generatedColumnScript({ kind: "header", side: "request", name: "x-trace-id" })).toBe(
    request,
  );

  const response = generatedColumnScript({
    kind: "header",
    side: "response",
    name: 'Set"Cookie',
  });
  expect(response).toContain('-- #display_name: 响应头 set"cookie');
  expect(response).toContain('entry.resp and entry.resp.headers:get_all("set\\"cookie")');
});

test("sanitizes display name newlines", () => {
  expect(customColumnDisplayName({ kind: "query", name: "a\nb" })).toBe("请求 Query a b");
  expect(customColumnDisplayName({ kind: "header", side: "request", name: "X\nY" })).toBe(
    "请求头 x y",
  );
});
