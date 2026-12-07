import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { nextTick } from "vue";
import type { HttpApiChange } from "../api/generated/HttpApiChange";
import type { LogIdsRequest } from "../api/generated/LogIdsRequest";
import type { LogViewsRequest } from "../api/generated/LogViewsRequest";
import type { ProxyStatus } from "../api/generated/ProxyStatus";
import type { CaptureOutcome } from "../api/generated/CaptureOutcome";
import type { Column } from "../api/generated/Column";
import type { LogViewsPayload } from "../api/generated/LogViewsPayload";

const backend = vi.hoisted(() => ({
  subscribeChanges: vi.fn(),
  applyFilter: vi.fn(),
  replaceSessionView: undefined as ReturnType<typeof vi.fn> | undefined,
  getSessionView: vi.fn(),
  getLogIds: vi.fn(),
  getLogViews: vi.fn(),
}));
vi.mock("../api/runtime-backend", () => ({ runtimeBackend: backend }));
vi.mock("./app", () => ({ reportError: vi.fn() }));
import { createLogsStore, type LogsStore } from "./logs";
import { proxyStore } from "./proxy";

let changed: (change: HttpApiChange) => void;
async function emitChange(change: HttpApiChange): Promise<void> {
  changed(change);
  await vi.advanceTimersByTimeAsync(40);
}

let logs: LogsStore;
const records = new Map<number, CaptureOutcome>();

function status(
  latest: Record<string, number>,
  active: Record<string, number[]> = {},
): ProxyStatus {
  return {
    status: "running",
    host: "127.0.0.1",
    port: 8089,
    started_at: 1,
    active_netlog: active,
    latest_netlog_id: latest,
    active_bypass_count: 0,
  };
}

async function flush(): Promise<void> {
  await nextTick();
  await vi.advanceTimersByTimeAsync(0);
}

beforeEach(async () => {
  vi.resetAllMocks();
  backend.replaceSessionView = undefined;
  backend.applyFilter.mockResolvedValue({ diagnostics: [], references: [], view: null });
  vi.useFakeTimers();
  vi.stubGlobal("window", Object.assign(new EventTarget(), { setTimeout, clearTimeout }));
  backend.subscribeChanges.mockImplementation(async (handler) => {
    changed = handler;
    return () => {};
  });
  records.clear();
  backend.getSessionView.mockResolvedValue({
    session_id: 7,
    columns: [],
    filter: { option: null, input: "" },
  });
  backend.getLogIds.mockImplementation(async (request: LogIdsRequest) => {
    const ids = [...records.keys()]
      .filter((id) => request.ids == null || request.ids.includes(id))
      .filter((id) => request.min_id == null || id > request.min_id)
      .filter((id) => request.max_id == null || id < request.max_id)
      .sort((a, b) => b - a)
      .slice(0, request.limit ?? 5000);
    return {
      matched_ids: ids,
      in_progress_ids: ids.filter((id) => records.get(id) === "in_progress"),
    };
  });
  backend.getLogViews.mockImplementation(async (request: LogViewsRequest) => ({
    columns: request.view?.columns ?? [],
    rows: request.logs.map(({ id }) => ({
      id,
      created_at: 1,
      updated_at: records.get(id) === "in_progress" ? 1 : 2,
      outcome: records.get(id) ?? "success",
      cells: request.view?.columns.map(() => "") ?? [],
    })),
    exceptions: [],
  }));
  proxyStore.applyStatus(status({}));
  logs = createLogsStore();
  logs.view(7);
  await flush();
  expect(logs.loading).toBe(false);
  logs.startPolling();
  await flush();
  backend.getLogIds.mockClear();
});

