import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import test from "node:test";

const exec = promisify(execFile);
const script = new URL("./log-get.mjs", import.meta.url).href;
const view = {
  session_id: 7,
  columns: [{ kind: "method", width: 55 }, { kind: "script", script_name: "business/trace", width: 160 }],
  filter: { option: { kind: "script", script_name: "business/errors" }, input: "" },
};
const range = (count) => Array.from({ length: count }, (_, index) => index + 1);

async function invoke(args, options = {}) {
  const config = {
    view, ids: range(51), columns: view.columns, filter: view.filter,
    sessionArg: null, idRequests: [{ limit: 51 }], viewSizes: [50], viewReads: 1,
    ...options,
  };
  return exec(process.execPath, ["--input-type=module", "-e", `
    import assert from 'node:assert/strict';
    const cfg = ${JSON.stringify(config)};
    let viewReads = 0, idCalls = 0, rowCalls = 0;
    const fail = () => Response.json({ok:false,error:{code:cfg.errorCode,message:'read refused'}},{status:403});
    globalThis.fetch = async (url, init) => {
      if (url.pathname === '/api/session-view') {
        viewReads++;
        assert.equal(init.method, 'GET');
        assert.equal(url.searchParams.get('session_id'), cfg.sessionArg);
        if (cfg.failAt === 'view') return fail();
        return Response.json({ok:true,data:cfg.view});
      }
      assert.equal(init.method, 'POST');
      const body = JSON.parse(init.body);
      assert.equal(body.session_id, cfg.view.session_id);
      if (url.pathname === '/api/logs/ids') {
        assert.deepEqual(body, {session_id:cfg.view.session_id, filter:cfg.filter, ...cfg.idRequests[idCalls++]});
        if (cfg.failAt === 'ids') return fail();
        const ascending = body.min_id !== undefined && body.max_id === undefined;
        const ids = cfg.ids.filter(id => (body.min_id === undefined || id > body.min_id) && (body.max_id === undefined || id < body.max_id))
          .sort((a,b) => ascending ? a-b : b-a).slice(0, body.limit).reverse();
        return Response.json({ok:true,data:{matched_ids:ids,in_progress_ids:[]}});
      }
      assert.equal(url.pathname, '/api/logs/views');
      assert.deepEqual(body.view, {columns:cfg.columns});
      assert.equal(body.logs.length, cfg.viewSizes[rowCalls++]);
      assert.ok(body.logs.every(log => Object.keys(log).join() === 'id'));
      if (cfg.failAt === 'rows' && rowCalls === (cfg.failRow ?? 1)) return fail();
      const rows = body.logs.filter(log => log.id !== cfg.missingId).map(({id}) => ({
        id, created_at:id, updated_at:id+1, outcome:'success', cells:cfg.columns.map((column, index) => id === cfg.cellErrorId && index === 1 ? '' : column.kind),
      })).reverse();
      const exceptions = body.logs.flatMap(({id}) => id === cfg.missingId ? [{id,code:'log_not_found',message:'gone'}]
        : id === cfg.cellErrorId ? [{id,column_index:1,code:'column_script_error',message:'budget exceeded'}] : []);
      return Response.json({ok:true,data:{columns:cfg.columns,rows,exceptions}});
    };
    process.once('beforeExit', () => {
      assert.equal(viewReads, cfg.viewReads);
      assert.equal(idCalls, cfg.idRequests.length);
      assert.equal(rowCalls, cfg.viewSizes.length);
    });
    process.argv = ['node', ${JSON.stringify(script)}, ...${JSON.stringify(args)}];
    await import(${JSON.stringify(script)});
  `], {
    env: { ...process.env, PROXYCRAB_API_URL: "http://127.0.0.1:18089", PROXYCRAB_API_KEY: "" },
    maxBuffer: 8 * 1024 * 1024,
    timeout: 15_000,
  });
}

async function read(args, options) {
  const { stdout, stderr } = await invoke(args, options);
  assert.equal(stderr, "");
  return JSON.parse(stdout);
}

test("log-get inherits one Session view, returns newest rows and preserves row exceptions", async () => {
  const result = await read([], { missingId: 3, cellErrorId: 35 });
  assert.equal(result.session_id, 7);
  assert.deepEqual(result.filter, view.filter);
  assert.deepEqual(result.columns, view.columns);
  assert.deepEqual(result.rows.map(row => row.id), range(51).reverse().slice(0, 50).filter(id => id !== 3));
  assert.deepEqual(result.exceptions, [
    { id: 35, column_index: 1, code: "column_script_error", message: "budget exceeded" },
    { id: 3, code: "log_not_found", message: "gone" },
  ]);
  assert.deepEqual(result.rows.find(row => row.id === 35).cells, ["method", ""]);
  assert.equal(result.hasmore, true);
  assert.equal(result.total, undefined);
});

