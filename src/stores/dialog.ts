import { reactive } from "vue";
import { t } from "../i18n";

export interface ConfirmOptions {
  title: string;
  message: string;
  confirmText?: string;
  danger?: boolean;
}

export interface ChoiceOptions extends ConfirmOptions {
  secondaryText: string;
}

export type ChoiceResult = "confirm" | "secondary" | "cancel";

export interface MenuItem {
  label: string;
  title?: string;
  icon?: unknown;
  danger?: boolean;
  disabled?: boolean;
  dividerBefore?: boolean;
  action?: () => void;
  children?: MenuItem[];
}

interface ConfirmState extends ConfirmOptions {
  visible: boolean;
  secondaryText: string | null;
  resolve: ((result: ChoiceResult) => void) | null;
}

export const confirmState = reactive<ConfirmState>({
  visible: false,
  title: "",
  message: "",
  confirmText: t("确定"),
  danger: false,
  secondaryText: null,
  resolve: null,
});

export function confirmDialog(options: ConfirmOptions): Promise<boolean> {
  return openConfirm(options).then((result) => result === "confirm");
}

export function choiceDialog(options: ChoiceOptions): Promise<ChoiceResult> {
  return openConfirm(options);
}

function openConfirm(options: ConfirmOptions | ChoiceOptions): Promise<ChoiceResult> {
  return new Promise((resolve) => {
    confirmState.visible = true;
    confirmState.title = options.title;
    confirmState.message = options.message;
    confirmState.confirmText = options.confirmText ?? t("确定");
    confirmState.danger = options.danger ?? false;
    confirmState.secondaryText = "secondaryText" in options ? options.secondaryText : null;
    confirmState.resolve = resolve;
  });
}

export function settleConfirm(result: ChoiceResult): void {
  confirmState.visible = false;
  confirmState.resolve?.(result);
  confirmState.resolve = null;
  confirmState.secondaryText = null;
}

interface ContextMenuState {
  visible: boolean;
  x: number;
  y: number;
  items: MenuItem[];
  hint: string;
}

export const contextMenuState = reactive<ContextMenuState>({
  visible: false,
  x: 0,
  y: 0,
  items: [],
  hint: "",
});

function showContextMenu(x: number, y: number, items: MenuItem[], hint = ""): void {
  const width = 180;
  const height = Math.min(items.length * 32 + 12 + (hint ? 24 : 0), window.innerHeight - 16);
  contextMenuState.x = Math.max(8, Math.min(x, window.innerWidth - width - 8));
  contextMenuState.y = Math.max(8, Math.min(y, window.innerHeight - height - 8));
  contextMenuState.items = items;
  contextMenuState.hint = hint;
  contextMenuState.visible = true;
}

export function openContextMenu(event: MouseEvent, items: MenuItem[], hint = ""): void {
  event.preventDefault();
  event.stopPropagation();
  showContextMenu(event.clientX, event.clientY, items, hint);
}

export function openMenuAt(x: number, y: number, items: MenuItem[]): void {
  showContextMenu(x, y, items);
}

export function openDropdownMenu(anchor: HTMLElement, items: MenuItem[]): void {
  const rect = anchor.getBoundingClientRect();
  showContextMenu(rect.left, rect.bottom + 4, items);
}

export function closeContextMenu(): void {
  contextMenuState.visible = false;
}

/** 单元格完整内容弹层（展示完整内容）；由宿主全局渲染 CellContentPopup。 */
export const cellPopupState = reactive<{ visible: boolean; text: string; x: number; y: number }>({
  visible: false,
  text: "",
  x: 0,
  y: 0,
});

export function openCellPopup(text: string, x: number, y: number): void {
  cellPopupState.text = text;
  cellPopupState.x = x;
  cellPopupState.y = y;
  cellPopupState.visible = true;
}

export function closeCellPopup(): void {
  cellPopupState.visible = false;
}
