import type { BodySide } from "../api/generated/BodySide";
import { formatJsonPath, type JsonPathSegment } from "./json-path";
import { sha256Hex } from "./sha256";

export type CustomColumnTarget =
  | { kind: "json"; side: BodySide; segments: JsonPathSegment[] }
  | { kind: "query"; name: string }
  | { kind: "header"; side: BodySide; name: string };

const SCRIPT_PREFIX = "generated/";
const HASH_LENGTH = 12;

function luaString(value: string): string {
  let result = '"';
  for (const char of value) {
    const code = char.codePointAt(0)!;
    if (char === "\\") result += "\\\\";
    else if (char === '"') result += '\\"';
    else if (char === "\n") result += "\\n";
    else if (char === "\r") result += "\\r";
    else if (char === "\t") result += "\\t";
    else if (code < 0x20 || code === 0x7f) result += `\\${String(code).padStart(3, "0")}`;
    else result += char;
  }
  return `${result}"`;
}

function truncateUtf8(value: string, maxBytes: number): string {
  let bytes = 0;
  let result = "";
  for (const char of value) {
    const code = char.codePointAt(0)!;
    const size = code <= 0x7f ? 1 : code <= 0x7ff ? 2 : code <= 0xffff ? 3 : 4;
    if (bytes + size > maxBytes) break;
    result += char;
    bytes += size;
  }
  return result;
}

function namePart(value: string): string {
  const cleaned = value.replace(/[^\p{L}\p{N}_-]+/gu, "-").replace(/^-+|-+$/g, "");
  return cleaned || "field";
}

function targetPrefix(target: CustomColumnTarget): string {
  if (target.kind === "json") return `${target.side}-body`;
  if (target.kind === "query") return "request-query";
  return `${target.side}-header`;
}

function targetNameParts(target: CustomColumnTarget): string[] {
  if (target.kind === "json")
    return target.segments.map((segment) =>
      "key" in segment ? namePart(segment.key) : `index-${segment.index}`,
    );
  return [namePart(target.kind === "header" ? target.name.toLowerCase() : target.name)];
}

function normalizedDisplayName(target: CustomColumnTarget): string {
  const name =
    target.kind === "json"
      ? `${target.side === "request" ? "请求体" : "响应体"} ${formatJsonPath(target.segments)}`
      : target.kind === "query"
        ? `请求 Query ${target.name}`
        : `${target.side === "request" ? "请求头" : "响应头"} ${target.name.toLowerCase()}`;
  return name.replace(/[\r\n]+/g, " ");
}

export function customColumnDisplayName(target: CustomColumnTarget): string {
  return normalizedDisplayName(target);
}

export function customColumnSourceKey(target: CustomColumnTarget): string {
  if (target.kind === "json") {
    return JSON.stringify([
      "json",
      target.side,
      target.segments.map((segment) =>
        "key" in segment ? ["k", segment.key] : ["i", segment.index],
      ),
    ]);
  }
  if (target.kind === "query") return JSON.stringify(["query", target.name]);
  return JSON.stringify(["header", target.side, target.name.toLowerCase()]);
}

export function customColumnHash(target: CustomColumnTarget): string {
  return sha256Hex(customColumnSourceKey(target)).slice(0, HASH_LENGTH);
}

export function generatedColumnScriptName(target: CustomColumnTarget): string {
  const parts = targetNameParts(target);
  const raw = `${targetPrefix(target)}-${parts.length ? parts.join("-") : "root"}`;
  const hash = customColumnHash(target);
  const semanticBudget = 128 - SCRIPT_PREFIX.length - hash.length - 1;
  const semantic = truncateUtf8(raw, semanticBudget).replace(/-+$/g, "") || targetPrefix(target);
  return `${SCRIPT_PREFIX}${semantic}-${hash}`;
}

function jsonScript(target: Extract<CustomColumnTarget, { kind: "json" }>): string[] {
  const lines = [
    target.side === "request"
      ? "local value = entry.req and entry.req.body:as_json()"
      : "local value = entry.resp and entry.resp.body:as_json()",
    "if value == nil then return nil end",
  ];
  for (const segment of target.segments) {
    lines.push('if type(value) ~= "table" then return nil end');
    lines.push(
      "key" in segment
        ? `value = value[${luaString(segment.key)}]`
        : `value = value[${segment.index}]`,
    );
    lines.push("if value == nil then return nil end");
  }
  lines.push("return json.encode(value)");
  return lines;
}

function headerScript(target: Extract<CustomColumnTarget, { kind: "header" }>): string[] {
  const name = luaString(target.name.toLowerCase());
  return [
    target.side === "request"
      ? `local values = entry.req.headers:get_all(${name})`
      : `local values = entry.resp and entry.resp.headers:get_all(${name})`,
    "if values == nil or #values == 0 then return nil end",
    "if #values == 1 then return values[1] end",
    "return json.encode(values)",
  ];
}

function queryScript(target: Extract<CustomColumnTarget, { kind: "query" }>): string[] {
  return [
    "local function decode(text)",
    '  text = text:gsub("%+", " ")',
    '  return (text:gsub("%%(%x%x)", function(hex)',
    "    return string.char(tonumber(hex, 16))",
    "  end))",
    "end",
    "local values = {}",
    'local query = entry.req.uri.query or ""',
    'for pair in query:gmatch("[^&]+") do',
    '  local name, value = pair:match("^([^=]*)=?(.*)$")',
    `  if decode(name) == ${luaString(target.name)} then`,
    "    values[#values + 1] = decode(value)",
    "  end",
    "end",
    "if #values == 0 then return nil end",
    "if #values == 1 then return values[1] end",
    "return json.encode(values)",
  ];
}

export function generatedColumnScript(target: CustomColumnTarget): string {
  const lines = [
    `-- #display_name: ${customColumnDisplayName(target)}`,
    ...(target.kind === "json"
      ? jsonScript(target)
      : target.kind === "header"
        ? headerScript(target)
        : queryScript(target)),
  ];
  return `${lines.join("\n")}\n`;
}