afterEach(() => {
  logs.dispose();
  proxyStore.applyStatus({ status: "stopped" });
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function renderColumns(request: LogViewsRequest, timestamp = 2): LogViewsPayload {
  const columns = request.view!.columns;
  return {
    columns,
    rows: request.logs
      .filter((log) => log.updated_at === undefined || log.updated_at < timestamp)
      .map(({ id }) => ({
        id,
        created_at: 1,
        updated_at: timestamp,
        outcome: "success" as const,
        cells: columns.map((column) =>
          column.kind === "script" ? column.script_name : column.kind,
        ),
      })),
    exceptions: [],
  };
}

async function primeColumns(columns: Column[], ids = [1]): Promise<void> {
  backend.getSessionView.mockResolvedValue({
    session_id: 7,
    columns,
    filter: { option: null, input: "" },
  });
  backend.getLogViews.mockImplementation(async (request: LogViewsRequest) =>
    renderColumns(request),
  );
  for (const id of ids) records.set(id, "success");
  logs.applyColumns(columns);
  logs.ids = ids;
  logs.setViewportIds(ids);
  await flush();
  backend.getLogViews.mockClear();
}

const uri: Column = { kind: "uri", width: 140 };
const method: Column = { kind: "method", width: 80 };
const code: Column = { kind: "code", width: 60 };
const script: Column = { kind: "script", script_name: "status", width: 100 };

test.each([true, false])(
  "applyFilter updates results and persists only with a write API (persist=%s)",
  async (persist) => {
    if (persist) backend.replaceSessionView = vi.fn();
    const filter = {
      option: { kind: "column" as const, column: { kind: "uri" as const }, regex: false },
      input: "/a.*[x]",
    };
    logs.ids = [2, 1];
    backend.getLogIds.mockResolvedValue({ matched_ids: [2], in_progress_ids: [] });
    expect(await logs.applyFilter(filter)).toEqual({ diagnostics: [], references: [], view: null });
    expect(logs.appliedFilter).toEqual(filter);
    expect(logs.sortedIds).toEqual([2]);
    expect(backend.getLogIds).toHaveBeenCalledWith(
      expect.objectContaining({ session_id: 7, filter }),
    );
    expect(backend.applyFilter).toHaveBeenCalledExactlyOnceWith(7, { filter, dryrun: false });
  },
);

test.each([true, false])("dryrun and invalid apply preserve the current filter and IDs (dryrun=%s)", async dryrun => {
  const previous = { option: null, input: "" };
  logs.appliedFilter = previous;
  logs.ids = [2, 1];
  backend.getLogIds.mockClear();
  const result = { diagnostics: [{ message: "invalid DSL", start: 0, end: 4 }], references: [], view: null };
  backend.applyFilter.mockResolvedValue(result);
  expect(await logs.applyFilter({ option: { kind: "dsl" }, input: "bad(" }, dryrun)).toEqual(result);
  expect(logs.appliedFilter).toEqual(previous);
  expect(logs.ids).toEqual([2, 1]);
  expect(backend.getLogIds).not.toHaveBeenCalled();
});

test("valid dryrun does not query logs; failed local queries preserve the current results", async () => {
  logs.ids = [2, 1];
  const previous = JSON.parse(JSON.stringify(logs.appliedFilter));
  const filter = { option: { kind: "dsl" as const }, input: "@id > 20" };
  backend.getLogIds.mockClear();
  await logs.applyFilter(filter, true);
  expect(backend.getLogIds).not.toHaveBeenCalled();
  backend.getLogIds.mockRejectedValue(new Error("network"));
  expect(await logs.applyFilter(filter)).toBeNull();
  expect(logs.appliedFilter).toEqual(previous);
  expect(logs.ids).toEqual([2, 1]);
});

test("duplicate builtin and script columns share request evaluation and cached value/error records", async () => {
  const columns = [uri, script, { ...uri, width: 200 }, { ...script, width: 150 }];
  await primeColumns(columns);
  expect(logs.row(1).cells.size).toBe(2);
  expect(logs.row(1).cells.get("uri")?.value).toBe("uri");
  expect(logs.row(1).cells.get("script:status")?.value).toBe("status");
  logs.clearRows();
  logs.setViewportIds([1]);
  await flush();
  expect(backend.getLogViews).toHaveBeenCalledWith(
    expect.objectContaining({ view: { columns: [uri, script] } }),
  );
});

test("layout reorder, resize and duplicate additions retain cached rows without log reads", async () => {
  await primeColumns([uri, script]);
  const cached = logs.rowsById.get(1);
  logs.applyColumns([{ ...script, width: 200 }, uri, { ...uri, width: 70 }]);
  logs.setViewportIds([1]);
  await flush();
  expect(logs.rowsById.get(1)).toBe(cached);
  expect(backend.getLogViews).not.toHaveBeenCalled();
});

test("adding a column fetches only missing content without a conditional timestamp", async () => {
  await primeColumns([uri, script]);
  const previous = logs.row(1).cells.get("uri");
  logs.applyColumns([uri, code, script]);
  logs.setViewportIds([1]);
  await flush();
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
  expect(backend.getLogViews).toHaveBeenCalledWith({
    session_id: 7,
    logs: [{ id: 1 }],
    view: { columns: [code] },
  });
  expect(logs.row(1).cells.get("code")?.value).toBe("code");
  expect(logs.row(1).cells.get("uri")).toBe(previous);
});

test("rows with different missing cells are grouped by missing column keys", async () => {
  await primeColumns([uri, method], [2, 1]);
  logs.row(1).cells.delete("uri");
  logs.row(2).cells.delete("method");
  logs.setViewportIds([2, 1]);
  await flush();
  expect(backend.getLogViews).toHaveBeenCalledTimes(2);
  expect(backend.getLogViews).toHaveBeenCalledWith({
    session_id: 7,
    logs: [{ id: 1 }],
    view: { columns: [uri] },
  });
  expect(backend.getLogViews).toHaveBeenCalledWith({
    session_id: 7,
    logs: [{ id: 2 }],
    view: { columns: [method] },
  });
});

test("a removed column is not requested by a group waiting behind another read", async () => {
  await primeColumns([uri, code], [2, 1]);
  logs.row(2).cells.delete("uri");
  logs.row(1).cells.delete("code");
  let complete!: () => void;
  backend.getLogViews.mockImplementationOnce(
    (request: LogViewsRequest) =>
      new Promise((resolve) => {
        complete = () => resolve(renderColumns(request));
      }),
  );
  logs.setViewportIds([2, 1]);
  await flush();
  logs.applyColumns([uri]);
  complete();
  await flush();
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
  expect(logs.row(1).cells.has("code")).toBe(false);
});

test("removed content is reclaimed immediately after its last layout reference disappears", async () => {
  await primeColumns([uri, script, { ...script, width: 200 }]);
  logs.applyColumns([uri, script]);
  expect(logs.row(1).cells.has("script:status")).toBe(true);
  logs.applyColumns([uri]);
  expect(logs.row(1).cells.has("script:status")).toBe(false);
  logs.setViewportIds([1]);
  await flush();
  expect(backend.getLogViews).not.toHaveBeenCalled();
  logs.applyColumns([uri, script]);
  logs.setViewportIds([1]);
  await flush();
  expect(backend.getLogViews).toHaveBeenCalledWith(
    expect.objectContaining({ view: { columns: [script] } }),
  );
});

test("empty cells and failed script cells are cached rather than requested repeatedly", async () => {
  await primeColumns([uri, script]);
  logs.clearRows();
  backend.getLogViews.mockImplementation(async (request: LogViewsRequest) => {
    const payload = renderColumns(request);
    payload.rows[0].cells = ["", ""];
    payload.exceptions = [
      { id: 1, column_index: 1, code: "column_script_error", message: "failed" },
    ];
    return payload;
  });
  logs.setViewportIds([1]);
  await flush();
  expect(logs.row(1).cells.get("uri")?.value).toBe("");
  expect(logs.cellError(1, "script:status")).toBe("failed");
  backend.getLogViews.mockClear();
  logs.applyColumns([script, uri, { ...script, width: 200 }]);
  logs.setViewportIds([1]);
  await flush();
  expect(logs.cellError(1, "script:status")).toBe("failed");
  expect(backend.getLogViews).not.toHaveBeenCalled();
  logs.applyColumns([uri]);
  expect(logs.cellError(1, "script:status")).toBeUndefined();
});

test("named script changes preserve unrelated cell records and request only that script", async () => {
  const other: Column = { kind: "script", script_name: "other", width: 100 };
  await primeColumns([uri, script, other]);
  const previousUri = logs.row(1).cells.get("uri");
  const previousOther = logs.row(1).cells.get("script:other");
  await emitChange({ resources: [{ kind: "column_scripts", names: ["status"] }] });
  await flush();
  expect(backend.getLogViews).toHaveBeenCalledWith({
    session_id: 7,
    logs: [{ id: 1 }],
    view: { columns: [script] },
  });
  expect(logs.row(1).cells.get("uri")).toBe(previousUri);
  expect(logs.row(1).cells.get("script:other")).toBe(previousOther);
});

test("in-flight responses are mapped by their request keys despite a layout reorder", async () => {
  await primeColumns([uri, method]);
  logs.clearRows();
  let complete!: () => void;
  backend.getLogViews.mockImplementationOnce(
    (request: LogViewsRequest) =>
      new Promise((resolve) => {
        complete = () => resolve(renderColumns(request));
      }),
  );
  logs.setViewportIds([1]);
  await flush();
  logs.applyColumns([method, uri]);
  logs.setViewportIds([1]);
  complete();
  await flush();
  expect(logs.row(1).cells.get("uri")?.value).toBe("uri");
  expect(logs.row(1).cells.get("method")?.value).toBe("method");
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
});

test("remove-and-readd cannot revive an old in-flight result for the same column key", async () => {
  await primeColumns([script]);
  logs.clearRows();
  let complete!: () => void;
  backend.getLogViews.mockImplementationOnce(
    (request: LogViewsRequest) =>
      new Promise((resolve) => {
        complete = () => {
          const payload = renderColumns(request);
          payload.rows[0].cells = ["obsolete"];
          resolve(payload);
        };
      }),
  );
  logs.setViewportIds([1]);
  await flush();
  logs.applyColumns([]);
  logs.applyColumns([script]);
  logs.setViewportIds([1]);
  complete();
  await flush();
  expect(logs.row(1).cells.get("script:status")?.value).toBe("status");
  expect(backend.getLogViews).toHaveBeenCalledTimes(2);
});

test("a new log timestamp invalidates old cells and fills the remaining visible columns", async () => {
  await primeColumns([uri, method]);
  backend.getLogViews.mockImplementation(async (request: LogViewsRequest) =>
    renderColumns(request, 3),
  );
  logs.applyColumns([uri, method, code]);
  logs.setViewportIds([1]);
  await flush();
  expect(logs.row(1).updated_at).toBe(3);
  expect(logs.row(1).cells.size).toBe(3);
  expect(backend.getLogViews).toHaveBeenCalledTimes(2);
  expect(backend.getLogViews).toHaveBeenCalledWith({
    session_id: 7,
    logs: [{ id: 1 }],
    view: { columns: [uri, method] },
  });
});

test("script invalidation precedes an awaited view read and preserves valid cells in an old response", async () => {
  await primeColumns([uri, script]);
  logs.clearRows();
  let completeView!: () => void;
  backend.getSessionView.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        completeView = () =>
          resolve({ session_id: 7, columns: [uri, script], filter: { option: null, input: "" } });
      }),
  );
  let completeRows!: () => void;
  backend.getLogViews.mockImplementationOnce(
    (request: LogViewsRequest) =>
      new Promise((resolve) => {
        completeRows = () => {
          const payload = renderColumns(request);
          payload.rows[0].cells = ["uri", "obsolete"];
          resolve(payload);
        };
      }),
  );
  logs.setViewportIds([1]);
  await flush();
  await emitChange({ resources: [{ kind: "column_scripts", names: ["status"] }] });
  completeRows();
  await flush();
  expect(logs.row(1).cells.get("uri")?.value).toBe("uri");
  expect(logs.row(1).cells.get("script:status")?.value).toBe("status");
  expect(backend.getLogViews).toHaveBeenCalledTimes(2);
  expect(backend.getLogViews).toHaveBeenLastCalledWith({
    session_id: 7,
    logs: [{ id: 1 }],
    view: { columns: [script] },
  });
  completeView();
  await flush();
});

