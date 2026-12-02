import { onMounted, ref, watch } from "vue";
import type { Backend } from "../api/backend";
import type { Column } from "../api/generated/Column";
import type { HttpApiChange } from "../api/generated/HttpApiChange";
import type { Script } from "../api/types";
import type { LogsStore } from "../stores/logs";
import { resourceKinds, useBackendChanges } from "../utils/api-changes";
import { columnKey } from "../utils/column-key";
import { dslString, toDslFilter } from "../utils/filter-dsl";
import { scriptLabel, scriptTitle } from "../utils/script-label";
import { copyText as writeClipboardText } from "../utils/clipboard";
import { buildSessionShareLinks } from "../utils/session-share";
import { moveColumn } from "../utils/log-canvas";
import { appStore, reportError } from "../stores/app";
import { sessionsStore } from "../stores/sessions";
import {
  confirmDialog,
  openCellPopup,
  closeCellPopup,
  openContextMenu,
  openMenuAt,
} from "../stores/dialog";
import type { MenuItem } from "../stores/dialog";
import { openColumnManager } from "../windows/launcher";
import { t } from "../i18n";
import {
  Io5Checkmark,
  Io5CodeSlash,
  Io5Copy,
  Io5Create,
  Io5Filter,
  Io5Link,
  Io5Trash,
} from "vue-icons-plus/io5";
import { FiMaximize } from "vue-icons-plus/fi";

export interface LogTableAnchor {
  x: number;
  y: number;
}

/**
 * LogTable 的宿主行为注入点。未提供的能力对应入口不展示：
 * `columnMenu` 控制列菜单图标与表头点击，`addColumnMenu` 控制“添加列”，
 * `saveColumns` 控制列拖拽排序。
 */
export interface LogTableActions {
  columnMenu?(ctx: { index: number; anchor: LogTableAnchor }): void;
  addColumnMenu?(ctx: { anchor: LogTableAnchor }): void;
  cellMenu?(ctx: {
    event: MouseEvent;
    rowId: number;
    /** -1 为 ID 列，null 为列区域之外。 */
    cellIndex: number | null;
    value: string | null;
    anchor: LogTableAnchor;
  }): void;
  rowClick?(ctx: { id: number }): void;
  /** 列拖拽排序松手；`insertion` 为相对列序列的插入边界（同 moveColumn）。 */
  saveColumns?(order: { from: number; insertion: number }): Promise<void>;
  saveColumnWidth?(index: number, width: number): Promise<void>;
}

interface ColumnChoice {
  title?: string;
  key: string;
  label?: string;
  icon?: unknown;
  defaultWidth: number;
  create: (width: number) => Column;
}

const BUILTIN_COLUMN_CHOICES: ColumnChoice[] = [
  { key: "method", defaultWidth: 80, create: (width) => ({ kind: "method", width }) },
  { key: "uri", defaultWidth: 300, create: (width) => ({ kind: "uri", width }) },
  { key: "code", defaultWidth: 50, create: (width) => ({ kind: "code", width }) },
  { key: "source", defaultWidth: 130, create: (width) => ({ kind: "source", width }) },
  { key: "stage", defaultWidth: 70, create: (width) => ({ kind: "stage", width }) },
  { key: "created_at", defaultWidth: 200, create: (width) => ({ kind: "created_at", width }) },
  { key: "updated_at", defaultWidth: 200, create: (width) => ({ kind: "updated_at", width }) },
];

