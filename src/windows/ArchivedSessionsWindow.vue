<script setup lang="ts">
import { computed, onMounted } from "vue";
import { Io5ArrowUndo, Io5Trash } from "vue-icons-plus/io5";
import type { SessionMetadata } from "../api/generated/SessionMetadata";
import { appStore } from "../stores/app";
import { confirmDialog } from "../stores/dialog";
import { sessionsStore } from "../stores/sessions";
import { i18n, t } from "../i18n";
import SessionListItem from "../components/SessionListItem.vue";

async function restore(session: SessionMetadata): Promise<void> {
  if (await sessionsStore.restore(session.id)) {
    appStore.toast(t("「{name}」已取消归档", { name: session.name }), "success");
  }
}

async function remove(session: SessionMetadata): Promise<void> {
  const ok = await confirmDialog({
    title: t("永久删除已归档会话"),
    message: t("确定永久删除「{name}」及其全部抓包记录吗？此操作不可恢复。", {
      name: session.name,
    }),
    confirmText: t("永久删除"),
    danger: true,
  });
  if (ok && (await sessionsStore.deleteArchived(session.id))) {
    appStore.toast(t("已归档会话已永久删除"), "success");
  }
}

interface MonthGroup {
  key: string;
  label: string;
  sessions: SessionMetadata[];
}

// 按 created_at 从新到旧排列，再按本地月份分组。
const monthGroups = computed<MonthGroup[]>(() => {
  const formatter = new Intl.DateTimeFormat(i18n.global.locale.value, {
    year: "numeric",
    month: "long",
  });
  const groups: MonthGroup[] = [];
  for (const session of [...sessionsStore.archivedSessions].sort(
    (a, b) => b.created_at - a.created_at,
  )) {
    const date = new Date(session.created_at);
    const key = `${date.getFullYear()}-${date.getMonth()}`;
    let group = groups[groups.length - 1];
    if (group?.key !== key) {
      group = { key, label: formatter.format(date), sessions: [] };
      groups.push(group);
    }
    group.sessions.push(session);
  }
  return groups;
});

onMounted(() => void sessionsStore.refresh());
</script>

<template>
  <div class="as-root">
    <div v-if="sessionsStore.archivedSessions.length === 0" class="empty-hint">
      {{ t("暂无已归档 Session") }}
    </div>
    <div v-else class="as-list">
      <section v-for="group in monthGroups" :key="group.key" class="as-group">
        <div class="as-group-header">{{ group.label }}</div>
        <SessionListItem v-for="session in group.sessions" :key="session.id" :session="session">
          <template #actions>
            <button class="btn icon" :title="t('取消归档')" @click="restore(session)">
              <Io5ArrowUndo :size="14" />
            </button>
            <button class="btn icon" :title="t('永久删除')" @click="remove(session)">
              <Io5Trash :size="14" />
            </button>
          </template>
        </SessionListItem>
      </section>
    </div>
  </div>
</template>

<style scoped>
.as-root {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.as-list {
  min-height: 0;
  overflow-y: auto;
  padding: 0 4px 4px;
}
.as-group-header {
  position: sticky;
  top: 0;
  z-index: 1;
  padding: 10px 4px 6px;
  font-size: 13px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--text-secondary);
  border-bottom: 1px solid var(--border);
  background: color-mix(in srgb, var(--bg-panel) 75%, var(--bg-app));
}
.as-group + .as-group {
  margin-top: 4px;
}
</style>