test("a removed column cannot be resurrected by an in-flight response", async () => {
  await primeColumns([uri, script]);
  logs.clearRows();
  let complete!: () => void;
  backend.getLogViews.mockImplementationOnce(
    (request: LogViewsRequest) =>
      new Promise((resolve) => {
        complete = () => resolve(renderColumns(request));
      }),
  );
  logs.setViewportIds([1]);
  await flush();
  logs.applyColumns([uri]);
  complete();
  await flush();
  expect([...logs.row(1).cells.keys()]).toEqual(["uri"]);
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
  logs.applyColumns([]);
  expect(logs.row(1).cells.size).toBe(0);
  await flush();
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
});

test("polling uses a conditional timestamp only when every requested unique cell is cached", async () => {
  await primeColumns([uri, { ...uri, width: 200 }]);
  proxyStore.applyStatus(status({}, { 7: [1] }));
  await logs.poll();
  expect(backend.getLogViews).toHaveBeenLastCalledWith({
    session_id: 7,
    logs: [{ id: 1, updated_at: 2 }],
    view: { columns: [uri] },
  });
  logs.row(1).cells.delete("uri");
  await logs.poll();
  expect(backend.getLogViews).toHaveBeenLastCalledWith({
    session_id: 7,
    logs: [{ id: 1 }],
    view: { columns: [uri] },
  });
  expect(logs.row(1).cells.get("uri")?.value).toBe("uri");
});

