import type { SessionFilter } from "../api/generated/SessionFilter";

/** Encode only DSL escapes, preserving regex backslashes and literal newlines. */
export function dslString(value: string): string {
  return `'${value.replace(/\\/g, "\\\\").replace(/'/g, "\\'")}'`;
}

export function toDslFilter(filter: SessionFilter): SessionFilter {
  let input = "";
  if (filter.option?.kind === "script") {
    input = `#${filter.option.script_name}(${dslString(filter.input)})`;
  } else if (filter.option?.kind === "column" && filter.input.length > 0) {
    const { column, regex } = filter.option;
    const id = column.kind === "script" ? column.script_name : `@${column.kind}`;
    input = `${id}(${regex ? "reg" : ""}${dslString(filter.input)})`;
  }
  return { option: { kind: "dsl" }, input };
}
