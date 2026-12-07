import { computed, effectScope, reactive, watch } from "vue";
import { runtimeBackend as backend } from "../api/runtime-backend";
import type { HttpApiChange } from "../api/generated/HttpApiChange";
import type { Column } from "../api/generated/Column";
import type { LogViewRow } from "../api/generated/LogViewRow";
import type { LogViewsPayload } from "../api/generated/LogViewsPayload";
import type { ApplyFilterResult } from "../api/generated/ApplyFilterResult";
import type { SessionFilter } from "../api/generated/SessionFilter";
import { LruKeys } from "../utils/lru";
import { columnKey } from "../utils/column-key";
import { reportError } from "./app";
import { t } from "../i18n";
import { proxyStore } from "./proxy";
import { resourceKinds, watchBackendChanges } from "../utils/api-changes";

export function emptySessionFilter(): SessionFilter {
  return { option: null, input: "" };
}

export function cloneSessionFilter(filter: SessionFilter): SessionFilter {
  return JSON.parse(JSON.stringify(filter)) as SessionFilter;
}

export type CachedLogCell = { value: string; error?: string };
export type CachedLogRow = Omit<LogViewRow, "cells"> & { cells: Map<string, CachedLogCell> };

type RequestedColumn = { key: string; column: Column; version: number };