test("full invalidation rejects old in-flight rows and rebuilds the current cells", async () => {
  await primeColumns([uri, script]);
  logs.clearRows();
  let complete!: () => void;
  backend.getLogViews.mockImplementationOnce(
    (request: LogViewsRequest) =>
      new Promise((resolve) => {
        complete = () => {
          const payload = renderColumns(request);
          payload.rows[0].cells = ["old", "old"];
          resolve(payload);
        };
      }),
  );
  logs.setViewportIds([1]);
  await flush();
  await emitChange({ resources: [{ kind: "all" }] });
  complete();
  await flush();
  expect(logs.row(1).cells.get("uri")?.value).toBe("uri");
  expect(logs.row(1).cells.get("script:status")?.value).toBe("status");
});

test("row LRU capacity, visible/active protection and 200-row request batches are preserved", async () => {
  await primeColumns([uri], [2, 1]);
  logs.setViewportIds([2]);
  proxyStore.applyStatus(status({}, { 7: [1] }));
  logs.ids = Array.from({ length: 5002 }, (_, index) => 5002 - index);
  await logs.finalize([...logs.ids].reverse());
  expect(logs.rowsById.size).toBe(5000);
  expect(logs.rowsById.has(1)).toBe(true);
  expect(logs.rowsById.has(2)).toBe(true);
  expect(logs.rowsById.has(3)).toBe(false);
  expect(logs.rowsById.has(4)).toBe(false);
  expect(backend.getLogViews.mock.calls.every(([request]) => request.logs.length <= 200)).toBe(
    true,
  );
});

