import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import test from "node:test";

const execFileAsync = promisify(execFile);
const scriptUrl = new URL("./overview.mjs", import.meta.url).href;
const MARKER = "<!-- proxy-crab-overview-json -->";

async function runOverview(responses) {
  const { stdout, stderr } = await execFileAsync(process.execPath, [
    "--input-type=module", "-e", `
      import assert from "node:assert/strict";
      const responses = ${JSON.stringify(responses)};
      const requests = [];
      process.on("exit", () => assert.deepEqual(requests.sort(), Object.keys(responses).sort()));
      let agentsRead = false;
      globalThis.fetch = async (url) => {
        const key = url.pathname + url.search;
        requests.push(key);
        if (url.pathname !== "/api/agents.md" && !agentsRead) throw new Error("AGENTS.md must be read first");
        if (!Object.hasOwn(responses, key)) throw new Error("Unexpected request: " + key);
        const value = responses[key];
        const response = value?.unavailable
          ? new Response(JSON.stringify({ ok: false, error: { code: value.unavailable } }), { status: 403 })
          : url.pathname === "/api/agents.md"
            ? new Response(value)
            : new Response(JSON.stringify({ ok: true, data: value }));
        if (url.pathname === "/api/agents.md") {
          const read = response.text.bind(response);
          response.text = async () => {
            const text = await read();
            agentsRead = true;
            return text;
          };
        }
        return response;
      };
      process.argv = [process.execPath, ${JSON.stringify(scriptUrl)}, "--base-url", "http://127.0.0.1:18089"];
      await import(${JSON.stringify(scriptUrl)});
    `,
  ]);
  return { stdout, stderr };
}

test("overview reads agents.md first and prints the marker followed by Session-scoped state", async () => {
  const proxyStatus = {
    status: "running", host: "127.0.0.1", port: 8089, started_at: 1,
    active_netlog: { 3: [42] }, latest_netlog_id: { 3: 42 }, active_bypass_count: 0,
  };
  const sessions = { sessions: [{ id: 3, name: "capture" }], active_session_id: 3 };
  const sessionView = { session_id: 3, columns: [{ kind: "uri" }], filter: { option: null, input: "" } };
  const { stdout, stderr } = await runOverview({
    "/api/agents.md": "# Policy\n\nStay read-only.\n",
    "/api/proxy/status": proxyStatus,
    "/api/sessions": sessions,
    "/api/session-view?session_id=3": sessionView,
  });
  assert.equal(stderr, "");
  const [agents, json] = stdout.split(`${MARKER}\n`);
  assert.equal(agents, "# Policy\n\nStay read-only.\n\n");
  assert.deepEqual(JSON.parse(json), { proxy_status: proxyStatus, sessions, session_view: sessionView });
});

test("overview keeps readable fields without querying a view when no Session is active", async () => {
  const sessions = { sessions: [], active_session_id: null };
  const { stdout, stderr } = await runOverview({
    "/api/agents.md": { unavailable: "permission_denied" },
    "/api/proxy/status": { status: "stopped" },
    "/api/sessions": sessions,
  });
  assert.equal(stderr, "");
  const [agents, json] = stdout.split(`${MARKER}\n`);
  assert.equal(agents, "# agents.md unavailable: permission_denied\n\n");
  assert.deepEqual(JSON.parse(json), {
    proxy_status: { status: "stopped" }, sessions, session_view: null,
  });
});

for (const content of ["# Policy\n\nStay read-only.\n", ""]) {
  test(`overview returns successful agents.md even when other reads fail (empty=${content === ""})`, async () => {
    const { stdout, stderr } = await runOverview({
      "/api/agents.md": content,
      "/api/proxy/status": { unavailable: "permission_denied" },
      "/api/sessions": { unavailable: "permission_denied" },
    });
    assert.equal(stderr, "");
    const [agents, json] = stdout.split(`${MARKER}\n`);
    assert.equal(agents, `${content.trimEnd()}\n\n`);
    assert.deepEqual(JSON.parse(json), {
      proxy_status: { unavailable: "permission_denied" },
      sessions: { unavailable: "permission_denied" },
      session_view: { unavailable: "sessions_unavailable" },
    });
  });
}

test("overview succeeds with only proxy status readable and skips the unknown Session view", async () => {
  const { stdout, stderr } = await runOverview({
    "/api/agents.md": { unavailable: "permission_denied" },
    "/api/proxy/status": { status: "stopped" },
    "/api/sessions": { unavailable: "permission_denied" },
  });
  assert.equal(stderr, "");
  assert.deepEqual(JSON.parse(stdout.split(`${MARKER}\n`)[1]), {
    proxy_status: { status: "stopped" },
    sessions: { unavailable: "permission_denied" },
    session_view: { unavailable: "sessions_unavailable" },
  });
});

test("overview succeeds with only Sessions readable and retains the scoped view failure", async () => {
  const sessions = { sessions: [{ id: 3, name: "capture" }], active_session_id: 3 };
  const { stdout, stderr } = await runOverview({
    "/api/agents.md": { unavailable: "permission_denied" },
    "/api/proxy/status": { unavailable: "permission_denied" },
    "/api/sessions": sessions,
    "/api/session-view?session_id=3": { unavailable: "approval_timeout" },
  });
  assert.equal(stderr, "");
  assert.deepEqual(JSON.parse(stdout.split(`${MARKER}\n`)[1]), {
    proxy_status: { unavailable: "permission_denied" }, sessions,
    session_view: { unavailable: "approval_timeout" },
  });
});

test("overview fails only when all attempted management reads fail", async () => {
  const failure = await runOverview({
    "/api/agents.md": { unavailable: "permission_denied" },
    "/api/proxy/status": { unavailable: "permission_denied" },
    "/api/sessions": { unavailable: "permission_denied" },
  }).catch((error) => error);
  assert.equal(failure?.code, 1);
  assert.equal(failure?.stdout, "");
  assert.match(failure?.stderr ?? "", /cannot read ProxyCrab overview/);
});
