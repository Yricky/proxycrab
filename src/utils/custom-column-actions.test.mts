import { expect, test, vi } from "vitest";
import type { Backend } from "../api/backend";
import { BackendError } from "../api/backend-error";
import {
  generatedColumnScript,
  generatedColumnScriptName,
  type CustomColumnTarget,
} from "./custom-column";
import { addCustomColumn } from "./custom-column-actions";

function mockBackend(overrides: Partial<Backend> = {}) {
  const backend = {
    listColumnScripts: vi.fn(async () => []),
    getSessionView: vi.fn(async () => ({
      session_id: 7,
      columns: [{ kind: "method", width: 80 }],
      filter: { option: null, input: "" },
    })),
    createColumnScript: vi.fn(async () => undefined),
    updateColumnScript: vi.fn(async () => undefined),
    deleteColumnScript: vi.fn(async () => undefined),
    replaceSessionView: vi.fn(async (_sessionId: number | null, request: any) => ({
      session_id: 7,
      columns: request.columns,
      filter: { option: null, input: "" },
    })),
    ...overrides,
  };
  return backend as typeof backend & Backend;
}

const target: CustomColumnTarget = {
  kind: "json",
  side: "response",
  segments: [{ key: "data" }, { key: "code" }],
};
const scriptName = generatedColumnScriptName(target);
const content = generatedColumnScript(target);

test("creates a generated script and appends the script column to the end of the session view", async () => {
  const backend = mockBackend();
  const result = await addCustomColumn(backend, { sessionId: 7, target });
  expect(result).toEqual({
    status: "created",
    scriptName,
    column: { kind: "script", script_name: scriptName, width: 100 },
  });
  expect(backend.createColumnScript).toHaveBeenCalledWith({ name: scriptName, content });
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, {
    columns: [
      { kind: "method", width: 80 },
      { kind: "script", script_name: scriptName, width: 100 },
    ],
  });
});

test("creates query and header columns through the same orchestration", async () => {
  const backend = mockBackend();
  const query = { kind: "query", name: "page" } as const;
  const header = { kind: "header", side: "request", name: "X-Trace-Id" } as const;
  await addCustomColumn(backend, { sessionId: 7, target: query });
  await addCustomColumn(backend, { sessionId: 7, target: header });
  expect(backend.createColumnScript).toHaveBeenNthCalledWith(1, {
    name: generatedColumnScriptName(query),
    content: expect.stringContaining("entry.req.uri.query"),
  });
  expect(backend.createColumnScript).toHaveBeenNthCalledWith(2, {
    name: generatedColumnScriptName(header),
    content: expect.stringContaining('entry.req.headers:get_all("x-trace-id")'),
  });
});

test("reuses the deterministic script when content is unchanged", async () => {
  const backend = mockBackend({
    listColumnScripts: vi.fn(async () => [{ name: scriptName, content }]),
  });
  const result = await addCustomColumn(backend, { sessionId: 7, target });
  expect(result.status).toBe("reused");
  expect(backend.createColumnScript).not.toHaveBeenCalled();
  expect(backend.updateColumnScript).not.toHaveBeenCalled();
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, {
    columns: [
      { kind: "method", width: 80 },
      { kind: "script", script_name: scriptName, width: 100 },
    ],
  });
});

test("checks the script first and returns exists without appending when the session already has the column", async () => {
  const backend = mockBackend({
    getSessionView: vi.fn(async () => ({
      session_id: 7,
      columns: [{ kind: "script", script_name: scriptName, width: 120 }],
      filter: { option: null, input: "" },
    })),
    listColumnScripts: vi.fn(async () => [{ name: scriptName, content }]),
  });
  const result = await addCustomColumn(backend, {
    sessionId: 7,
    target,
    confirmOverwrite: vi.fn(),
  });
  expect(result).toEqual({
    status: "exists",
    scriptName,
    column: { kind: "script", script_name: scriptName, width: 120 },
  });
  expect(backend.createColumnScript).not.toHaveBeenCalled();
  expect(backend.updateColumnScript).not.toHaveBeenCalled();
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
});