test("older log responses cannot overwrite newer cached metadata or cells", async () => {
  await primeColumns([uri]);
  backend.getLogViews.mockImplementation(async (request: LogViewsRequest) =>
    renderColumns(request, 1),
  );
  await logs.finalize([1]);
  expect(logs.row(1).updated_at).toBe(2);
  expect(logs.row(1).cells.get("uri")?.value).toBe("uri");
});

test("coalesced short requests are discovered with an empty active list and no active Session", async () => {
  records.set(1, "success");
  records.set(2, "failed");
  proxyStore.applyStatus(status({ 7: 2 }));
  await flush();
  expect(logs.ids).toEqual([2, 1]);
  expect(backend.getLogIds).toHaveBeenCalledTimes(1);
  expect(backend.getLogIds).toHaveBeenCalledWith(
    expect.objectContaining({ session_id: 7, min_id: 0 }),
  );
  await vi.advanceTimersByTimeAsync(10_000);
  expect(backend.getLogIds).toHaveBeenCalledTimes(1);
});

test("unchanged snapshots and other Sessions do not query the displayed Session", async () => {
  proxyStore.applyStatus(status({ 8: 10 }, { 8: [10] }));
  await flush();
  proxyStore.applyStatus(status({ 8: 11 }, { 8: [11] }));
  await flush();
  await vi.advanceTimersByTimeAsync(10_000);
  expect(backend.getLogIds).not.toHaveBeenCalled();

  records.set(1, "success");
  proxyStore.applyStatus(status({ 7: 1 }));
  await flush();
  backend.getLogIds.mockClear();
  proxyStore.applyStatus(status({ 7: 1 }));
  await flush();
  expect(backend.getLogIds).not.toHaveBeenCalled();
});

test("active requests poll their rows and refresh once more on completion", async () => {
  records.set(1, "in_progress");
  proxyStore.applyStatus(status({ 7: 1 }, { 7: [1] }));
  await flush();
  expect(logs.ids).toEqual([1]);
  expect(logs.row(1).outcome).toBe("in_progress");
  backend.getLogViews.mockClear();
  backend.getLogIds.mockClear();
  await vi.advanceTimersByTimeAsync(1000);
  expect(backend.getLogViews).toHaveBeenCalledTimes(1);
  expect(backend.getLogIds).not.toHaveBeenCalled();

  records.set(1, "success");
  proxyStore.applyStatus(status({ 7: 1 }));
  await flush();
  expect(logs.row(1).outcome).toBe("success");
  const queries = backend.getLogViews.mock.calls.length;
  await vi.advanceTimersByTimeAsync(10_000);
  expect(backend.getLogViews).toHaveBeenCalledTimes(queries);
});