/** 创建一份日志视图状态（会话自持，事件自行监听）。 */
export function createLogsStore() {
  const VIEW_BATCH_SIZE = 200;
  const ID_PAGE_SIZE = 5_000;
  const ROW_CACHE_CAPACITY = 5_000;
  const POLL_INTERVAL = 1_000;

  let generation = 0;
  let rowGeneration = 0;
  let maxId = 0;
  let pollTimer: number | undefined;
  let pollingEnabled = false;
  let pollInFlight = false;
  let pollAgain = false;
  let hydrateQueue = Promise.resolve();
  let viewportQueued = false;
  let viewportRunning = false;
  let viewportDirty = false;
  let lastViewportMid: number | null = null;
  const pendingFilterIds = new Set<number>();
  const viewportIds = new Set<number>();
  const rowLru = new LruKeys<number>(ROW_CACHE_CAPACITY);

  let nextColumnVersion = 0;
  const columnVersions = new Map<string, number>();
  const uniqueColumns = computed(() => {
    const unique = new Map<string, Column>();
    for (const column of logsStore.columns) {
      const key = columnKey(column);
      if (!unique.has(key)) unique.set(key, column);
    }
    return [...unique];
  });

  function requestedColumns(): RequestedColumn[] {
    return uniqueColumns.value.map(([key, column]) => ({
      key,
      column,
      version: columnVersions.get(key)!,
    }));
  }

  function hasCachedRow(id: number): boolean {
    const row = logsStore.rowsById.get(id);
    return !!row && uniqueColumns.value.every(([key]) => row.cells.has(key));
  }

  function sortedUnique(ids: Iterable<number>): number[] {
    return [...new Set(ids)].sort((left, right) => right - left);
  }

  function maxOf(ids: number[]): number | undefined {
    return ids.reduce<number | undefined>(
      (current, id) => (current === undefined || id > current ? id : current),
      undefined,
    );
  }

  function minOf(ids: number[]): number | undefined {
    return ids.reduce<number | undefined>(
      (current, id) => (current === undefined || id < current ? id : current),
      undefined,
    );
  }

  function sameFilter(left: SessionFilter, right: SessionFilter): boolean {
    return JSON.stringify(left) === JSON.stringify(right);
  }

  function evictRows(): void {
    const protectedIds = new Set(viewportIds);
    for (const id of proxyStore.activeNetlogIds(logsStore.sessionId)) {
      protectedIds.add(id);
    }
    for (const id of rowLru.evict(protectedIds)) logsStore.rowsById.delete(id);
  }

  function indexOfId(sorted: number[], id: number): number {
    let low = 0;
    let high = sorted.length - 1;
    const ascending = sorted.length < 2 || sorted[low] <= sorted[high];
    while (low <= high) {
      const mid = (low + high) >> 1;
      const value = sorted[mid];
      if (value === id) return mid;
      if (value < id === ascending) low = mid + 1;
      else high = mid - 1;
    }
    return -1;
  }

  function queueViewportHydrate(): void {
    viewportDirty = true;
    if (viewportQueued || viewportRunning) return;
    viewportQueued = true;
    const run = hydrateQueue.then(async () => {
      viewportQueued = false;
      viewportRunning = true;
      viewportDirty = false;
      try {
        await logsStore.loadViewportWindow();
      } finally {
        viewportRunning = false;
        if (viewportDirty) queueViewportHydrate();
      }
    });
    hydrateQueue = run.catch(() => undefined);
  }

  function clearPollTimer(): void {
    if (pollTimer !== undefined) {
      window.clearTimeout(pollTimer);
      pollTimer = undefined;
    }
  }

  function schedulePoll(delay?: number): void {
    clearPollTimer();
    if (!pollingEnabled || logsStore.sessionId === null) return;
    const hasNew = proxyStore.latestNetlogId(logsStore.sessionId) > maxId;
    if (!logsStore.hasActive && pendingFilterIds.size === 0 && !hasNew) return;
    pollTimer = window.setTimeout(async () => {
      pollTimer = undefined;
      await logsStore.poll();
      schedulePoll();
    }, delay ?? POLL_INTERVAL);
  }

  function wakePoll(): void {
    if (pollingEnabled) schedulePoll(0);
  }

  const logsStore = reactive({
    /** 本实例展示的会话；由持有实例的组件用 view() 切换。 */
    sessionId: null as number | null,
    columns: [] as Column[],
    /** Complete matching ID set, retained newest first. */
    ids: [] as number[],
    rowsById: new Map<number, CachedLogRow>(),
    sortDesc: true,
    appliedFilter: emptySessionFilter() as SessionFilter,
    loading: false,
    /** ID 扫描进度（0..1）；null 表示尚未探测到最大 ID，加载遮罩显示 spinner。 */
    loadProgress: null as number | null,

    get filterActive(): boolean {
      return (
        this.appliedFilter.option !== null &&
        (this.appliedFilter.option.kind === "script" ||
          (this.appliedFilter.option.kind === "dsl"
            ? this.appliedFilter.input.trim().length > 0
            : this.appliedFilter.input.length > 0))
      );
    },

    get hasActive(): boolean {
      return proxyStore.activeNetlogCount(logsStore.sessionId) > 0;
    },

    get sortedIds(): number[] {
      return this.sortDesc ? this.ids : [...this.ids].reverse();
    },

    row(id: number): CachedLogRow {
      const cached = this.rowsById.get(id);
      if (cached) {
        rowLru.touch(id);
        return cached;
      }
      return {
        id,
        created_at: 0,
        updated_at: 0,
        outcome: proxyStore.isNetlogActive(logsStore.sessionId, id) ? "in_progress" : "success",
        cells: new Map(),
      };
    },

    syncAppliedFilter(filter: SessionFilter): void {
      if (!sameFilter(this.appliedFilter, filter)) {
        this.appliedFilter = cloneSessionFilter(filter);
      }
    },

    applyColumns(columns: Column[]): void {
      const retained = new Set(columns.map(columnKey));
      for (const key of columnVersions.keys()) {
        if (retained.has(key)) continue;
        columnVersions.delete(key);
        for (const row of this.rowsById.values()) row.cells.delete(key);
      }
      for (const key of retained) {
        if (!columnVersions.has(key)) columnVersions.set(key, ++nextColumnVersion);
      }
      this.columns = columns;
      if (viewportIds.size > 0) queueViewportHydrate();
    },

    invalidateColumns(keys: Iterable<string>): void {
      for (const key of keys) {
        if (!columnVersions.has(key)) continue;
        columnVersions.set(key, ++nextColumnVersion);
        for (const row of this.rowsById.values()) row.cells.delete(key);
      }
      if (viewportIds.size > 0) queueViewportHydrate();
    },

    clearRows(): void {
      rowGeneration += 1;
      this.rowsById = new Map();
      rowLru.clear();
    },

    clearIds(): void {
      this.ids = [];
      maxId = 0;
      pendingFilterIds.clear();
      lastViewportMid = null;
    },

    reset(): void {
      generation += 1;
      columnVersions.clear();
      this.columns = [];
      this.clearIds();
      this.clearRows();
      this.appliedFilter = emptySessionFilter();
      this.sortDesc = true;
      this.loading = false;
      this.loadProgress = null;
      viewportIds.clear();
    },

    mergeIds(incoming: number[]): void {
      if (incoming.length > 0) this.ids = sortedUnique([...this.ids, ...incoming]);
    },

    removeLog(id: number): void {
      this.ids = this.ids.filter((item) => item !== id);
      this.rowsById.delete(id);
      pendingFilterIds.delete(id);
      rowLru.delete(id);
    },

    mergeViews(payload: LogViewsPayload, requestedIds: number[], columns: RequestedColumn[]): void {
      const errors = new Map<string, string>();
      for (const exception of payload.exceptions) {
        if (exception.code === "log_not_found") this.removeLog(exception.id);
        else if (exception.code === "column_script_error") {
          errors.set(`${exception.id}:${exception.column_index}`, exception.message);
        }
      }
      for (const row of payload.rows) {
        const cached = this.rowsById.get(row.id);
        if (cached && row.updated_at < cached.updated_at) continue;
        const cells =
          cached?.updated_at === row.updated_at ? cached.cells : new Map<string, CachedLogCell>();
        columns.forEach(({ key, version }, index) => {
          if (columnVersions.get(key) !== version || row.cells[index] === undefined) return;
          cells.set(key, { value: row.cells[index], error: errors.get(`${row.id}:${index}`) });
        });
        this.rowsById.set(row.id, { ...row, cells });
      }
      for (const id of requestedIds) {
        if (this.rowsById.has(id)) rowLru.touch(id);
      }
      evictRows();
      if (payload.rows.some((row) => viewportIds.has(row.id) && !hasCachedRow(row.id))) {
        queueViewportHydrate();
      }
    },

    async hydrateNow(
      sessionId: number,
      targetGeneration: number,
      targetRowGeneration: number,
      ids: number[],
      force: boolean,
      missingOnly = false,
    ): Promise<void> {
      for (let index = 0; index < ids.length; index += VIEW_BATCH_SIZE) {
        const columns = requestedColumns();
        const groups = new Map<string, { ids: number[]; columns: RequestedColumn[] }>();
        for (const id of ids.slice(index, index + VIEW_BATCH_SIZE)) {
          const row = this.rowsById.get(id);
          const needed = missingOnly ? columns.filter(({ key }) => !row?.cells.has(key)) : columns;
          if (missingOnly && row && needed.length === 0) continue;
          const key = JSON.stringify(needed.map((column) => column.key));
          const group = groups.get(key) ?? { ids: [], columns: needed };
          group.ids.push(id);
          groups.set(key, group);
        }
        for (const group of groups.values()) {
          if (
            logsStore.sessionId !== sessionId ||
            generation !== targetGeneration ||
            rowGeneration !== targetRowGeneration
          )
            return;
          // Capture the current versions at send time; preceding groups may have awaited edits.
          const keys = new Set(group.columns.map(({ key }) => key));
          const requested = requestedColumns().filter(({ key }) => keys.has(key));
          if (
            missingOnly &&
            requested.length === 0 &&
            group.ids.every((id) => this.rowsById.has(id))
          )
            continue;
          const payload = await backend.getLogViews({
            session_id: sessionId,
            logs: group.ids.map((id) => {
              const row = this.rowsById.get(id);
              const complete = row && requested.every(({ key }) => row.cells.has(key));
              return force || missingOnly || !complete
                ? { id }
                : { id, updated_at: row.updated_at };
            }),
            view: { columns: requested.map(({ column }) => column) },
          });
          if (
            logsStore.sessionId !== sessionId ||
            generation !== targetGeneration ||
            rowGeneration !== targetRowGeneration
          )
            return;
          this.mergeViews(payload, group.ids, requested);
        }
      }
    },

    async hydrateFor(
      sessionId: number,
      targetGeneration: number,
      ids: number[],
      force = false,
    ): Promise<void> {
      if (ids.length === 0) return;
      const unique = [...new Set(ids)];
      const targetRowGeneration = rowGeneration;
      const request = hydrateQueue.then(() =>
        this.hydrateNow(sessionId, targetGeneration, targetRowGeneration, unique, force),
      );
      hydrateQueue = request.catch(() => undefined);
      await request;
    },

    setViewportIds(ids: number[]): void {
      viewportIds.clear();
      for (const id of ids) {
        viewportIds.add(id);
        if (this.rowsById.has(id)) rowLru.touch(id);
      }
      evictRows();
      queueViewportHydrate();
    },

    async loadViewportWindow(): Promise<void> {
      const sessionId = logsStore.sessionId;
      if (sessionId === null || viewportIds.size === 0) return;
      const targetGeneration = generation;
      const targetRowGeneration = rowGeneration;
      const displayed = this.sortedIds;
      let visibleStart = -1;
      let visibleEnd = -1;
      for (const id of viewportIds) {
        const index = indexOfId(displayed, id);
        if (index < 0) continue;
        if (visibleStart < 0 || index < visibleStart) visibleStart = index;
        if (index > visibleEnd) visibleEnd = index;
      }
      if (visibleStart < 0) return;
      const mid = (visibleStart + visibleEnd) / 2;
      const scrollingUp = lastViewportMid !== null && mid < lastViewportMid;
      lastViewportMid = mid;
      let windowIds: number[];
      if (scrollingUp) {
        // 向上：在可视区底部向前 200 条内找最后一个未缓存位置，从那里向前顺取 200 条
        let frontier = -1;
        const limit = Math.max(0, visibleEnd + 1 - VIEW_BATCH_SIZE);
        for (let index = visibleEnd; index >= limit; index -= 1) {
          if (!hasCachedRow(displayed[index])) {
            frontier = index;
            break;
          }
        }
        windowIds =
          frontier < 0
            ? []
            : displayed.slice(Math.max(0, frontier + 1 - VIEW_BATCH_SIZE), frontier + 1);
      } else {
        // 向下（含初始加载）：在可视区顶部向后 200 条内找第一个未缓存位置，从那里向后顺取 200 条
        let frontier = -1;
        const limit = Math.min(displayed.length, visibleStart + VIEW_BATCH_SIZE);
        for (let index = visibleStart; index < limit; index += 1) {
          if (!hasCachedRow(displayed[index])) {
            frontier = index;
            break;
          }
        }
        windowIds = frontier < 0 ? [] : displayed.slice(frontier, frontier + VIEW_BATCH_SIZE);
      }
      const missing = windowIds.filter((id) => !hasCachedRow(id));
      await this.hydrateNow(sessionId, targetGeneration, targetRowGeneration, missing, false, true);
      for (const id of windowIds) {
        if (this.rowsById.has(id)) rowLru.touch(id);
      }
    },

    applyCandidateResult(
      candidates: number[],
      matchedIds: number[],
      inProgressIds: number[],
    ): void {
      const displayed = new Set(this.ids);
      const matched = new Set(matchedIds);
      const inProgress = new Set(inProgressIds);
      for (const id of candidates) {
        if (matched.has(id)) displayed.add(id);
        else displayed.delete(id);
        if (inProgress.has(id)) pendingFilterIds.add(id);
        else pendingFilterIds.delete(id);
      }
      this.ids = sortedUnique(displayed);
    },

    async filterCandidates(
      sessionId: number,
      targetGeneration: number,
      candidates: number[],
    ): Promise<void> {
      for (let index = 0; index < candidates.length; index += ID_PAGE_SIZE) {
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) {
          return;
        }
        const batch = candidates.slice(index, index + ID_PAGE_SIZE);
        const payload = await backend.getLogIds({
          session_id: sessionId,
          filter: cloneSessionFilter(this.appliedFilter),
          ids: batch,
        });
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) {
          return;
        }
        this.applyCandidateResult(batch, payload.matched_ids, payload.in_progress_ids);
      }
    },

    async loadAllIds(
      sessionId: number,
      targetGeneration: number,
      filter: SessionFilter,
    ): Promise<void> {
      const latest = await backend.getLogIds({
        session_id: sessionId,
        filter: emptySessionFilter(),
        limit: 1,
      });
      if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
      const initialMaxId = latest.matched_ids[0] ?? 0;
      let cursor = initialMaxId > 0 ? initialMaxId + 1 : undefined;
      this.loadProgress = initialMaxId > 0 ? 0 : null;
      const matched = new Set<number>();
      const pending = new Set<number>();
      while (true) {
        const payload = await backend.getLogIds({
          session_id: sessionId,
          filter: cloneSessionFilter(filter),
          max_id: cursor,
          limit: ID_PAGE_SIZE,
        });
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
        for (const id of payload.matched_ids) matched.add(id);
        for (const id of payload.in_progress_ids) pending.add(id);
        const minMatched = minOf(payload.matched_ids);
        if (initialMaxId > 0) {
          // 粗略扫描进度：cursor 在 ID 空间中的位置，单调递增并封顶 100%。
          this.loadProgress =
            minMatched === undefined
              ? 1
              : Math.min(1, Math.max(0, (initialMaxId - minMatched + 1) / initialMaxId));
        }
        if (payload.matched_ids.length < ID_PAGE_SIZE) break;
        cursor = minMatched;
      }
      this.ids = sortedUnique(matched);
      pendingFilterIds.clear();
      for (const id of pending) pendingFilterIds.add(id);
      maxId = initialMaxId;
    },

    async loadSession(): Promise<void> {
      const sessionId = logsStore.sessionId;
      if (sessionId === null) return;
      const targetGeneration = ++generation;
      this.loading = true;
      this.loadProgress = null;
      columnVersions.clear();
      this.columns = [];
      this.clearIds();
      this.clearRows();
      try {
        const view = await backend.getSessionView(sessionId);
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
        this.applyColumns(view.columns);
        this.syncAppliedFilter(view.filter);
        await this.loadAllIds(sessionId, targetGeneration, view.filter);
      } catch (error) {
        if (logsStore.sessionId === sessionId && generation === targetGeneration) {
          reportError(error, t("加载会话记录失败"));
        }
      } finally {
        if (logsStore.sessionId === sessionId && generation === targetGeneration) {
          this.loading = false;
          wakePoll();
        }
      }
    },

    async reloadFilter(filter: SessionFilter): Promise<boolean> {
      const sessionId = logsStore.sessionId;
      if (sessionId === null) return false;
      const targetGeneration = ++generation;
      this.loading = true;
      this.loadProgress = null;
      try {
        await this.loadAllIds(sessionId, targetGeneration, filter);
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return false;
        this.syncAppliedFilter(filter);
        return true;
      } catch (error) {
        if (logsStore.sessionId === sessionId && generation === targetGeneration) {
          reportError(error, t("过滤失败"));
        }
        return false;
      } finally {
        if (logsStore.sessionId === sessionId && generation === targetGeneration) {
          this.loading = false;
          wakePoll();
        }
      }
    },

    /** dryrun validates only; failed validation or queries preserve the displayed filter and IDs. */
    async applyFilter(filter: SessionFilter, dryrun = false): Promise<ApplyFilterResult | null> {
      const sessionId = logsStore.sessionId;
      if (sessionId === null || !backend.applyFilter) return null;
      const targetGeneration = generation;
      try {
        const result = await backend.applyFilter(sessionId, {
          filter: cloneSessionFilter(filter), dryrun,
        });
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return null;
        if (dryrun || result.diagnostics.length > 0) return result;
        return await this.reloadFilter(filter) ? result : null;
      } catch (error) {
        if (logsStore.sessionId === sessionId && generation === targetGeneration) {
          if (dryrun) throw error;
          reportError(error, t("过滤失败"));
        }
        return null;
      }
    },

    async syncSessionView(change: HttpApiChange): Promise<void> {
      const sessionId = logsStore.sessionId;
      if (sessionId === null) return;
      const resources = resourceKinds(change);
      const all = resources.includes("all");
      const filtersChanged = resources.includes("filter_scripts");
      const names = new Set(
        change.resources.flatMap((resource) =>
          resource.kind === "column_scripts" ? resource.names : [],
        ),
      );
      // Invalidate before the view read so old in-flight script results cannot be installed.
      if (all) this.clearRows();
      else this.invalidateColumns([...names].map((name) => `script:${name}`));
      const option = this.appliedFilter.option;
      const refreshFilter =
        all ||
        (this.filterActive &&
          ((option?.kind === "dsl" && (names.size > 0 || filtersChanged)) ||
            (option?.kind === "script" && filtersChanged) ||
            (option?.kind === "column" &&
              option.column.kind === "script" &&
              names.has(option.column.script_name))));
      try {
        const view = await backend.getSessionView(sessionId);
        if (logsStore.sessionId !== sessionId) return;
        this.applyColumns(view.columns);
        // 分享页保留自己的过滤条件；可写视图跟随后端保存的过滤条件。
        const filter = backend.replaceSessionView ? view.filter : this.appliedFilter;
        if (refreshFilter || !sameFilter(this.appliedFilter, filter)) {
          await this.reloadFilter(filter);
        }
        if (logsStore.sessionId === sessionId) this.setViewportIds([...viewportIds]);
      } catch (error) {
        reportError(error, t("同步 Session 视图失败"));
      }
    },

    async discoverNew(sessionId: number, targetGeneration: number): Promise<void> {
      while (logsStore.sessionId === sessionId && generation === targetGeneration) {
        const payload = await backend.getLogIds({
          session_id: sessionId,
          filter: emptySessionFilter(),
          min_id: maxId,
          limit: ID_PAGE_SIZE,
        });
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
        const rawIds = payload.matched_ids;
        if (rawIds.length === 0) return;
        if (this.filterActive) {
          await this.filterCandidates(sessionId, targetGeneration, rawIds);
          if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
        } else {
          this.mergeIds(rawIds);
        }
        maxId = maxOf(rawIds) ?? maxId;
        if (rawIds.length < ID_PAGE_SIZE) return;
      }
    },

    async refreshFilterCandidates(sessionId: number, targetGeneration: number): Promise<void> {
      if (!this.filterActive) {
        pendingFilterIds.clear();
        return;
      }
      const candidates = sortedUnique([
        ...proxyStore.activeNetlogIds(sessionId),
        ...pendingFilterIds,
      ]);
      await this.filterCandidates(sessionId, targetGeneration, candidates);
    },

    async poll(): Promise<void> {
      const sessionId = logsStore.sessionId;
      if (sessionId === null || this.loading) return;
      if (pollInFlight) {
        pollAgain = true;
        return;
      }
      pollInFlight = true;
      const targetGeneration = generation;
      try {
        const latestId = proxyStore.latestNetlogId(sessionId);
        if (latestId > maxId) {
          await this.discoverNew(sessionId, targetGeneration);
          if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
          // 已扫描到的最大 ID 即使被丢弃也不回退，避免空闲时重复查询。
          maxId = Math.max(maxId, latestId);
        }
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
        await this.refreshFilterCandidates(sessionId, targetGeneration);
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
        const activeIds = proxyStore.activeNetlogIds(sessionId);
        if (activeIds.length > 0) {
          await this.hydrateFor(sessionId, targetGeneration, activeIds);
        }
      } catch {
        // Polling failures are transient; the next tick retries from the same maxId.
      } finally {
        pollInFlight = false;
        if (pollAgain) {
          pollAgain = false;
          void this.poll();
        }
      }
    },

    async finalize(ids: number[]): Promise<void> {
      const sessionId = logsStore.sessionId;
      if (sessionId === null || ids.length === 0) return;
      const targetGeneration = generation;
      try {
        if (this.filterActive) {
          await this.filterCandidates(sessionId, targetGeneration, ids);
        }
        if (logsStore.sessionId !== sessionId || generation !== targetGeneration) return;
        await this.hydrateFor(sessionId, targetGeneration, ids, true);
      } catch {
        if (logsStore.sessionId === sessionId && generation === targetGeneration) {
          for (const id of ids) pendingFilterIds.add(id);
        }
      } finally {
        wakePoll();
      }
    },

    cellError(id: number, key: string): string | undefined {
      return this.rowsById.get(id)?.cells.get(key)?.error;
    },

    startPolling(): void {
      pollingEnabled = true;
      schedulePoll(0);
    },

    stopPolling(): void {
      pollingEnabled = false;
      clearPollTimer();
    },

    view(id: number | null): void {
      this.sessionId = id;
    },

    /** 持有实例的组件卸载时调用：停止轮询、收起内部 watcher 与事件监听。 */
    dispose(): void {
      this.stopPolling();
      scope.stop();
      unlisten();
      window.removeEventListener("proxycrab-redaction-changed", onRedactionChanged);
      window.removeEventListener("filter-scripts-changed", onFilterScriptsChanged);
    },
  });

  function onHttpApiChange(change: HttpApiChange): void {
    if (change.session_id !== undefined && change.session_id !== logsStore.sessionId) return;
    const resources = resourceKinds(change);
    if (
      resources.includes("all") ||
      resources.includes("session_view") ||
      resources.includes("filter_scripts") ||
      resources.includes("column_scripts")
    ) {
      void logsStore.syncSessionView(change);
    }
  }

  // 脱敏影响内容与匹配结果，必须同时重算。
  function onRedactionChanged(): void {
    logsStore.clearRows();
    void logsStore.reloadFilter(cloneSessionFilter(logsStore.appliedFilter));
  }

  function onFilterScriptsChanged(): void {
    void logsStore.loadSession();
  }

  const scope = effectScope();
  scope.run(() => {
    watch(
      () => logsStore.sessionId,
      (id, previous) => {
        if (id === previous) return;
        logsStore.reset();
        if (id !== null) void logsStore.loadSession();
      },
      { immediate: true },
    );

    watch(
      () => ({
        sessionId: logsStore.sessionId,
        ids: proxyStore.activeNetlogIds(logsStore.sessionId),
        latestId: proxyStore.latestNetlogId(logsStore.sessionId),
      }),
      (current, previous) => {
        if (current.sessionId === null || current.sessionId !== previous.sessionId) return;
        const idsChanged =
          current.ids.length !== previous.ids.length ||
          current.ids.some((id, index) => id !== previous.ids[index]);
        if (!idsChanged && current.latestId === previous.latestId) return;
        const currentIds = new Set(current.ids);
        const removed = previous.ids.filter((id) => !currentIds.has(id));
        if (removed.length > 0) void logsStore.finalize(removed);
        evictRows();
        wakePoll();
      },
      { deep: true },
    );
  });

  const unlisten = watchBackendChanges(backend, onHttpApiChange);
  window.addEventListener("proxycrab-redaction-changed", onRedactionChanged);
  window.addEventListener("filter-scripts-changed", onFilterScriptsChanged);

  return logsStore;
}

/** 每个日志视图一个实例：组件创建、持有，卸载时 dispose()。 */
export type LogsStore = ReturnType<typeof createLogsStore>;
