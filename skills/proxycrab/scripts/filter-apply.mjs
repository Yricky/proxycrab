#!/usr/bin/env node
import {
  apiRequest, assertAllowedArgs, buildRemoteFilter, parseArgs, printHelp, printJson,
  requiredInteger, run,
} from "./lib/common.mjs";

run(async () => {
  const args = parseArgs();
  assertAllowedArgs(args, [
    "session-id", "dryrun", "uri", "method", "status", "source", "stage",
    "column-script", "filter-script", "input", "regex", "dsl",
  ]);
  if (args.help) {
    printHelp(`
Usage: node filter-apply.mjs --session-id ID [--dryrun] [filter selector]

Validate and apply a Session filter. Saves only after successful non-dryrun validation.
Selectors match log-query.mjs: --dsl EXPRESSION, --uri TEXT, --method TEXT, --status TEXT,
--source TEXT, --stage TEXT, --column-script NAME, --filter-script NAME, --input TEXT, --regex.
Omitting all selectors clears the filter. Use --dryrun to validate without executing Lua,
querying logs, persisting state or emitting changes.
Both modes print {diagnostics,references,view}; inspect diagnostics before querying results.
`);
    return;
  }
  const sessionId = requiredInteger(args, "session-id", { min: 1 });
  printJson(await apiRequest(args, `/api/sessions/${sessionId}/filter`, {
    method: "PUT",
    body: { filter: buildRemoteFilter(args), dryrun: !!args.dryrun },
  }));
});
