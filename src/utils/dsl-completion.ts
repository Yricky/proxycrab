import type { DslReference } from "../api/generated/DslReference";
import type { Script } from "../api/types";

type Context = {
  kind: "column" | "filter" | "keyword";
  start: number;
  end: number;
  keywords?: string[];
};

/** Only lexical cursor context is needed; parameter strings are opaque to completion. */
export function dslCompletionContext(
  source: string,
  offset: number,
  references: DslReference[] = [],
): Context | null {
  const reference = references.find((ref) => ref.start <= offset && offset <= ref.end);
  if (reference) return { kind: reference.kind, start: reference.start, end: reference.end };
  const before = source.slice(0, offset);
  const word = before.match(/[@#]?[\p{L}\p{N}_./-]*$/u)?.[0] ?? "";
  const start = offset - word.length;
  const end = offset + (source.slice(offset).match(/^[\p{L}\p{N}_./-]*/u)?.[0].length ?? 0);
  const stack: Array<"top" | "column" | "filter" | "numeric"> = ["top"];
  let quote = "";
  for (let i = 0; i < start; i++) {
    const c = source[i];
    if (quote) {
      if (c === "\\" && (source[i + 1] === quote || source[i + 1] === "\\")) i++;
      else if (c === quote) quote = "";
    } else if (c === "'" || c === '"') quote = c;
    else if (c === "(") {
      const name = source.slice(0, i).match(/([@#]?[\p{L}\p{N}_./-]+)\s*$/u)?.[1];
      const current = stack[stack.length - 1]!;
      stack.push(
        current === "top" && name
          ? ["@id", "@created_at", "@updated_at"].includes(name)
            ? "numeric"
            : name.startsWith("#")
              ? "filter"
              : "column"
          : current,
      );
    } else if (c === ")" && stack.length > 1) stack.pop();
  }
  if (quote || stack[stack.length - 1] === "filter" || stack[stack.length - 1] === "numeric")
    return null;
  if (stack[stack.length - 1] === "column") {
    if (word.startsWith("@") || word.startsWith("#")) return null;
    if (!word && !/[(&|!]\s*$/.test(before)) return null;
    return { kind: "keyword", start, end };
  }
  const comparison = source
    .slice(0, start)
    .match(/@(id|created_at|updated_at)\s*(?:>=|<=|==|!=|>|<)\s*$/);
  if (comparison) {
    if (comparison[1] === "id" || /^[0-9@#]/.test(word)) return null;
    return { kind: "keyword", keywords: ["timestamp"], start, end };
  }
  if (word.startsWith("@")) return null;
  if (!word && before.trim() && !/[(&|!]\s*$/.test(before)) return null;
  return {
    kind: word.startsWith("#") ? "filter" : "column",
    start: start + (word.startsWith("#") ? 1 : 0),
    end,
  };
}

export function dslCompletions(
  source: string,
  offset: number,
  columns: Script[],
  filters: Script[],
  references: DslReference[] = [],
) {
  const context = dslCompletionContext(source, offset, references);
  if (!context) return [];
  const candidates =
    context.kind === "keyword"
      ? (context.keywords ?? ["ext", "reg", "error"]).map((name) => ({
          name,
          display_name: undefined,
        }))
      : context.kind === "filter"
        ? filters
        : columns;
  return candidates.map((script) => ({
    ...context,
    label: script.name,
    description: script.display_name ?? undefined,
    insertText: script.name,
  }));
}
