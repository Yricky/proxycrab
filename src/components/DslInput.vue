<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import MonacoEditor from "./MonacoEditor.vue";
import { t } from "../i18n";
import type * as Monaco from "monaco-editor/editor/editor.api";
import type { DslValidation } from "../api/generated/DslValidation";
import type { Script } from "../api/types";
import { dslCompletions } from "../utils/dsl-completion";

const props = withDefaults(
  defineProps<{
    modelValue: string;
    singleLine: boolean;
    disabled: boolean;
    columnScripts?: Script[];
    filterScripts?: Script[];
    validation?: { input: string; result: DslValidation } | null;
  }>(),
  { columnScripts: () => [], filterScripts: () => [], validation: null },
);
const emit = defineEmits<{
  "update:modelValue": [value: string];
  apply: [];
  clear: [];
}>();
const editor = ref<InstanceType<typeof MonacoEditor> | null>(null);
let codeEditor: Monaco.editor.IStandaloneCodeEditor | null = null;
let monacoRef: typeof Monaco | null = null;
let completions: Monaco.IDisposable | undefined;
defineExpose({ focus: () => editor.value?.focus() });
const options = computed(() => ({
  ariaLabel: t("DSL 过滤条件"),
  lineNumbers: "off",
  folding: false,
  links: false,
  suggest: { showWords: false },
  fixedOverflowWidgets: true,
  renderLineHighlight: "none",
  lineDecorationsWidth: 0,
  lineNumbersMinChars: 0,
  overviewRulerLanes: 0,
  hideCursorInOverviewRuler: true,
  wordWrap: props.singleLine ? "off" : "on",
  lineHeight: 22,
  padding: { top: 2, bottom: 2 },
  scrollbar: {
    vertical: props.singleLine ? "hidden" : "auto",
    horizontal: "auto",
    horizontalScrollbarSize: 3,
  },
}));

function syncMarkers(): void {
  const model = codeEditor?.getModel();
  if (!model || !monacoRef) return;
  const diagnostics =
    props.validation?.input === model.getValue() ? props.validation.result.diagnostics : [];
  monacoRef.editor.setModelMarkers(
    model,
    "proxycrab-dsl",
    diagnostics.map((diagnostic) => {
      const start = model.getPositionAt(diagnostic.start);
      const end = model.getPositionAt(diagnostic.end);
      return {
        message: diagnostic.message,
        severity: monacoRef!.MarkerSeverity.Error,
        startLineNumber: start.lineNumber,
        startColumn: start.column,
        endLineNumber: end.lineNumber,
        endColumn: end.column,
      };
    }),
  );
}

function onEditorReady(instance: Monaco.editor.IStandaloneCodeEditor, monaco: typeof Monaco): void {
  completions?.dispose();
  codeEditor = instance;
  monacoRef = monaco;
  completions = monaco.languages.registerCompletionItemProvider("proxycrab-dsl", {
    triggerCharacters: ["#", "/", "."],
    provideCompletionItems(model, position) {
      if (model !== instance.getModel() || props.disabled) return { suggestions: [] };
      const source = model.getValue();
      const references =
        props.validation?.input === source ? props.validation.result.references : [];
      const suggestions = dslCompletions(
        source,
        model.getOffsetAt(position),
        props.columnScripts,
        props.filterScripts,
        references,
      );
      return {
        suggestions: suggestions.map((item) => {
          const start = model.getPositionAt(item.start);
          const end = model.getPositionAt(item.end);
          return {
            label: { label: item.label, description: item.description },
            insertText: item.insertText,
            filterText: `${item.label} ${item.description ?? ""}`,
            kind:
              item.kind === "keyword"
                ? monaco.languages.CompletionItemKind.Keyword
                : item.kind === "filter"
                  ? monaco.languages.CompletionItemKind.Function
                  : monaco.languages.CompletionItemKind.Field,
            range: {
              startLineNumber: start.lineNumber,
              startColumn: start.column,
              endLineNumber: end.lineNumber,
              endColumn: end.column,
            },
          };
        }),
      };
    },
  });
  syncMarkers();
}

watch([() => props.modelValue, () => props.validation], syncMarkers, { deep: true });
onBeforeUnmount(() => {
  completions?.dispose();
  const model = codeEditor?.getModel();
  if (model && monacoRef) monacoRef.editor.setModelMarkers(model, "proxycrab-dsl", []);
});

watch(
  () => props.singleLine,
  (singleLine) => {
    if (singleLine) editor.value?.closeFind();
  },
);

function keydown(event: KeyboardEvent): void {
  if (event.isComposing) return;
  const key = event.key.toLowerCase();
  if (
    props.singleLine &&
    (key === "f3" ||
      ((event.ctrlKey || event.metaKey) && (key === "f" || key === "h")) ||
      (event.metaKey && (key === "e" || key === "g")))
  ) {
    event.preventDefault();
    event.stopPropagation();
    return;
  }
  if (props.disabled) return;
  if (
    ((event.key === "Enter" && !event.ctrlKey && !event.metaKey) || event.key === "Escape") &&
    codeEditor?.getDomNode()?.querySelector(".suggest-widget.visible")
  )
    return;
  if (
    event.key === "Enter" &&
    (event.ctrlKey || event.metaKey || (props.singleLine && !event.shiftKey))
  ) {
    event.preventDefault();
    event.stopPropagation();
    emit("apply");
  } else if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    emit("clear");
  }
}
</script>

<template>
  <div class="dsl-input" :class="{ multiline: !singleLine }" @keydown.capture="keydown">
    <MonacoEditor
      ref="editor"
      :model-value="modelValue"
      language="proxycrab-dsl"
      :readonly="disabled"
      :options="options"
      @ready="onEditorReady"
      @update:model-value="emit('update:modelValue', $event)"
    />
  </div>
</template>

<style scoped>
.dsl-input {
  display: flex;
  flex: 1;
  min-width: 0;
  height: 28px;
}
.dsl-input.multiline {
  height: 112px;
}
/* 过滤栏内联使用：编辑器背景与 --bg-panel 对齐，避免圆角区域出现色块断层 */
.dsl-input :deep(.monaco-editor),
.dsl-input :deep(.monaco-editor-background),
.dsl-input :deep(.margin) {
  background: transparent;
}
</style>
