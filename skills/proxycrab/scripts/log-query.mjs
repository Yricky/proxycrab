#!/usr/bin/env node
import {
  apiRequest,
  assertAllowedArgs,
  buildRemoteFilter,
  optionalInteger,
  parseArgs,
  printHelp,
  printJson,
  run,
} from "./lib/common.mjs";

run(async () => {
  const args = parseArgs();
  assertAllowedArgs(args, [
    "session-id",
    "limit",
    "min-id",
    "max-id",
    "uri",
    "method",
    "status",
    "source",
    "stage",
    "column-script",
    "filter-script",
    "input",
    "regex",
    "dsl",
  ]);
  if (args.help) {
    printHelp(`
Usage: node log-query.mjs [options]

Query capture IDs. Omitting --session-id uses the active Session.

Bounds:
  --session-id ID
  --limit N              Default/max 10000
  --min-id ID            Exclusive; scans toward newer IDs
  --max-id ID            Exclusive; scans toward older IDs

Choose at most one filter selector:
  --dsl EXPRESSION        Column-scoped Boolean query; cannot combine with --input/--regex
  --uri TEXT
  --method TEXT
  --status TEXT
  --source TEXT
  --stage TEXT
  --column-script NAME [--input TEXT]
  --filter-script NAME [--input TEXT]
  --regex                 Use Rust fancy-regex syntax (supports lookaround and backreferences)

With no selector, all captures match. Empty input matches all for column filters; Lua filter
scripts always execute, including with empty input. Empty DSL matches all. Queries never change
the Session's persisted filter. DSL example: --dsl "@code(ext'504') & @method(ext'POST')"
`);
    return;
  }

  const filter = buildRemoteFilter(args);
  const body = {
    session_id: optionalInteger(args, "session-id", { min: 1 }),
    filter,
    min_id: optionalInteger(args, "min-id", { min: 0 }),
    max_id: optionalInteger(args, "max-id", { min: 1 }),
    limit: optionalInteger(args, "limit", { min: 0, max: 10_000 }),
  };
  for (const key of Object.keys(body)) {
    if (body[key] === undefined) delete body[key];
  }
  printJson(await apiRequest(args, "/api/logs/ids", { method: "POST", body }));
});