test("empty-input Lua filters re-evaluate membership when a capture completes", async () => {
  logs.appliedFilter = { option: { kind: "script", script_name: "pending" }, input: "" };
  backend.getLogIds.mockImplementation(async (request: LogIdsRequest) => ({
    matched_ids:
      request.filter?.option?.kind === "script" && records.get(1) === "success" ? [] : [1],
    in_progress_ids: records.get(1) === "in_progress" ? [1] : [],
  }));
  records.set(1, "in_progress");
  proxyStore.applyStatus(status({ 7: 1 }, { 7: [1] }));
  await flush();
  expect(logs.ids).toEqual([1]);
  expect(backend.getLogIds).toHaveBeenCalledWith(
    expect.objectContaining({ filter: logs.appliedFilter, ids: [1] }),
  );

  records.set(1, "success");
  proxyStore.applyStatus(status({ 7: 1 }));
  await flush();
  expect(logs.ids).toEqual([]);
});

test("failed discovery retries even after every request has completed", async () => {
  records.set(1, "success");
  backend.getLogIds.mockRejectedValueOnce(new Error("temporary network failure"));
  proxyStore.applyStatus(status({ 7: 1 }));
  await flush();
  expect(logs.ids).toEqual([]);
  await vi.advanceTimersByTimeAsync(1000);
  expect(logs.ids).toEqual([1]);
  expect(backend.getLogIds).toHaveBeenCalledTimes(2);
});

test("column script changes refresh cached visible cells without changing log timestamps", async () => {
  const columns: Column[] = [{ kind: "script", script_name: "business/status", width: 100 }];
  backend.getSessionView.mockResolvedValue({
    session_id: 7,
    columns,
    filter: { option: null, input: "" },
  });
  logs.applyColumns(columns);
  logs.ids = [1];
  let value = "old";
  backend.getLogViews.mockImplementation(async (request: LogViewsRequest) => ({
    columns,
    rows: request.logs.map(({ id }) => ({
      id,
      created_at: 1,
      updated_at: 2,
      outcome: "success",
      cells: [value],
    })),
    exceptions: [],
  }));
  logs.setViewportIds([1]);
  await flush();
  expect(logs.row(1).cells.get("script:business/status")?.value).toBe("old");
  backend.getLogViews.mockClear();
  value = "new";
  await emitChange({
    resources: [{ kind: "column_scripts", names: ["business/status"] }, { kind: "session_view" }],
  });
  await flush();
  expect(logs.row(1).cells.get("script:business/status")?.value).toBe("new");
  expect(backend.getLogViews).toHaveBeenCalledWith(expect.objectContaining({ logs: [{ id: 1 }] }));
  expect(backend.getLogIds).not.toHaveBeenCalled();
});

test("unrelated column script changes keep cached rows", async () => {
  const columns: Column[] = [{ kind: "script", script_name: "status", width: 100 }];
  backend.getSessionView.mockResolvedValue({
    session_id: 7,
    columns,
    filter: { option: null, input: "" },
  });
  logs.applyColumns(columns);
  logs.ids = [1];
  logs.setViewportIds([1]);
  await flush();
  const cached = logs.rowsById.get(1);
  backend.getLogViews.mockClear();
  await emitChange({
    resources: [{ kind: "column_scripts", names: ["other"] }, { kind: "session_view" }],
  });
  await flush();
  expect(logs.rowsById.get(1)).toBe(cached);
  expect(backend.getLogViews).not.toHaveBeenCalled();
});

test("changed column scripts re-evaluate a local filter even when the column is hidden", async () => {
  const filter = {
    option: {
      kind: "column" as const,
      column: { kind: "script" as const, script_name: "status" },
      regex: false,
    },
    input: "ok",
  };
  logs.appliedFilter = filter;
  logs.ids = [1];
  records.set(2, "success");
  await emitChange({
    resources: [{ kind: "column_scripts", names: ["status"] }, { kind: "session_view" }],
  });
  await flush();
  expect(logs.ids).toEqual([2]);
  expect(logs.appliedFilter).toEqual(filter);
  expect(backend.getLogIds).toHaveBeenCalledWith(expect.objectContaining({ filter }));
});

