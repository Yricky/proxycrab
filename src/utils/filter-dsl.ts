import type { SessionFilter } from "../api/generated/SessionFilter";

/** Encode only DSL escapes, preserving regex backslashes and literal newlines. */
export function dslString(value: string): string {
  return `'${value.replace(/\\/g, "\\\\").replace(/'/g, "\\'")}'`;
}

/** Append a generated atom to a valid query, grouping only a top-level OR before AND. */
export function appendDslCondition(
  current: string,
  condition: string,
  operator?: "&" | "|",
): string {
  if (!operator || !current.trim()) return condition;
  if (operator === "&") {
    let depth = 0;
    let quote = "";
    for (let i = 0; i < current.length; i++) {
      const c = current[i];
      if (quote) {
        if (c === "\\" && (current[i + 1] === quote || current[i + 1] === "\\")) i++;
        else if (c === quote) quote = "";
      } else if (c === "'" || c === '"') quote = c;
      else if (c === "(") depth++;
      else if (c === ")") depth--;
      else if (c === "|" && depth === 0) return `(${current}) & ${condition}`;
    }
  }
  return `${current} ${operator} ${condition}`;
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
