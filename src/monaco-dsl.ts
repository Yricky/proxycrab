import type * as Monaco from "monaco-editor/editor/editor.api";

export function registerFilterDsl(monaco: typeof Monaco): void {
  monaco.languages.register({ id: "proxycrab-dsl" });
  monaco.languages.setMonarchTokensProvider("proxycrab-dsl", {
    unicode: true,
    tokenizer: {
      root: [
        [/\s+/, "white"],
        [/@[a-z_]+/, "type.identifier"],
        [/#[\p{L}\p{N}_./-]+/u, "type.identifier"],
        [/(reg|ext|timestamp)(?=['"])/, "keyword"],
        [/error\b/, "keyword"],
        [/"/, "string", "@doubleQuoted"],
        [/'/, "string", "@singleQuoted"],
        [/>=|<=|==|!=|[><]/, "operator"],
        [/[!&|]+/, "operator"],
        [/[()]/, "delimiter.parenthesis"],
        [/\d+(?![\p{L}\p{N}_./-]|\s*\()/u, "number"],
        [/[\p{L}\p{N}_./-]+/u, "identifier"],
      ],
      doubleQuoted: [
        [/\\["\\]/, "string.escape"],
        [/"/, "string", "@pop"],
        [/[^"\\]+/, "string"],
        [/\\./, "string"],
        [/\\$/, "string"],
      ],
      singleQuoted: [
        [/\\['\\]/, "string.escape"],
        [/'/, "string", "@pop"],
        [/[^'\\]+/, "string"],
        [/\\./, "string"],
        [/\\$/, "string"],
      ],
    },
  });
}