test("DSL refreshes after hidden column script changes and whitespace DSL is inactive", async () => {
  const filter = { option: { kind: "dsl" as const }, input: "status(ext'ok') & @uri('api')" };
  logs.appliedFilter = filter;
  logs.ids = [1];
  records.set(2, "success");
  await emitChange({ resources: [{ kind: "column_scripts", names: ["status"] }] });
  await flush();
  expect(logs.ids).toEqual([2]);
  expect(logs.appliedFilter).toEqual(filter);
  expect(backend.getLogIds).toHaveBeenCalledWith(expect.objectContaining({ filter }));
  logs.appliedFilter = { option: { kind: "dsl" }, input: " \n\t " };
  expect(logs.filterActive).toBe(false);
});

test.each(["dsl", "script"] as const)(
  "filter-script changes refresh local %s membership",
  async (kind) => {
    const filter =
      kind === "dsl"
        ? { option: { kind: "dsl" as const }, input: "#business/filter('argument')" }
        : {
            option: { kind: "script" as const, script_name: "business/filter" },
            input: "argument",
          };
    logs.appliedFilter = filter;
    logs.ids = [1];
    records.set(2, "success");
    await emitChange({ resources: [{ kind: "filter_scripts" }] });
    await flush();
    expect(logs.ids).toEqual([2]);
    expect(logs.appliedFilter).toEqual(filter);
    expect(backend.getLogIds).toHaveBeenCalledWith(expect.objectContaining({ filter }));
  },
);

test.each(["all", "other-session", "builtins"] as const)(
  "column cache invalidation handles %s",
  async (scenario) => {
    const columns: Column[] =
      scenario === "builtins"
        ? [{ kind: "method", width: 100 }]
        : [{ kind: "script", script_name: "status", width: 100 }];
    backend.getSessionView.mockResolvedValue({
      session_id: 7,
      columns,
      filter: { option: null, input: "" },
    });
    logs.applyColumns(columns);
    logs.ids = [1];
    logs.setViewportIds([1]);
    await flush();
    backend.getLogViews.mockClear();
    await emitChange(
      scenario === "all"
        ? { resources: [{ kind: "all" }] }
        : {
            resources: [{ kind: "column_scripts", names: ["status"] }],
            ...(scenario === "other-session" ? { session_id: 8 } : {}),
          },
    );
    await flush();
    if (scenario === "all") expect(backend.getLogIds).toHaveBeenCalled();
    else expect(backend.getLogViews).not.toHaveBeenCalled();
  },
);

test("column invalidation discards a response rendered before the script changed", async () => {
  const columns: Column[] = [{ kind: "script", script_name: "status", width: 100 }];
  backend.getSessionView.mockResolvedValue({
    session_id: 7,
    columns,
    filter: { option: null, input: "" },
  });
  logs.applyColumns(columns);
  logs.ids = [2, 1];
  let resolveOld!: (value: unknown) => void;
  backend.getLogViews.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        resolveOld = resolve;
      }),
  );
  backend.getLogViews.mockImplementation(async (request: LogViewsRequest) => ({
    columns,
    rows: request.logs.map(({ id }) => ({
      id,
      created_at: 1,
      updated_at: 2,
      outcome: "success",
      cells: ["new"],
    })),
    exceptions: [],
  }));
  logs.setViewportIds([2]);
  await flush();
  await emitChange({ resources: [{ kind: "column_scripts", names: ["status"] }] });
  await flush();
  resolveOld({
    columns,
    rows: [{ id: 2, created_at: 1, updated_at: 2, outcome: "success", cells: ["old"] }],
    exceptions: [],
  });
  await flush();
  expect(logs.row(2).cells.get("script:status")?.value).toBe("new");
});

test("discarded records advance discovery without keeping idle polling alive", async () => {
  proxyStore.applyStatus(status({ 7: 5 }));
  await flush();
  expect(logs.ids).toEqual([]);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(backend.getLogIds).toHaveBeenCalledTimes(1);
  records.set(6, "success");
  proxyStore.applyStatus(status({ 7: 6 }));
  await flush();
  expect(logs.ids).toEqual([6]);
  expect(backend.getLogIds).toHaveBeenLastCalledWith(expect.objectContaining({ min_id: 5 }));
});
