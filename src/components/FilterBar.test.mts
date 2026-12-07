import { compile, createRenderer, h, nextTick, reactive, ssrContextKey } from "vue";
import { parse, compileScript } from "vue/compiler-sfc";
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { SessionFilter } from "../api/generated/SessionFilter";
import type { DslValidation } from "../api/generated/DslValidation";

const backend = vi.hoisted(() => ({
  applyFilter: vi.fn() as ReturnType<typeof vi.fn> | undefined,
  listColumnScripts: vi.fn(),
  listFilterScripts: vi.fn(),
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../stores/app", () => ({ reportError: vi.fn() }));
vi.mock("../stores/logs", () => ({
  emptySessionFilter: () => ({ option: null, input: "" }),
  cloneSessionFilter: (filter: SessionFilter) =>
    structuredClone(JSON.parse(JSON.stringify(filter))),
}));
vi.mock("../stores/column-groups", () => ({
  closeColumnGroups: vi.fn(),
  columnGroupsState: { activeKey: null },
  getColumnGroupCache: vi.fn(),
  invalidateScriptColumnGroups: vi.fn(),
  openColumnGroups: vi.fn(),
  setGroupDelimiter: vi.fn(),
  toggleGroupExpanded: vi.fn(),
}));
vi.mock("../utils/api-changes", () => ({ useBackendChanges: vi.fn(), resourceKinds: () => [] }));
const { closeFind } = vi.hoisted(() => ({ closeFind: vi.fn() }));
vi.mock("./MonacoEditor.vue", () => ({
  default: {
    name: "MonacoEditor",
    setup(_props: any, { expose }: any) {
      expose({ focus: vi.fn(), closeFind });
      return () => h("div");
    },
  },
}));
import FilterBar from "./FilterBar.vue";
import DslInput from "./DslInput.vue";

// Vitest imports Vue files as SSR modules. Compile their real templates for the host renderer.
for (const [component, filename] of [
  [FilterBar, "FilterBar.vue"],
  [DslInput, "DslInput.vue"],
] as const) {
  const { descriptor } = parse(readFileSync(new URL(filename, import.meta.url), "utf8"));
  const script = compileScript(descriptor, { id: filename });
  (component as any).render = compile(descriptor.template!.content, {
    bindingMetadata: script.bindings,
    prefixIdentifiers: true,
  });
}

// A tiny host renderer exercises mounted watchers without a browser or Monaco workers.
type Node = {
  children: Node[];
  props: Record<string, any>;
  parent?: Node;
  text?: string;
  tagName?: string;
  addEventListener: () => void;
  focus: () => void;
};
const node = (tag?: string): Node => ({
  children: [],
  props: {},
  tagName: tag?.toUpperCase(),
  addEventListener: () => {},
  focus: () => {},
});
const renderer = createRenderer<Node, Node>({
  createElement: node,
  createText: (text) => ({ ...node(), text }),
  createComment: node,
  setText: (n, text) => {
    n.text = text;
  },
  setElementText: (n, text) => {
    n.text = text;
  },
  parentNode: (n) => n.parent ?? null,
  nextSibling: (n) => {
    const siblings = n.parent?.children ?? [];
    return siblings[siblings.indexOf(n) + 1] ?? null;
  },
  patchProp: (n, key, _old, value) => {
    n.props[key] = value;
  },
  insert: (n, parent, anchor) => {
    if (n.parent) n.parent.children.splice(n.parent.children.indexOf(n), 1);
    n.parent = parent;
    const index = anchor ? parent.children.indexOf(anchor) : -1;
    parent.children.splice(index < 0 ? parent.children.length : index, 0, n);
  },
  remove: (n) => {
    if (n.parent) n.parent.children.splice(n.parent.children.indexOf(n), 1);
  },
});
let app: ReturnType<typeof renderer.createApp>;
let view: any;
let input: any;
let props: {
  filter: SessionFilter;
  sessionId: number;
  syncing: boolean;
  applyFilter: ReturnType<typeof vi.fn>;
};

async function flush() {
  await nextTick();
  await Promise.resolve();
  await nextTick();
}
async function settleValidation() {
  await flush();
  await vi.advanceTimersByTimeAsync(500);
  await flush();
}
async function mount(filter: SessionFilter) {
  props = reactive({ filter, sessionId: 3, syncing: true,
    applyFilter: vi.fn(async (filter: SessionFilter, dryrun = false) => backend.applyFilter!(3, { filter, dryrun })),
  });
  app = renderer.createApp({ render: () => h(FilterBar, props) });
  app.provide(ssrContextKey, {});
  app.mixin({
    created() {
      if (this.$options.__name === "FilterBar") view = this.$.setupState;
      if (this.$options.__name === "DslInput") input = this.$.setupState;
    },
  });
  const root = node();
  app.mount(root);
  await settleValidation();
  props.applyFilter.mockClear();
  return root;
}

beforeEach(() => {
  closeFind.mockClear();
  vi.useFakeTimers();
  backend.applyFilter = vi.fn().mockResolvedValue({ diagnostics: [], references: [], view: null });
  backend.listColumnScripts.mockResolvedValue([]);
  backend.listFilterScripts.mockResolvedValue([]);
  vi.stubGlobal("document", new EventTarget());
  vi.stubGlobal("window", new EventTarget());
  view = undefined;
  input = undefined;
});
afterEach(() => {
  app?.unmount();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const column = (text: string): SessionFilter => ({
  option: { kind: "column", column: { kind: "uri" }, regex: false },
  input: text,
});

test("mode switching converts a column then restores both drafts without applying", async () => {
  await mount(column("saved"));
  view.draft.input = "unsaved";
  await view.toggleProfessional();
  expect(view.draft).toEqual({ option: { kind: "dsl" }, input: "@uri('unsaved')" });
  view.draft.input = "@uri('first')\n| @uri('second')";
  await view.toggleProfessional();
  expect(view.draft).toEqual(column("unsaved"));
  await view.toggleProfessional();
  expect(view.draft.input).toBe("@uri('first')\n| @uri('second')");
  expect(props.applyFilter).not.toHaveBeenCalled();
});

test("Lua argument drafts follow the same mode switching rules", async () => {
  await mount({ option: { kind: "script", script_name: "business/filter" }, input: "saved" });
  view.draft.input = "unsaved argument";
  await view.toggleProfessional();
  expect(view.draft).toEqual({
    option: { kind: "dsl" },
    input: "#business/filter('unsaved argument')",
  });
  view.draft.input = "@code(ext'504')";
  await view.toggleProfessional();
  expect(view.draft.input).toBe("unsaved argument");
  expect(view.draft.option).toEqual({ kind: "script", script_name: "business/filter" });
  expect(props.applyFilter).not.toHaveBeenCalled();
});

test("saved DSL opens professional mode and viewport switches preserve source", async () => {
  const source = "@uri('first')\n | @uri('second')";
  await mount({ option: { kind: "dsl" }, input: source });
  expect(view.professional).toBe(true);
  expect(view.singleLine).toBe(true);
  expect(input.options.wordWrap).toBe("off");
  view.singleLine = false;
  await flush();
  expect(input.options.wordWrap).toBe("on");
  view.singleLine = true;
  await flush();
  expect(view.draft.input).toBe(source);
});

test("DSL disables links in both views and find only in single-line view", async () => {
  await mount({ option: { kind: "dsl" }, input: "@uri('https://example.com')" });
  expect(input.options.links).toBe(false);
  const searchEvents = () =>
    [
      { key: "f", ctrlKey: true },
      { key: "F", metaKey: true },
      { key: "f", metaKey: true, altKey: true },
      { key: "h", ctrlKey: true },
      { key: "e", metaKey: true },
      { key: "g", metaKey: true },
      { key: "F3" },
      { key: "F3", shiftKey: true },
    ].map((event) => ({ ...event, preventDefault: vi.fn(), stopPropagation: vi.fn() }));
  for (const event of searchEvents()) {
    input.keydown(event);
    expect(event.preventDefault).toHaveBeenCalled();
    expect(event.stopPropagation).toHaveBeenCalled();
  }
  view.singleLine = false;
  await flush();
  expect(input.options.links).toBe(false);
  for (const event of searchEvents()) {
    input.keydown(event);
    expect(event.preventDefault).not.toHaveBeenCalled();
  }
  view.singleLine = true;
  await flush();
  expect(closeFind).toHaveBeenCalledTimes(1);
  expect(props.applyFilter).not.toHaveBeenCalled();
});

test("Enter immediately applies through the API while dryrun validation is pending", async () => {
  await mount({ option: { kind: "dsl" }, input: "@uri('old')" });
  backend.applyFilter!.mockClear();
  view.draft.input = "@uri('new')";
  await flush();
  expect(view.regexValidating).toBe(true);
  input.keydown({ key: "Enter", preventDefault: vi.fn(), stopPropagation: vi.fn() });
  await flush();
  expect(backend.applyFilter).toHaveBeenCalledExactlyOnceWith(3, {
    filter: { option: { kind: "dsl" }, input: "@uri('new')" }, dryrun: false,
  });
  await vi.advanceTimersByTimeAsync(500);
  expect(backend.applyFilter).toHaveBeenCalledTimes(1);
});

test("an old dryrun cannot overwrite application diagnostics; invalid drafts remain editable", async () => {
  await mount({ option: { kind: "dsl" }, input: "@uri('old')" });
  let finish!: (result: DslValidation) => void;
  backend.applyFilter!.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  view.draft.input = "@uri('draft')";
  await flush();
  await vi.advanceTimersByTimeAsync(500);
  backend.applyFilter!.mockResolvedValueOnce({ diagnostics: [{ message: "invalid regex", start: 5, end: 11 }], references: [], view: null });
  view.draft.input = "@uri(reg'[')";
  await flush();
  await view.apply();
  expect(view.regexError).toBe("invalid regex");
  expect(view.draft.input).toBe("@uri(reg'[')");
  expect(props.filter.input).toBe("@uri('old')");
  finish({ diagnostics: [], references: [] });
  await flush();
  expect(view.regexError).toBe("invalid regex");
  view.draft.input = "@uri('new')";
  await flush();
  await view.apply();
  expect(view.regexError).toBeNull();
  expect(props.applyFilter).toHaveBeenLastCalledWith({ option: { kind: "dsl" }, input: "@uri('new')" }, false);
});

test("single-line Enter applies; multiline Enter stays editable and Ctrl/Cmd+Enter applies", async () => {
  await mount({ option: { kind: "dsl" }, input: "@uri('old')" });
  view.draft.input = "@uri('new')";
  await settleValidation();
  props.applyFilter.mockClear();
  const event = (extra = {}) => ({
    key: "Enter",
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
    ...extra,
  });
  const enter = event();
  input.keydown(enter);
  await flush();
  expect(enter.preventDefault).toHaveBeenCalled();
  expect(props.applyFilter).toHaveBeenCalledTimes(1);
  props.applyFilter.mockClear();
  view.singleLine = false;
  await flush();
  input.keydown(event());
  expect(props.applyFilter).not.toHaveBeenCalled();
  input.keydown(event({ metaKey: true }));
  await flush();
  expect(props.applyFilter).toHaveBeenCalledTimes(1);
});

test("DSL validation debounces 500ms and cancels pending work on mode exit", async () => {
  await mount(column("old"));
  await view.toggleProfessional();
  await vi.advanceTimersByTimeAsync(499);
  expect(backend.applyFilter).not.toHaveBeenCalled();
  view.draft.input = "#latest()";
  await flush();
  await vi.advanceTimersByTimeAsync(499);
  expect(backend.applyFilter).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(backend.applyFilter).toHaveBeenCalledExactlyOnceWith(3, { filter: { option: { kind: "dsl" }, input: "#latest()" }, dryrun: true });
  view.draft.input = "#pending()";
  await flush();
  await view.toggleProfessional();
  await vi.advanceTimersByTimeAsync(500);
  expect(backend.applyFilter).toHaveBeenCalledTimes(1);
});

test("structured diagnostics become model markers, and completion is model-scoped", async () => {
  const source = "@uri('🙂')\n & #missing()";
  await mount({ option: { kind: "dsl" }, input: source });
  const model = {
    getValue: () => view.draft.input,
    getPositionAt: (offset: number) => {
      const lines = view.draft.input.slice(0, offset).split("\n");
      return { lineNumber: lines.length, column: lines.at(-1).length + 1 };
    },
    getOffsetAt: (position: { column: number }) => position.column - 1,
  };
  const dispose = vi.fn();
  const setModelMarkers = vi.fn();
  let provider: any;
  let suggestVisible = false;
  const monaco = {
    MarkerSeverity: { Error: 8 },
    editor: { setModelMarkers },
    languages: {
      CompletionItemKind: { Keyword: 1, Function: 2, Field: 3 },
      registerCompletionItemProvider: vi.fn((_language, value) => {
        provider = value;
        return { dispose };
      }),
    },
  };
  input.onEditorReady(
    {
      getModel: () => model,
      getDomNode: () => ({ querySelector: () => (suggestVisible ? {} : null) }),
    },
    monaco,
  );
  const start = source.indexOf("missing");
  view.dslValidation = {
    input: source,
    result: {
      diagnostics: [{ message: "unknown filter script", start, end: start + 7 }],
      references: [{ kind: "filter", id: "missing", start, end: start + 7 }],
    },
  };
  await flush();
  expect(setModelMarkers).toHaveBeenLastCalledWith(model, "proxycrab-dsl", [
    {
      message: "unknown filter script",
      severity: 8,
      startLineNumber: 2,
      startColumn: 5,
      endLineNumber: 2,
      endColumn: 12,
    },
  ]);
  view.filterScripts = [{ name: "business/filter", content: "", display_name: "过滤" }];
  view.draft.input = "#bus";
  await flush();
  expect(setModelMarkers).toHaveBeenLastCalledWith(model, "proxycrab-dsl", []);
  expect(provider.provideCompletionItems(model, { column: 5 }).suggestions[0].insertText).toBe(
    "business/filter",
  );
  expect(provider.provideCompletionItems({}, { column: 5 })).toEqual({ suggestions: [] });
  suggestVisible = true;
  const enter = { key: "Enter", preventDefault: vi.fn(), stopPropagation: vi.fn() };
  input.keydown(enter);
  expect(enter.preventDefault).not.toHaveBeenCalled();
  expect(props.applyFilter).not.toHaveBeenCalled();
  await view.toggleProfessional();
  expect(dispose).toHaveBeenCalled();
});

test("professional entry is unavailable without the validation API", async () => {
  backend.applyFilter = undefined;
  const root = await mount(column("abc"));
  await view.toggleProfessional();
  expect(view.draft).toEqual(column("abc"));
  const labels = (n: Node): unknown[] => [n.props["aria-label"], ...n.children.flatMap(labels)];
  expect(labels(root)).not.toContain("专业模式");
});

const classes = (n: Node): string[] =>
  typeof n.props.class === "string"
    ? [...n.props.class.split(" "), ...n.children.flatMap(classes)]
    : n.children.flatMap(classes);

test("professional mode shows the applied check and no clear button", async () => {
  const root = await mount({ option: { kind: "dsl" }, input: "@uri('x')" });
  expect(classes(root)).toContain("fb-ok");
  expect(classes(root)).not.toContain("fb-clear");
  view.draft.input = "@uri('y')";
  await flush();
  expect(classes(root)).not.toContain("fb-ok");
  expect(classes(root)).toContain("fb-enter-hint");
});

test("simple mode keeps the clear button and shows no check", async () => {
  const root = await mount(column("abc"));
  expect(classes(root)).toContain("fb-clear");
  expect(classes(root)).not.toContain("fb-ok");
});
