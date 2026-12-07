#!/usr/bin/env node
import {
  apiRequest,
  apiTextRequest,
  assertAllowedArgs,
  parseArgs,
  printHelp,
  printJson,
  run,
} from "./lib/common.mjs";

const MARKER = "<!-- proxy-crab-overview-json -->";

async function settle(promise) {
  try {
    return await promise;
  } catch (error) {
    return { unavailable: error.code ?? error.message };
  }
}

run(async () => {
  const args = parseArgs();
  assertAllowedArgs(args, []);
  if (args.help) {
    printHelp(`
Usage: node overview.mjs [--base-url URL]

Print the active workspace AGENTS.md as plain text, then the marker
${MARKER}
followed by JSON: { proxy_status, sessions, session_view }. Reads agents.md first, then
reads the active Session view using the ID returned by sessions. With no active Session,
session_view is null; unreadable fields are { unavailable: "<reason>" }. Any successful
read, including empty agents.md, exits zero; only all failed reads exit non-zero.
Run this immediately after reading the ProxyCrab Skill and before calling any other ProxyCrab API.
`);
    return;
  }

  const agents = await settle(apiTextRequest(args, "/api/agents.md"));
  const [proxyStatus, sessions] = await Promise.all([
    settle(apiRequest(args, "/api/proxy/status")),
    settle(apiRequest(args, "/api/sessions")),
  ]);
  const sessionView = sessions?.unavailable !== undefined
    ? { unavailable: "sessions_unavailable" }
    : sessions.active_session_id === null
      ? null
      : await settle(apiRequest(args, `/api/session-view?session_id=${encodeURIComponent(sessions.active_session_id)}`));
  const overview = { proxy_status: proxyStatus, sessions, session_view: sessionView };
  const agentsAvailable = typeof agents === "string";
  if (!agentsAvailable && Object.values(overview).every((value) => value?.unavailable !== undefined)) {
    throw new Error(`cannot read ProxyCrab overview: ${JSON.stringify(overview)}`);
  }
  const instructions = agentsAvailable ? agents : `# agents.md unavailable: ${agents.unavailable}`;
  process.stdout.write(`${instructions.trimEnd()}\n\n${MARKER}\n`);
  printJson(overview);
});
