import type { Column } from "../api/generated/Column";

/** Identity of computed content, independent of layout and display labels. */
export function columnKey(column: Column): string {
  return column.kind === "script" ? `script:${column.script_name}` : column.kind;
}
