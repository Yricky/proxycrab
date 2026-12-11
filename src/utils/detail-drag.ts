import { onBeforeUnmount, ref } from "vue";
import { reorder } from "./detail-layout";
import { clamp, columnDragScrollDelta } from "./log-canvas";

/** Scoped sorting with a floating preview; only release mutates the layout draft. */
export function useDetailDrag() {
  const dragging = ref(false);
  let stop: (() => void) | undefined;
  let moved = false;
  let draggedItems: unknown[] | undefined;
  let draggedIndex = -1;
  const isDragSource = (items: unknown[], index: number) =>
    dragging.value && draggedItems === items && draggedIndex === index;

  function startDrag(event: PointerEvent, items: unknown[], index: number, threshold = 0): void {
    if (event.button !== 0) return;
    const handle = event.currentTarget as HTMLElement;
    const scopeElement = handle.closest<HTMLElement>("[data-drag-scope]");
    const sourceElement = handle.closest<HTMLElement>("[data-drag-index]");
    if (!scopeElement || !sourceElement || index < 0 || index >= items.length) return;
    const scope = scopeElement;
    const source = sourceElement;
    stop?.();
    moved = false;
    const snapshot = [...items];
    const rows = [...scope.querySelectorAll<HTMLElement>("[data-drag-index]")].filter(
      (row) => row.closest("[data-drag-scope]") === scope,
    );
    const horizontal = scope.dataset.dragAxis === "x";
    const current = () =>
      source.isConnected &&
      items.length === snapshot.length &&
      items.every((item, i) => item === snapshot[i]);
    let x = event.clientX;
    let y = event.clientY;
    let insertion: number | null = null;
    let ghost: HTMLElement | undefined;
    let marker: HTMLElement | undefined;
    let offsetX = 0;
    let offsetY = 0;
    let frame: number | undefined;
    let lastFrame: number | undefined;

    // Nested groups scroll their column panel, while tabs/columns scroll their own strip.
    function geometry() {
      const bounds = { ...rect(scope) };
      let scroll: HTMLElement | undefined;
      for (let node: HTMLElement | null = scope; node; node = node.parentElement) {
        const style = getComputedStyle(node);
        const box = rect(node);
        if (style.overflowX !== "visible") {
          bounds.left = Math.max(bounds.left, box.left);
          bounds.right = Math.min(bounds.right, box.right);
        }
        if (style.overflowY !== "visible") {
          bounds.top = Math.max(bounds.top, box.top);
          bounds.bottom = Math.min(bounds.bottom, box.bottom);
        }
        if (!scroll && /auto|scroll/.test(horizontal ? style.overflowX : style.overflowY))
          scroll = node;
      }
      return { bounds, scroll };
    }
    function rect(node: HTMLElement) {
      const { left, right, top, bottom } = node.getBoundingClientRect();
      return { left, right, top, bottom };
    }
    function update(elapsed = 0) {
      if (!current()) {
        finish();
        return;
      }
      const { bounds, scroll } = geometry();
      const inside = x >= bounds.left && x < bounds.right && y >= bounds.top && y < bounds.bottom;
      if (inside && scroll) {
        const delta = columnDragScrollDelta(
          horizontal ? x - bounds.left : y - bounds.top,
          horizontal ? bounds.right - bounds.left : bounds.bottom - bounds.top,
          elapsed,
        );
        if (horizontal)
          scroll.scrollLeft = clamp(
            scroll.scrollLeft + delta,
            0,
            Math.max(0, scroll.scrollWidth - scroll.clientWidth),
          );
        else
          scroll.scrollTop = clamp(
            scroll.scrollTop + delta,
            0,
            Math.max(0, scroll.scrollHeight - scroll.clientHeight),
          );
      }
      if (ghost) Object.assign(ghost.style, { left: `${x - offsetX}px`, top: `${y - offsetY}px` });
      insertion = null;
      if (!marker) return;
      marker.style.display = inside ? "block" : "none";
      if (!inside) return;
      const boxes = rows.map(rect);
      const coordinate = horizontal ? x : y;
      const next = boxes.findIndex(
        (box) =>
          coordinate < (horizontal ? (box.left + box.right) / 2 : (box.top + box.bottom) / 2),
      );
      insertion = next < 0 ? rows.length : next;
      const box = boxes[insertion] ?? boxes[boxes.length - 1]!;
      const boundary = horizontal
        ? next < 0
          ? box.right
          : box.left
        : next < 0
          ? box.bottom
          : box.top;
      Object.assign(
        marker.style,
        horizontal
          ? {
              left: `${clamp(boundary, bounds.left, bounds.right) - 1}px`,
              top: `${bounds.top}px`,
              width: "2px",
              height: `${bounds.bottom - bounds.top}px`,
            }
          : {
              left: `${bounds.left}px`,
              top: `${clamp(boundary, bounds.top, bounds.bottom) - 1}px`,
              width: `${bounds.right - bounds.left}px`,
              height: "2px",
            },
      );
    }
    function advance(timestamp: number) {
      update(lastFrame === undefined ? 0 : timestamp - lastFrame);
      lastFrame = timestamp;
      if (ghost) frame = window.requestAnimationFrame(advance);
    }
    function activate() {
      const preview = handle.closest<HTMLElement>("[data-drag-preview]") ?? source;
      const box = preview.getBoundingClientRect();
      offsetX = event.clientX - box.left;
      offsetY = event.clientY - box.top;
      ghost = preview.cloneNode(true) as HTMLElement;
      ghost.classList.add("detail-drag-preview");
      ghost.setAttribute("aria-hidden", "true");
      ghost.inert = true;
      Object.assign(ghost.style, { width: `${box.width}px`, height: `${box.height}px` });
      marker = document.createElement("div");
      marker.className = "detail-drag-marker";
      marker.setAttribute("aria-hidden", "true");
      document.body.appendChild(ghost);
      document.body.appendChild(marker);
      draggedItems = items;
      draggedIndex = index;
      dragging.value = moved = true;
      frame = window.requestAnimationFrame(advance);
    }
    function finish(commit = false) {
      const valid = current();
      const to = insertion === null ? index : insertion > index ? insertion - 1 : insertion;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("keydown", onKeydown);
      window.removeEventListener("blur", onCancel);
      if (frame !== undefined) window.cancelAnimationFrame(frame);
      ghost?.remove();
      marker?.remove();
      ghost = marker = undefined;
      dragging.value = false;
      draggedItems = undefined;
      draggedIndex = -1;
      stop = undefined;
      if (commit && valid && moved && insertion !== null) reorder(items, index, to);
    }
    function onMove(move: PointerEvent) {
      if (move.pointerId !== event.pointerId) return;
      x = move.clientX;
      y = move.clientY;
      if (!current()) {
        finish();
        return;
      }
      if (!dragging.value && Math.abs(x - event.clientX) + Math.abs(y - event.clientY) < threshold)
        return;
      move.preventDefault();
      if (!dragging.value) activate();
      update();
    }
    function onUp(next: PointerEvent) {
      if (next.pointerId !== event.pointerId) return;
      x = next.clientX;
      y = next.clientY;
      if (dragging.value) update();
      if (stop) finish(true);
    }
    function onCancel(cancel: Event) {
      if (cancel.type === "blur" || (cancel as PointerEvent).pointerId === event.pointerId)
        finish();
    }
    function onKeydown(key: KeyboardEvent) {
      if (key.key === "Escape") {
        key.preventDefault();
        finish();
      }
    }
    stop = () => finish();
    window.addEventListener("pointermove", onMove, { passive: false });
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("keydown", onKeydown);
    window.addEventListener("blur", onCancel);
  }
  const resetClick = () => {
    moved = false;
  };
  function suppressClick(event: MouseEvent): void {
    if (!moved || event.detail === 0) return;
    moved = false;
    event.preventDefault();
    event.stopPropagation();
  }
  const cancelDrag = () => stop?.();
  onBeforeUnmount(cancelDrag);
  return { dragging, isDragSource, startDrag, suppressClick, resetClick, cancelDrag };
}
