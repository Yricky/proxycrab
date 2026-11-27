<script setup lang="ts">
import { ref, shallowRef } from "vue";
import { t } from "../i18n";
import { Io5ArrowDown, Io5ArrowUp, Io5Trash } from "vue-icons-plus/io5";
import HexViewer from "../components/HexViewer.vue";
import MonacoEditor from "../components/MonacoEditor.vue";
import { useHexViewerMenu } from "../utils/hex-viewer-menu";
import { decodeBase64, encodeBase64, type Base64Mode, type Base64Prefill } from "../utils/base64";

const props = defineProps<{ prefill?: Base64Prefill }>();
const mode = ref<Base64Mode>("standard");
const raw = ref("");
const binary = shallowRef<Uint8Array | null>(null);
const encoded = ref("");
const decodeError = ref("");
const { selection, rightPane, contextMenu, copied } = useHexViewerMenu();

function encode(): void {
  decodeError.value = "";
  encoded.value = encodeBase64(binary.value ?? new TextEncoder().encode(raw.value), mode.value);
}

function decode(): void {
  decodeError.value = "";
  try {
    const result = decodeBase64(encoded.value);
    let text: string;
    try {
      // Preserve a leading BOM so encoding the result retains the original bytes.
      text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(result.bytes);
    } catch {
      raw.value = "";
      binary.value = result.bytes;
      mode.value = result.mode;
      return;
    }
    raw.value = text;
    binary.value = null;
    mode.value = result.mode;
  } catch {
    decodeError.value = t("解码失败：输入不是合法的 Base64 内容");
  }
}

function clearBinary(): void {
  binary.value = null;
  raw.value = "";
}

function clearAll(): void {
  clearBinary();
  encoded.value = "";
  decodeError.value = "";
}

if (props.prefill?.action === "encode") {
  raw.value = props.prefill.text;
  encode();
} else if (props.prefill?.action === "decode") {
  encoded.value = props.prefill.text;
  decode();
}
</script>

<template>
  <div class="b64-root">
    <div class="b64-field">
      <div class="b64-label text-secondary">
        {{ t("原始值") }}
        <button v-if="binary" class="b64-clear-binary" @click="clearBinary">
          {{ t("清空二进制内容") }}
        </button>
      </div>
      <HexViewer
        v-if="binary"
        ref="hexViewer"
        v-model:right-pane="rightPane"
        :bytes="binary"
        @selection-change="selection = $event"
        @contextmenu="contextMenu"
        @copied="copied"
      />
      <MonacoEditor v-else v-model="raw" language="plaintext" />
    </div>

    <div class="b64-buttons">
      <button class="btn primary" @click="encode">
        <Io5ArrowDown :size="14" /> {{ t("编码") }}
      </button>
      <button class="btn" @click="decode"><Io5ArrowUp :size="14" /> {{ t("解码") }}</button>
      <button class="btn" @click="clearAll"><Io5Trash :size="14" /> {{ t("清空") }}</button>
      <span class="b64-spacer" />
      <span class="text-secondary">{{ t("编码模式") }}</span>
      <select v-model="mode" class="select">
        <option value="standard">Standard</option>
        <option value="urlsafe">URL-safe</option>
      </select>
    </div>

    <div class="b64-field">
      <div class="b64-label text-secondary">{{ t("编码值") }}</div>
      <MonacoEditor v-model="encoded" language="plaintext" />
      <div v-if="decodeError" class="b64-error text-danger">{{ decodeError }}</div>
    </div>
  </div>
</template>

<style scoped>
.b64-root {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: var(--space-3);
  gap: var(--space-2);
}

.b64-field {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}

.b64-label {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: 12px;
  flex: none;
}

.b64-clear-binary {
  padding: 1px 7px;
  border: 1px solid var(--border);
  border-radius: 999px;
  background: var(--bg-app);
  color: var(--text-secondary);
  font-size: 11px;
  cursor: pointer;
}

.b64-clear-binary:hover {
  color: var(--text);
  background: var(--bg-hover);
}

.b64-buttons {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: none;
}

.b64-spacer {
  flex: 1;
}

.b64-error {
  font-size: 12px;
  flex: none;
}
</style>