/** 桌面端 / 分享页共用的 LogTable 默认行为：列菜单、列持久化、单元格菜单。 */
export function useLogTableActions(backend: Backend, logs: LogsStore) {
  // 分享后端没有 Session 写入接口。
  const readonly = backend.replaceSessionView === undefined;
  const columnScripts = ref<Script[]>([]);

  async function refreshColumnScripts(): Promise<void> {
    try {
      columnScripts.value = await backend.listColumnScripts();
    } catch (error) {
      reportError(error, t("加载列脚本失败"));
    }
  }

  function onScriptChange(change: HttpApiChange): void {
    const resources = resourceKinds(change);
    if (resources.includes("all") || resources.includes("column_scripts"))
      void refreshColumnScripts();
  }

  onMounted(() => void refreshColumnScripts());
  useBackendChanges(backend, onScriptChange);
  watch(() => logs.sessionId, closeCellPopup);

  async function columnChoices(): Promise<ColumnChoice[]> {
    await refreshColumnScripts();
    return [
      ...BUILTIN_COLUMN_CHOICES,
      ...columnScripts.value.map((script) => ({
        key: `script:${script.name}`,
        label: scriptLabel(script),
        icon: Io5CodeSlash,
        title: scriptTitle(script),
        defaultWidth: 100,
        create: (width: number): Column => ({ kind: "script", script_name: script.name, width }),
      })),
    ];
  }

  async function updateColumns(
    update: (columns: Column[]) => Column[],
    errorMessage: string,
  ): Promise<void> {
    const sessionId = logs.sessionId;
    const replaceView = backend.replaceSessionView;
    if (sessionId === null || !replaceView) return;
    try {
      const view = await backend.getSessionView(sessionId);
      const next = update(view.columns);
      if (next === view.columns) return;
      await replaceView(sessionId, { columns: next });
      if (logs.sessionId === sessionId) {
        await logs.syncSessionView({ resources: [{ kind: "session_view" }] });
      }
    } catch (error) {
      reportError(error, errorMessage);
    }
  }

  function columnMenu({ index, anchor }: { index: number; anchor: LogTableAnchor }): void {
    void (async () => {
      const choices = await columnChoices();
      const currentKey = logs.columns[index] ? columnKey(logs.columns[index]!) : "";
      const column = logs.columns[index];
      const items: MenuItem[] = [
        ...(column?.kind === "script"
          ? [
              {
                label: t("编辑脚本"),
                icon: Io5Create,
                action: () => openColumnManager(column.script_name, logs.sessionId),
              },
            ]
          : []),
        {
          label: t("移除列"),
          icon: Io5Trash,
          danger: true,
          dividerBefore: column?.kind === "script",
          action: () => {
            void updateColumns(
              (viewColumns) => viewColumns.filter((_, itemIndex) => itemIndex !== index),
              t("移除列失败"),
            );
          },
        },
        ...choices.map((choice, choiceIndex) => ({
          label: choice.label ?? choice.key,
          title: choice.title,
          icon: choice.key === currentKey ? Io5Checkmark : choice.icon,
          disabled: choice.key === currentKey,
          dividerBefore: choiceIndex === 0,
          action: () => {
            void updateColumns((viewColumns) => {
              const current = viewColumns[index];
              if (!current) return viewColumns;
              const next = [...viewColumns];
              next[index] = choice.create(current.width);
              return next;
            }, t("更新列失败"));
          },
        })),
      ];
      openMenuAt(anchor.x, anchor.y, items);
    })();
  }

  function addColumnMenu({ anchor }: { anchor: LogTableAnchor }): void {
    void (async () => {
      const choices = await columnChoices();
      openMenuAt(
        anchor.x,
        anchor.y,
        choices.map((choice) => ({
          label: choice.label ?? choice.key,
          title: choice.title,
          icon: choice.icon,
          action: () => {
            void updateColumns(
              (viewColumns) => [...viewColumns, choice.create(choice.defaultWidth)],
              t("添加列失败"),
            );
          },
        })),
      );
    })();
  }

  async function saveColumns(order: { from: number; insertion: number }): Promise<void> {
    await updateColumns((current) => {
      // 以服务端列为基础重排，保留拖拽期间仅列宽变化的服务端修改。
      const signature = JSON.stringify(current.map(columnKey));
      if (signature !== JSON.stringify(logs.columns.map(columnKey)))
        throw new Error(t("列已变更，请重新拖动"));
      return moveColumn(current, order.from, order.insertion);
    }, t("保存列顺序失败"));
  }

  async function saveColumnWidth(payloadIndex: number, width: number): Promise<void> {
    const sessionId = logs.sessionId;
    const replaceView = backend.replaceSessionView;
    // 没有 Session 写入接口（只读分享页）时，宽度只由 LogTable 本地生效。
    if (sessionId === null || !replaceView) return;
    const column = logs.columns[payloadIndex];
    if (!column) return;
    try {
      const view = await backend.getSessionView(sessionId);
      const current = view.columns[payloadIndex];
      if (!current) return;
      const next = [...view.columns];
      next[payloadIndex] = { ...current, width };
      await replaceView(sessionId, { columns: next });
    } catch (error) {
      reportError(error, t("保存列宽失败"));
    }
  }

  async function copyCell(value: string): Promise<void> {
    try {
      await writeClipboardText(value);
      appStore.toast(t("单元格内容已复制"), "success");
    } catch (error) {
      reportError(error, t("复制单元格失败"));
    }
  }

  /** 复制带 `id` 定位参数的分享链接；未分享时先弹窗确认开启分享。 */
  async function copyFocusedShareLink(id: number): Promise<void> {
    // 分享页本身即为只读分享，直接基于当前 URL 设置聚焦 id。
    if (readonly) {
      const url = new URL(window.location.href);
      url.searchParams.set("id", String(id));
      try {
        await writeClipboardText(url.toString());
        appStore.toast(t("分享链接已复制"), "success");
      } catch (error) {
        reportError(error, t("复制分享链接失败"));
      }
      return;
    }
    const sessionId = logs.sessionId;
    if (sessionId === null) return;
    try {
      const [current, status, addresses] = await Promise.all([
        backend.getSessionShare(sessionId),
        backend.getHttpServiceStatus(),
        backend.listLocalIps?.() ?? [],
      ]);
      if (!status.running) {
        appStore.toast(t("HTTP 服务未运行，无法生成分享链接"), "error");
        return;
      }
      let share = current;
      if (!share.enabled || !share.token) {
        const confirmed = await confirmDialog({
          title: t("开启 Session 分享"),
          message: t("开启后，任何获得链接的人都可以只读查看此会话的抓包内容。"),
          confirmText: t("开启并复制"),
        });
        if (!confirmed) return;
        share = await backend.enableSessionShare(sessionId);
      }
      sessionsStore.updateShare(share);
      const link = share.token
        ? buildSessionShareLinks(addresses, status.port, share.token)[0]
        : undefined;
      if (!link) {
        appStore.toast(t("暂无可用的本机地址，无法生成分享链接"), "error");
        return;
      }
      const url = new URL(link);
      url.searchParams.set("id", String(id));
      await writeClipboardText(url.toString());
      appStore.toast(t("分享链接已复制"), "success");
    } catch (error) {
      reportError(error, t("复制分享链接失败"));
    }
  }

  function cellMenu(ctx: {
    event: MouseEvent;
    rowId: number;
    cellIndex: number | null;
    value: string | null;
    anchor: LogTableAnchor;
  }): void {
    const items: MenuItem[] = [];
    if (ctx.value !== null) {
      items.push({
        label: t("复制"),
        icon: Io5Copy,
        action: () => void copyCell(ctx.value!),
      });
      items.push({
        label: t("展示完整内容"),
        icon: FiMaximize,
        action: () => openCellPopup(ctx.value!, ctx.anchor.x, ctx.anchor.y),
      });
      const column = ctx.cellIndex === null ? undefined : logs.columns[ctx.cellIndex];
      const numericId =
        ctx.cellIndex === -1
          ? "id"
          : column?.kind === "created_at" || column?.kind === "updated_at"
            ? column.kind
            : null;
      const numericValue =
        numericId === "id"
          ? ctx.rowId
          : numericId
            ? logs.rowsById.get(ctx.rowId)?.[numericId]
            : undefined;
      const id = numericId
        ? `@${numericId}`
        : column?.kind === "script"
          ? column.script_name
          : column
            ? `@${column.kind}`
            : null;
      if (backend.validateFilterDsl && id && (!numericId || numericValue !== undefined)) {
        const sessionId = logs.sessionId;
        const match = numericId ? `${id} >= ${numericValue}` : `${id}(ext${dslString(ctx.value)})`;
        const exclude = numericId ? `${id} <= ${numericValue}` : `!${match}`;
        const apply = (condition: string, operator?: "&" | "|") => {
          if (logs.sessionId !== sessionId) return;
          const current =
            logs.appliedFilter.option?.kind === "dsl"
              ? logs.appliedFilter.input
              : toDslFilter(logs.appliedFilter).input;
          void logs.applyFilter({
            option: { kind: "dsl" },
            input: operator && current.trim() ? `(${current}) ${operator} ${condition}` : condition,
          });
        };
        items.push({
          label: t("作为过滤条件"),
          icon: Io5Filter,
          children: [
            { label: numericId ? t("≥此项") : t("精确匹配"), action: () => apply(match) },
            { label: numericId ? t("≤此项") : t("精确排除"), action: () => apply(exclude) },
            {
              label: numericId ? t("当前条件&≥此项") : t("当前条件&精确匹配"),
              action: () => apply(match, "&"),
            },
            {
              label: numericId ? t("当前条件&≤此项") : t("当前条件&精确排除"),
              action: () => apply(exclude, "&"),
            },
            {
              label: numericId ? t("当前条件 or ≥此项") : t("当前条件 or 精确匹配"),
              action: () => apply(match, "|"),
            },
            {
              label: numericId ? t("当前条件 or ≤此项") : t("当前条件 or 精确排除"),
              action: () => apply(exclude, "|"),
            },
          ],
        });
      }
    }
    items.push({
      label: t("复制聚焦到此行的分享链接"),
      icon: Io5Link,
      action: () => void copyFocusedShareLink(ctx.rowId),
    });
    const hint = ctx.value === null ? `#${ctx.rowId}` : `#${ctx.rowId} · ${ctx.value}`;
    openContextMenu(ctx.event, items, hint);
  }

  const actions: LogTableActions = {
    cellMenu,
    ...(!readonly ? { columnMenu, addColumnMenu, saveColumns, saveColumnWidth } : {}),
  };
  return { actions, columnScripts };
}
