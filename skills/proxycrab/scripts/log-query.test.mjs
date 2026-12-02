import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import test from "node:test";

const execFileAsync = promisify(execFile);

test("DSL query sends multiline source verbatim without saving anything", async () => {
  const script = new URL("./log-query.mjs", import.meta.url).href;
  const input = "@id > 20 & @created_at <= timestamp'2026-12-01 20:36:11 GMT+08:00' & @code(ext'504') & @method(ext'POST')\n & @uri(reg'^https://.*\\d+') & #business/filter('arg & text')";
  const payload = { matched_ids: [42], in_progress_ids: [] };
  const { stdout, stderr } = await execFileAsync(process.execPath, ["--input-type=module", "-e", `
    import assert from 'node:assert/strict';
    globalThis.fetch = async (url, init) => {
      assert.equal(url.pathname, '/api/logs/ids');
      assert.equal(init.method, 'POST');
      assert.deepEqual(JSON.parse(init.body), {
        session_id: 3, limit: 10, filter: {option: {kind: 'dsl'}, input: ${JSON.stringify(input)}}
      });
      return Response.json({ok: true, data: ${JSON.stringify(payload)}});
    };
    process.argv = [process.execPath, ${JSON.stringify(script)}, '--session-id', '3', '--limit', '10', '--dsl', ${JSON.stringify(input)}];
    await import(${JSON.stringify(script)});
  `]);
  assert.equal(stderr, "");
  assert.deepEqual(JSON.parse(stdout), payload);
});
