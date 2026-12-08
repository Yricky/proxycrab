export const builtinDetailKinds = [
  "request-meta",
  "request-body",
  "response-headers",
  "response-body",
  "interceptors",
] as const;
export type BuiltinDetailKind = (typeof builtinDetailKinds)[number];

// Match the language registrations in monaco.ts; configuring a view must not load Monaco.
export const detailLanguages = [
  "plaintext",
  "json",
  "lua",
  "javascript",
  "typescript",
  "python",
  "html",
  "xml",
  "css",
  "yaml",
  "markdown",
  "shell",
  "jwt",
  "proxycrab-dsl",
] as const;

type ColumnBase = { id: string; weight: number };
export interface DetailGroup {
  id: string;
  name: string;
  scripts: string[];
}
export type CustomDetailColumn = ColumnBase &
  (
    | { kind: "script"; scriptName: string; language: string }
    | { kind: "groups"; groups: DetailGroup[] }
  );
export type DetailColumn = (ColumnBase & { kind: BuiltinDetailKind }) | CustomDetailColumn;
export interface DetailTab {
  id: string;
  name: string;
  columns: DetailColumn[];
}

let nextId = 0;
export function detailLayoutId(): string {
  return `detail-${Date.now()}-${++nextId}`;
}

export function defaultDetailTabs(): DetailTab[] {
  return [
    {
      id: "request",
      name: "请求",
      columns: [
        { id: "request-meta", kind: "request-meta", weight: 3 },
        { id: "request-body", kind: "request-body", weight: 2 },
      ],
    },
    {
      id: "response",
      name: "响应",
      columns: [
        { id: "response-headers", kind: "response-headers", weight: 3 },
        { id: "response-body", kind: "response-body", weight: 2 },
      ],
    },
    {
      id: "modifications",
      name: "拦截器",
      columns: [{ id: "interceptors", kind: "interceptors", weight: 1 }],
    },
  ];
}

export function copyDetailTabs(tabs: DetailTab[]): DetailTab[] {
  return JSON.parse(JSON.stringify(tabs));
}

/** Validate and copy only configuration fields; bodies/script source never enter storage. */
export function parseDetailTabs(value: unknown): DetailTab[] | null {
  const ids = new Set<string>();
  const object = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object";
  const text = (v: unknown): v is string => typeof v === "string" && v.trim().length > 0;
  const id = (v: unknown): v is string => {
    if (!text(v) || ids.has(v)) return false;
    ids.add(v);
    return true;
  };
  if (!Array.isArray(value)) return null;
  const tabs: DetailTab[] = [];
  for (const tab of value) {
    if (!object(tab) || !id(tab.id) || !text(tab.name) || !Array.isArray(tab.columns)) return null;
    const columns: DetailColumn[] = [];
    for (const column of tab.columns) {
      if (
        !object(column) ||
        !id(column.id) ||
        typeof column.weight !== "number" ||
        !Number.isFinite(column.weight) ||
        column.weight <= 0
      )
        return null;
      const base = { id: column.id, weight: column.weight };
      if (builtinDetailKinds.includes(column.kind as BuiltinDetailKind)) {
        columns.push({ ...base, kind: column.kind as BuiltinDetailKind });
      } else if (column.kind === "script") {
        if (
          !text(column.scriptName) ||
          !detailLanguages.includes(column.language as (typeof detailLanguages)[number])
        )
          return null;
        columns.push({
          ...base,
          kind: "script",
          scriptName: column.scriptName,
          language: column.language as string,
        });
      } else if (column.kind === "groups") {
        if (!Array.isArray(column.groups) || column.groups.length === 0) return null;
        const groups: DetailGroup[] = [];
        for (const group of column.groups) {
          if (
            !object(group) ||
            !id(group.id) ||
            !text(group.name) ||
            !Array.isArray(group.scripts) ||
            group.scripts.length === 0 ||
            !group.scripts.every(text)
          )
            return null;
          groups.push({ id: group.id, name: group.name, scripts: [...group.scripts] });
        }
        columns.push({ ...base, kind: "groups", groups });
      } else return null;
    }
    tabs.push({ id: tab.id, name: tab.name, columns });
  }
  return tabs;
}

/** Sorting stabilizes the query identity when only presentation/order/duplicates change. */
export function detailScriptNames(column: CustomDetailColumn): string[] {
  return [
    ...new Set(
      column.kind === "script"
        ? [column.scriptName]
        : column.groups.flatMap((group) => group.scripts),
    ),
  ]
    .filter(Boolean)
    .sort();
}

/** 把 from 位置的项移到 to 位置（拖拽排序用）。 */
export function reorder<T>(items: T[], from: number, to: number): void {
  if (from === to || to < 0 || to >= items.length) return;
  items.splice(to, 0, ...items.splice(from, 1));
}

export function resizeDetailPair(
  left: number,
  right: number,
  deltaPx: number,
  pairWidth: number,
): [number, number] {
  const total = left + right;
  const minimum = Math.min(120 / pairWidth, 0.5);
  const ratio = Math.max(minimum, Math.min(1 - minimum, left / total + deltaPx / pairWidth));
  const nextLeft = total * ratio;
  return [nextLeft, total - nextLeft];
}

export function formatDetailValue(value: string): string {
  try {
    return JSON.stringify(JSON.parse(value), null, 2);
  } catch {
    return value;
  }
}
