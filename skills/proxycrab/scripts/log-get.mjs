#!/usr/bin/env node
import {
  apiRequest, assertAllowedArgs, buildRemoteFilter, optionalInteger, parseArgs,
  printHelp, printJson, run, sessionQuery, UsageError,
} from "./lib/common.mjs";

const builtins = ["method", "uri", "code", "source", "stage", "created_at", "updated_at"];

run(async () => {
  const args = parseArgs(undefined, { repeatable: ["column"], flags: ["reverse"] });
  assertAllowedArgs(args, ["session-id", "column", "dsl", "count", "reverse"]);
  if (args.help) {
    printHelp(`
Usage: node log-get.mjs [options]

Read table rows using the Session view, without changing its configuration.
  --session-id ID         Defaults to the active Session; resolved once
  --column KEY           Repeat to replace columns in this order
                         method, uri, code, source, stage, created_at, updated_at,
                         or script:NAME (e.g. script:business/trace)
  --dsl EXPRESSION        Replaces the saved filter; an empty string matches all
  --count N              Default 50; 0 checks existence without rendering rows
  --reverse              Select oldest first instead of newest first (by ID)
  --base-url URL         Management API origin

Returns {session_id, filter, columns, rows, exceptions, hasmore}.
Queries up to count + 1 matching IDs; hasmore refers to matches, not rendered rows.
For full capture detail, use GET /api/logs/{id}.
`);
    return;
  }
  const sessionId = optionalInteger(args, "session-id", { min: 1 });
  const count = optionalInteger(args, "count", { min: 0, max: Number.MAX_SAFE_INTEGER - 1 }) ?? 50;
  const requestedColumns = args.column?.map((name) => {
    if (name.startsWith("script:") && name.length > 7) {
      return { kind: "script", script_name: name.slice(7), width: 100 };
    }
    if (!builtins.includes(name)) throw new UsageError(`invalid column: ${name}`);
    return { kind: name, width: 100 };
  });
  const view = await apiRequest(args, `/api/session-view${sessionQuery(sessionId)}`);
  const filter = buildRemoteFilter(args) ?? view.filter;
  const columns = requestedColumns?.map((column) =>
    view.columns.find((saved) => saved.kind === column.kind && saved.script_name === column.script_name) ?? column,
  ) ?? view.columns;
  const ids = [];
  let cursor = args.reverse ? 0 : undefined;
  while (ids.length < count + 1) {
    const limit = Math.min(10_000, count + 1 - ids.length);
    const body = { session_id: view.session_id, filter, limit };
    if (cursor !== undefined) body[args.reverse ? "min_id" : "max_id"] = cursor;
    const page = (await apiRequest(args, "/api/logs/ids", { method: "POST", body })).matched_ids;
    ids.push(...page);
    if (page.length < limit) break;
    cursor = args.reverse ? Math.max(...page) : Math.min(...page);
  }
  const order = (left, right) => args.reverse ? left - right : right - left;
  const selected = ids.sort(order).slice(0, count);
  const result = { session_id: view.session_id, filter, columns, rows: [], exceptions: [], hasmore: ids.length > count };
  for (let start = 0; start < selected.length; start += 200) {
    const payload = await apiRequest(args, "/api/logs/views", {
      method: "POST",
      body: {
        session_id: view.session_id,
        logs: selected.slice(start, start + 200).map((id) => ({ id })),
        view: { columns },
      },
    });
    result.columns = payload.columns;
    result.rows.push(...payload.rows);
    result.exceptions.push(...payload.exceptions);
  }
  result.rows.sort((left, right) => order(left.id, right.id));
  printJson(result);
});
