export function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(value, max));
}

/** Insertion boundary (0..length), relative to the first configurable column. */
export function columnInsertionIndex(widths: readonly number[], x: number): number {
  let left = 0;
  for (let index = 0; index < widths.length; index += 1) {
    if (x < left + widths[index] / 2) return index;
    left += widths[index];
  }
  return widths.length;
}

export function moveColumn<T>(columns: T[], from: number, insertion: number): T[] {
  if (from < 0 || from >= columns.length || insertion < 0 || insertion > columns.length) {
    return columns;
  }
  const to = insertion > from ? insertion - 1 : insertion;
  if (to === from) return columns;
  const next = [...columns];
  const [column] = next.splice(from, 1);
  next.splice(to, 0, column);
  return next;
}

export function columnDragScrollDelta(x: number, viewportWidth: number, elapsedMs: number): number {
  const edge = Math.min(32, viewportWidth / 2);
  if (edge <= 0) return 0;
  const direction =
    x < edge
      ? -clamp((edge - x) / edge, 0, 1)
      : x > viewportWidth - edge
        ? clamp((x - viewportWidth + edge) / edge, 0, 1)
        : 0;
  return (direction * 500 * clamp(elapsedMs, 0, 32)) / 1000;
}

export function fullyVisibleRowRange(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  rowCount: number,
): { start: number; end: number } {
  const start = clamp(Math.ceil(scrollTop / rowHeight), 0, rowCount);
  const end = clamp(
    Math.floor((scrollTop + Math.max(0, viewportHeight)) / rowHeight),
    start,
    rowCount,
  );
  return { start, end };
}

export function anchoredScrollTop(
  scrollTop: number,
  previousIndex: number,
  nextIndex: number,
  rowHeight: number,
  maxScrollTop: number,
): number {
  return clamp(scrollTop + (nextIndex - previousIndex) * rowHeight, 0, maxScrollTop);
}

export function reconcileUnseenIds(
  unseenIds: ReadonlySet<number>,
  previousIds: ReadonlySet<number>,
  currentIds: readonly number[],
): Set<number> {
  const current = new Set(currentIds);
  const next = new Set([...unseenIds].filter((id) => current.has(id)));
  for (const id of currentIds) {
    if (!previousIds.has(id)) next.add(id);
  }
  return next;
}
