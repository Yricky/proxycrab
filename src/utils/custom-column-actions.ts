import type { Backend } from "../api/backend";
import { BackendError } from "../api/backend-error";
import type { Column } from "../api/generated/Column";
import { t } from "../i18n";
import {
  generatedColumnScript,
  generatedColumnScriptName,
  type CustomColumnTarget,
} from "./custom-column";

export interface ColumnScriptConflict {
  scriptName: string;
  existing: string;
  replacement: string;
}

export interface AddCustomColumnInput {
  sessionId: number;
  target: CustomColumnTarget;
  confirmOverwrite?: (conflict: ColumnScriptConflict) => boolean | Promise<boolean>;
}

export type AddCustomColumnResult =
  | { status: "cancelled"; scriptName: string }
  | {
      status: "created" | "reused" | "overwritten" | "exists";
      scriptName: string;
      column: Column;
    };

const SCRIPT_COLUMN_WIDTH = 100;

async function rollbackScript(
  backend: Backend,
  scriptName: string,
  status: "created" | "reused" | "overwritten",
  originalContent?: string,
): Promise<void> {
  try {
    if (status === "created") {
      await backend.deleteColumnScript(scriptName);
    } else if (status === "overwritten" && originalContent !== undefined) {
      await backend.updateColumnScript(scriptName, { content: originalContent });
    }
  } catch {
    // Best-effort cleanup; preserve the original failure.
  }
}

export async function addCustomColumn(
  backend: Backend,
  input: AddCustomColumnInput,
): Promise<AddCustomColumnResult> {
  const replaceView = backend.replaceSessionView;
  if (
    typeof replaceView !== "function" ||
    typeof backend.createColumnScript !== "function" ||
    typeof backend.listColumnScripts !== "function" ||
    typeof backend.getSessionView !== "function"
  ) {
    throw new Error(t("当前接口不支持自定义列"));
  }

  // Always resolve/check the generated column script first.
  const scripts = await backend.listColumnScripts();
  const scriptName = generatedColumnScriptName(input.target);
  const content = generatedColumnScript(input.target);
  let existing = scripts.find((script) => script.name === scriptName);
  let status: "created" | "reused" | "overwritten" | undefined;
  let originalContent = existing?.content;

  if (!existing) {
    try {
      await backend.createColumnScript({ name: scriptName, content });
      status = "created";
    } catch (error) {
      if (!(error instanceof BackendError) || error.code !== "conflict") throw error;
      // Another window may have created the same deterministic script concurrently.
      existing = (await backend.listColumnScripts()).find((script) => script.name === scriptName);
      if (!existing) throw error;
      originalContent = existing.content;
    }
  }

  if (!status && existing) {
    if (existing.content === content) {
      status = "reused";
    } else {
      const accepted = input.confirmOverwrite
        ? await input.confirmOverwrite({
            scriptName,
            existing: existing.content,
            replacement: content,
          })
        : false;
      if (!accepted) return { status: "cancelled", scriptName };
      await backend.updateColumnScript(scriptName, { content });
      status = "overwritten";
    }
  }

  // Then check the current Session view and append only if the column is absent.
  let view;
  try {
    view = await backend.getSessionView(input.sessionId);
  } catch (error) {
    await rollbackScript(backend, scriptName, status!, originalContent);
    throw error;
  }
  const existingColumn = view.columns.find(
    (column) => column.kind === "script" && column.script_name === scriptName,
  );
  if (existingColumn) return { status: "exists", scriptName, column: existingColumn };

  const column: Column = { kind: "script", script_name: scriptName, width: SCRIPT_COLUMN_WIDTH };
  try {
    await replaceView.call(backend, input.sessionId, { columns: [...view.columns, column] });
  } catch (error) {
    await rollbackScript(backend, scriptName, status!, originalContent);
    throw error;
  }
  return { status: status!, scriptName, column };
}
