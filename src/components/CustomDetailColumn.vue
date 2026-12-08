<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useBackend } from "../api";
import type { NamedScript } from "../utils/script-label";
import { scriptLabelFor } from "../utils/script-label";
import { resourceKinds, useBackendChanges } from "../utils/api-changes";
import {
  detailScriptNames,
  formatDetailValue,
  type CustomDetailColumn,
} from "../utils/detail-layout";
import { t } from "../i18n";
import MonacoEditor from "./MonacoEditor.vue";

const props = defineProps<{
  column: CustomDetailColumn;
  sessionId: number;
  logId: number;
  updatedAt: number;
}>();
const backend = useBackend();
const names = computed(() => detailScriptNames(props.column));
const scripts = ref<NamedScript[]>([]);
const values = ref(new Map<string, string>());
const errors = ref(new Map<string, string>());
const loading = ref(false);
const error = ref<string | null>(null);
const available =
  typeof backend.getLogViews === "function" && typeof backend.listColumnScripts === "function";
let generation = 0;
let metadataGeneration = 0;

async function loadScripts(): Promise<void> {
  if (!available) return;
  const version = ++metadataGeneration;
  try {
    const next = await backend.listColumnScripts();
    if (version === metadataGeneration)
      scripts.value = next.map(({ name, display_name }) => ({ name, display_name }));
  } catch {
    // Stable script names remain usable if metadata cannot be read; cell reads report errors.
  }
}
async function load(): Promise<void> {
  const version = ++generation;
  const requested = [...names.value];
  values.value = new Map();
  errors.value = new Map();
  error.value = null;
  if (!available || requested.length === 0) return;
  loading.value = true;
  try {
    const payload = await backend.getLogViews({
      session_id: props.sessionId,
      logs: [{ id: props.logId }],
      view: {
        columns: requested.map((script_name) => ({ kind: "script", script_name, width: 100 })),
      },
    });
    if (version !== generation) return;
    const row = payload.rows.find((row) => row.id === props.logId);
    if (!row) {
      error.value =
        payload.exceptions.find((exception) => exception.id === props.logId)?.message ??
        t("Log {id} 不存在", { id: props.logId });
      return;
    }
    values.value = new Map(requested.map((name, index) => [name, row.cells[index] ?? ""]));
    errors.value = new Map(
      payload.exceptions
        .filter(
          (exception) =>
            exception.id === props.logId &&
            exception.column_index !== undefined &&
            exception.column_index !== null,
        )
        .map((exception) => [requested[exception.column_index!], exception.message]),
    );
  } catch (cause) {
    if (version === generation)
      error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    if (version === generation) loading.value = false;
  }
}
const queryIdentity = computed(() =>
  JSON.stringify([props.sessionId, props.logId, props.updatedAt, names.value]),
);
watch(queryIdentity, () => void load(), { immediate: true });
useBackendChanges(backend, (change) => {
  const resources = resourceKinds(change);
  if (resources.includes("all") || resources.includes("column_scripts")) {
    void loadScripts();
    if (
      resources.includes("all") ||
      change.resources.some(
        (resource) =>
          resource.kind === "column_scripts" &&
          resource.names.some((name) => names.value.includes(name)),
      )
    )
      void load();
  }
});
function onRedactionChanged(): void {
  scripts.value = [];
  void loadScripts();
  void load();
}
onMounted(() => {
  void loadScripts();
  window.addEventListener("proxycrab-redaction-changed", onRedactionChanged);
});
onBeforeUnmount(() => {
  ++generation;
  ++metadataGeneration;
  window.removeEventListener("proxycrab-redaction-changed", onRedactionChanged);
});
</script>

<template>
  <div class="custom-detail" :class="{ 'grouped-detail': column.kind === 'groups' }">
    <template v-if="column.kind === 'script'">
      <div class="card custom-card">
        <div class="card-title">
          {{ scriptLabelFor(scripts, column.scriptName)
          }}<span class="card-title-extra">{{ column.language }}</span>
        </div>
        <div v-if="!available" class="custom-state">{{ t("当前接口不支持自定义列") }}</div>
        <div v-else-if="loading" class="custom-state">{{ t("加载中…") }}</div>
        <div v-else-if="error || errors.get(column.scriptName)" class="custom-state text-danger">
          {{ error || errors.get(column.scriptName)
          }}<button class="btn" @click="load">{{ t("重试") }}</button>
        </div>
        <MonacoEditor
          v-else
          :model-value="formatDetailValue(values.get(column.scriptName) ?? '')"
          :language="column.language"
          readonly
        />
      </div>
    </template>
    <template v-else>
      <div v-if="error" class="card custom-state text-danger">
        {{ error }}<button class="btn" @click="load">{{ t("重试") }}</button>
      </div>
      <section v-for="group in column.groups" v-else :key="group.id" class="card">
        <div class="card-title">
          {{ group.name }}<span class="count-badge">{{ group.scripts.length }}</span>
        </div>
        <table class="kv-table">
          <tbody>
            <tr v-for="(name, index) in group.scripts" :key="index">
              <td class="mono kv-name" :title="name">{{ scriptLabelFor(scripts, name) }}</td>
              <td class="mono kv-value" :class="{ 'text-danger': errors.get(name) }">
                {{
                  !available
                    ? t("当前接口不支持自定义列")
                    : loading
                      ? t("加载中…")
                      : errors.get(name) || values.get(name) || t("（空值）")
                }}
              </td>
            </tr>
          </tbody>
        </table>
      </section>
    </template>
  </div>
</template>

<style scoped>
.custom-detail {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.custom-card {
  flex: 1;
  display: flex;
  flex-direction: column;
}
.grouped-detail {
  overflow-y: auto;
  gap: 10px;
}
.grouped-detail > .card {
  flex: none;
}
.custom-state {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-2);
  padding: var(--space-3);
  font-size: 11px;
  color: var(--text-faint);
  overflow-wrap: anywhere;
}
</style>
