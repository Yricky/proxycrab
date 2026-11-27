import type * as Monaco from "monaco-editor/editor/editor.api";
// Monaco's public action API has no submenu field. Keep internal menu APIs here.
// @ts-expect-error Monaco does not publish declarations for its internal menu registry.
import { MenuId, MenuRegistry } from "monaco-editor/platform/actions/common/actions";
// @ts-expect-error Monaco does not publish declarations for internal context expressions.
import { ContextKeyExpr } from "monaco-editor/platform/contextkey/common/contextkey";
import { t } from "./i18n";

/** Global actions cover ordinary editors and both sides of a diff editor. */
export function registerCodecMenu(monaco: typeof Monaco): void {
  const submenu = new MenuId("proxycrab.codec");
  MenuRegistry.appendMenuItem(MenuId.EditorContext, {
    title: t("编解码"),
    submenu,
    group: "9_cutcopypaste",
    order: 10,
  });

  for (const action of ["encode", "decode"] as const) {
    const id = `proxycrab.base64.${action}`;
    const label = action === "encode" ? t("编码base64") : t("尝试base64解码");
    monaco.editor.addEditorAction({
      id,
      label,
      precondition: "editorHasSelection",
      async run(editor) {
        const model = editor.getModel();
        const selections = (editor.getSelections() ?? [])
          .filter((selection) => !selection.isEmpty())
          .sort(monaco.Range.compareRangesUsingStarts);
        if (!model || !selections.length) return;
        const text = selections.map((selection) => model.getValueInRange(selection)).join("\n");
        const { openBase64 } = await import("./windows/launcher");
        openBase64({ text, action });
      },
    });
    MenuRegistry.appendMenuItem(submenu, {
      command: { id, title: label, precondition: ContextKeyExpr.has("editorHasSelection") },
      group: "codec",
      order: action === "encode" ? 1 : 2,
    });
  }
}
