import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import test from "node:test";

const execFileAsync = promisify(execFile);
for (const flags of [[], ["--dryrun"]]) {
  test(`filter application preserves source and mode flags: ${flags.join(" ") || "apply"}`, async () => {
    const script = new URL("./filter-apply.mjs", import.meta.url).href;
    const input = "@uri('🙂')\n | #business/filter('a & b')";
    const result = { diagnostics: [], references: [], view: null };
    const { stdout, stderr } = await execFileAsync(process.execPath, ["--input-type=module", "-e", `
      import assert from 'node:assert/strict';
      globalThis.fetch = async (url, init) => {
        assert.equal(url.pathname, '/api/sessions/3/filter');
        assert.equal(init.method, 'PUT');
        assert.deepEqual(JSON.parse(init.body), {
          filter: { option: {kind: 'dsl'}, input: ${JSON.stringify(input)} },
          dryrun: ${flags.includes("--dryrun")}
        });
        return Response.json({ok: true, data: ${JSON.stringify(result)}});
      };
      process.argv = [process.execPath, ${JSON.stringify(script)}, '--session-id', '3', '--dsl', ${JSON.stringify(input)}, ...${JSON.stringify(flags)}];
      await import(${JSON.stringify(script)});
    `]);
    assert.equal(stderr, "");
    assert.deepEqual(JSON.parse(stdout), result);
  });
}
