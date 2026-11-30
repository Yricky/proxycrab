#!/usr/bin/env node
import {
  ApiError,
  apiRequest,
  assertAllowedArgs,
  parseArgs,
  printHelp,
  printJson,
  readText,
  requiredString,
  run,
} from "./lib/common.mjs";

run(async () => {
  const args = parseArgs();
  assertAllowedArgs(args, ["name", "file"]);
  if (args.help) {
    printHelp(`
Usage: node column-upsert.mjs --name NAME --file SCRIPT.lua [--base-url URL]

NAME accepts a relative path, e.g. business/example (without the automatic .lua extension).

Create a custom-column script or replace the source of an existing script with the same name.
Open views invalidate only NAME's cached cells; unrelated column results are retained.
Shared viewers receive named SSE invalidations.
Verify values with logs/views without updated_at because script edits do not change capture timestamps.
`);
    return;
  }
  const name = requiredString(args, "name");
  const content = await readText(requiredString(args, "file"));
  const encodedName = encodeURIComponent(name);
  let action;
  try {
    await apiRequest(args, `/api/column-scripts/${encodedName}`);
    await apiRequest(args, `/api/column-scripts/${encodedName}`, {
      method: "PUT",
      body: { content },
    });
    action = "updated";
  } catch (error) {
    if (!(error instanceof ApiError) || error.code !== "not_found") throw error;
    await apiRequest(args, "/api/column-scripts", {
      method: "POST",
      body: { name, content },
    });
    action = "created";
  }
  printJson({ action, name });
});