test("resolves script conflicts before checking whether the session column exists", async () => {
  const backend = mockBackend({
    getSessionView: vi.fn(async () => ({
      session_id: 7,
      columns: [{ kind: "script", script_name: scriptName, width: 120 }],
      filter: { option: null, input: "" },
    })),
    listColumnScripts: vi.fn(async () => [{ name: scriptName, content: "old script" }]),
  });
  const confirmOverwrite = vi.fn(async () => true);
  const result = await addCustomColumn(backend, { sessionId: 7, target, confirmOverwrite });
  expect(result.status).toBe("exists");
  expect(confirmOverwrite).toHaveBeenCalledTimes(1);
  expect(backend.updateColumnScript).toHaveBeenCalledWith(scriptName, { content });
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
});

test("cancels when conflicting script overwrite is declined", async () => {
  const backend = mockBackend({
    listColumnScripts: vi.fn(async () => [{ name: scriptName, content: "old script" }]),
  });
  const confirmOverwrite = vi.fn(async () => false);
  const result = await addCustomColumn(backend, { sessionId: 7, target, confirmOverwrite });
  expect(result).toEqual({ status: "cancelled", scriptName });
  expect(confirmOverwrite).toHaveBeenCalledWith({
    scriptName,
    existing: "old script",
    replacement: content,
  });
  expect(backend.updateColumnScript).not.toHaveBeenCalled();
  expect(backend.replaceSessionView).not.toHaveBeenCalled();
});

test("overwrites a conflicting script after confirmation and continues adding the column", async () => {
  const backend = mockBackend({
    listColumnScripts: vi.fn(async () => [{ name: scriptName, content: "old script" }]),
  });
  const confirmOverwrite = vi.fn(async () => true);
  const result = await addCustomColumn(backend, { sessionId: 7, target, confirmOverwrite });
  expect(result.status).toBe("overwritten");
  expect(backend.updateColumnScript).toHaveBeenCalledWith(scriptName, { content });
  expect(backend.createColumnScript).not.toHaveBeenCalled();
  expect(backend.replaceSessionView).toHaveBeenCalledWith(7, {
    columns: [
      { kind: "method", width: 80 },
      { kind: "script", script_name: scriptName, width: 100 },
    ],
  });
});

test("treats a concurrent create conflict as an existing script", async () => {
  const backend = mockBackend({
    listColumnScripts: vi
      .fn()
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([{ name: scriptName, content }]),
    createColumnScript: vi.fn(async () => {
      throw new BackendError({ code: "conflict", message: "script already exists" });
    }),
  });
  const result = await addCustomColumn(backend, { sessionId: 7, target });
  expect(result.status).toBe("reused");
  expect(backend.replaceSessionView).toHaveBeenCalledTimes(1);
});

test("removes a newly created script when reading or updating the session view fails", async () => {
  const backend = mockBackend({
    replaceSessionView: vi.fn(async () => {
      throw new Error("denied");
    }),
  });
  await expect(addCustomColumn(backend, { sessionId: 7, target })).rejects.toThrow("denied");
  expect(backend.deleteColumnScript).toHaveBeenCalledWith(scriptName);
});

test("removes a created script when reading the session view fails", async () => {
  const backend = mockBackend({
    getSessionView: vi.fn(async () => {
      throw new Error("denied");
    }),
  });
  await expect(addCustomColumn(backend, { sessionId: 7, target })).rejects.toThrow("denied");
  expect(backend.deleteColumnScript).toHaveBeenCalledWith(scriptName);
});

test("restores a conflicting script when the session view update fails", async () => {
  const backend = mockBackend({
    listColumnScripts: vi.fn(async () => [{ name: scriptName, content: "old script" }]),
    replaceSessionView: vi.fn(async () => {
      throw new Error("denied");
    }),
  });
  await expect(
    addCustomColumn(backend, { sessionId: 7, target, confirmOverwrite: () => true }),
  ).rejects.toThrow("denied");
  expect(backend.updateColumnScript).toHaveBeenNthCalledWith(1, scriptName, { content });
  expect(backend.updateColumnScript).toHaveBeenNthCalledWith(2, scriptName, {
    content: "old script",
  });
});

test("rejects when the backend has no session view write capability", async () => {
  const backend = mockBackend({ replaceSessionView: undefined });
  await expect(addCustomColumn(backend, { sessionId: 7, target })).rejects.toThrow(
    "当前接口不支持自定义列",
  );
  expect(backend.listColumnScripts).not.toHaveBeenCalled();
});