for (const dsl of ["", "@code(ext'504')\n & @uri(reg'^https://.*')"]) {
  test(`log-get replaces columns and saved filter with explicit DSL: ${JSON.stringify(dsl)}`, async () => {
    const columns = [view.columns[1], { kind: "uri", width: 100 }, view.columns[0]];
    const filter = { option: { kind: "dsl" }, input: dsl };
    const result = await read(["--session-id", "3", "--column", "script:business/trace", "--column", "uri", "--column", "method", "--dsl", dsl, "--count", "2"], {
      view: { ...view, session_id: 3 }, sessionArg: "3", columns, filter, idRequests: [{ limit: 3 }], viewSizes: [2],
    });
    assert.deepEqual(result.columns, columns);
    assert.deepEqual(result.filter, filter);
    assert.deepEqual(result.rows.map(row => row.id), [51, 50]);
  });
}

test("log-get reverse selects the oldest matches, not the newest page reversed", async () => {
  const result = await read(["--reverse", "--count", "2"], { idRequests: [{ min_id: 0, limit: 3 }], viewSizes: [2] });
  assert.deepEqual(result.rows.map(row => row.id), [1, 2]);
  assert.equal(result.hasmore, true);
});

for (const size of [0, 50, 51]) {
  test(`log-get lookahead reports hasmore correctly for ${size} matches`, async () => {
    const result = await read([], { ids: range(size), viewSizes: size ? [50] : [] });
    assert.equal(result.rows.length, Math.min(size, 50));
    assert.equal(result.hasmore, size > 50);
    assert.deepEqual(result.columns, view.columns);
  });
}

for (const size of [0, 1]) {
  test(`log-get count=0 checks existence without rendering: ${size} matches`, async () => {
    const result = await read(["--count", "0"], { ids: range(size), idRequests: [{ limit: 1 }], viewSizes: [] });
    assert.deepEqual(result.rows, []);
    assert.deepEqual(result.exceptions, []);
    assert.equal(result.hasmore, size > 0);
  });
}

for (const reverse of [false, true]) {
  test(`log-get paginates IDs and batches rows without truncating count: reverse=${reverse}`, async () => {
    const result = await read(["--count", "10001", ...(reverse ? ["--reverse"] : [])], {
      ids: range(10002),
      idRequests: reverse ? [{ min_id: 0, limit: 10000 }, { min_id: 10000, limit: 2 }] : [{ limit: 10000 }, { max_id: 3, limit: 2 }],
      viewSizes: [...Array(50).fill(200), 1],
    });
    assert.equal(result.rows.length, 10001);
    assert.equal(result.rows[0].id, reverse ? 1 : 10002);
    assert.equal(result.rows.at(-1).id, reverse ? 10001 : 2);
    assert.equal(result.hasmore, true);
  });
}

for (const [failAt, errorCode, options] of [
  ["view", "conflict", { idRequests: [], viewSizes: [] }],
  ["ids", "redaction_failed", { viewSizes: [] }],
  ["rows", "permission_denied", { failRow: 2, idRequests: [{ limit: 202 }], viewSizes: [200, 1], ids: range(202) }],
]) {
  test(`log-get propagates ${errorCode} without fallback or partial stdout`, async () => {
    await assert.rejects(invoke(failAt === "rows" ? ["--count", "201"] : [], { failAt, errorCode, ...options }), error => {
      assert.equal(error.stdout, "");
      assert.equal(JSON.parse(error.stderr).error.code, errorCode);
      return true;
    });
  });
}

test("log-get rejects invalid arguments before reading the service", async () => {
  for (const args of [["--count", "-1"], ["--count", "1.5"], ["--session-id", "0"], ["--column", "unknown"], ["--column", "script:"], ["--log-id", "42"], ["--count", "1", "--count", "2"]]) {
    await assert.rejects(invoke(args, { viewReads: 0, idRequests: [], viewSizes: [] }), error => {
      assert.equal(error.code, 2);
      assert.equal(error.stdout, "");
      assert.equal(JSON.parse(error.stderr).error.type, "Error" /* UsageError inherits Error.name */);
      return true;
    });
  }
});
