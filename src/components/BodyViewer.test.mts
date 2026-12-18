import { reactive } from "vue";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { compileHostComponent, flushHost, mountHost } from "../utils/component-host.mts";

const { backend, editorState } = vi.hoisted(() => ({
  backend: { fetchBody: vi.fn() },
  editorState: {
    editor: null as any,
  },
}));
vi.mock("../api", () => ({ useBackend: () => backend }));
vi.mock("../stores/app", () => ({ appStore: { toast: vi.fn() } }));
vi.mock("./MonacoEditor.vue", async () => {
  const { h, onMounted } = await import("vue");
  return {
    default: {
      props: { modelValue: String, language: String, readonly: Boolean },
      emits: ["ready"],
      setup(props: any, { emit }: any) {
        onMounted(() => emit("ready", editorState.editor));
        return () => h("monaco", { value: props.modelValue, language: props.language });
      },
    },
  };
});
import BodyViewer from "./BodyViewer.vue";
compileHostComponent(BodyViewer, new URL("./BodyViewer.vue", import.meta.url));

let mounted: Awaited<ReturnType<typeof mountHost>> | undefined;
const jsonText = JSON.stringify({ data: { items: [{ id: 7 }] } }, null, 2);
let currentOffset = 0;
let actions: any[];
let fakeEditor: any;

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) await flushHost();
}

beforeEach(() => {
  vi.clearAllMocks();
  actions = [];
  currentOffset = 0;
  editorState.editor = null;
  fakeEditor = {
    getModel: () => ({
      getValue: () => jsonText,
      getValueLength: () => jsonText.length,
      getOffsetAt: () => currentOffset,
    }),
    getPosition: () => ({ lineNumber: 1, column: 1 }),
    addAction: vi.fn((action: any) => {
      actions.push(action);
      return { dispose: vi.fn() };
    }),
  };
  editorState.editor = fakeEditor;
  backend.fetchBody.mockResolvedValue({
    bytes: new TextEncoder().encode(jsonText),
    decodedSize: jsonText.length,
    contentType: "application/json",
  });
});
afterEach(() => {
  mounted?.app.unmount();
  mounted = undefined;
  vi.unstubAllGlobals();
});

async function mountBody(props: Record<string, unknown>) {
  const base = {
    label: "响应体",
    body: { type: "text", content: jsonText, size: jsonText.length },
    headers: [{ name: "content-type", value: "application/json" }],
    side: "response",
    target: { kind: "log", id: 9, sessionId: 3 },
  };
  mounted = await mountHost(BodyViewer, { ...base, ...props });
  await settle();
  return mounted;
}

test("registers the add-column Monaco action for valid JSON when the capability is provided", async () => {
  const addCustomColumn = vi.fn(async () => undefined);
  await mountBody({ addCustomColumn });
  expect(actions).toHaveLength(1);
  expect(actions[0]).toMatchObject({
    id: "proxycrab.addCustomColumn",
    label: "添加为自定义列",
    contextMenuGroupId: "9_cutcopypaste",
  });
  currentOffset = jsonText.indexOf('"id"') + 2;
  actions[0].run(fakeEditor);
  await flushHost();
  expect(addCustomColumn).toHaveBeenCalledWith({
    kind: "json",
    side: "response",
    segments: [{ key: "data" }, { key: "items" }, { index: 0 }, { key: "id" }],
  });
});

test("does not register the action without a callback or for non-JSON/invalid content", async () => {
  await mountBody({});
  expect(actions).toHaveLength(0);

  mounted?.app.unmount();
  mounted = undefined;
  backend.fetchBody.mockResolvedValue({
    bytes: new TextEncoder().encode("plain text"),
    decodedSize: 10,
    contentType: "text/plain",
  });
  await mountBody({ addCustomColumn: vi.fn() });
  expect(actions).toHaveLength(0);

  mounted?.app.unmount();
  mounted = undefined;
  const invalid = "{not json";
  backend.fetchBody.mockResolvedValue({
    bytes: new TextEncoder().encode(invalid),
    decodedSize: invalid.length,
    contentType: "application/json",
  });
  await mountBody({
    addCustomColumn: vi.fn(),
    body: { type: "text", content: invalid, size: invalid.length },
  });
  expect(actions).toHaveLength(0);
});

test("disposes the action when the capability is removed or the viewer unmounts", async () => {
  const props = reactive<Record<string, unknown>>({});
  const base = {
    label: "响应体",
    body: { type: "text", content: jsonText, size: jsonText.length },
    headers: [{ name: "content-type", value: "application/json" }],
    side: "response",
    target: { kind: "log", id: 9, sessionId: 3 },
  };
  Object.assign(props, { ...base, addCustomColumn: vi.fn() });
  mounted = await mountHost(BodyViewer, props);
  await settle();
  expect(actions).toHaveLength(1);
  const disposable = fakeEditor.addAction.mock.results[0]!.value;
  props.addCustomColumn = undefined;
  await settle();
  expect(disposable.dispose).toHaveBeenCalled();

  actions = [];
  props.addCustomColumn = vi.fn();
  await settle();
  expect(actions).toHaveLength(1);
  const second = fakeEditor.addAction.mock.results[1]!.value;
  mounted.app.unmount();
  mounted = undefined;
  expect(second.dispose).toHaveBeenCalled();
});
