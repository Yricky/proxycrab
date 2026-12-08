import { reactive } from "vue";
import { defaultDetailTabs, parseDetailTabs, type DetailTab } from "../utils/detail-layout";

const STORAGE_KEY = "proxycrab.detailLayout";
function decode(value: string | null): DetailTab[] | null {
  if (value === null) return defaultDetailTabs();
  try {
    const saved = JSON.parse(value);
    return saved?.version === 1 ? parseDetailTabs(saved.tabs) : null;
  } catch {
    return null;
  }
}
function initialTabs(): DetailTab[] {
  try {
    return decode(localStorage.getItem(STORAGE_KEY)) ?? defaultDetailTabs();
  } catch {
    return defaultDetailTabs();
  }
}

export const detailLayoutStore = reactive({
  tabs: initialTabs(),
  save(tabs: DetailTab[]): void {
    const parsed = parseDetailTabs(tabs);
    if (!parsed) throw new Error("Invalid detail layout");
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ version: 1, tabs: parsed }));
    this.tabs = parsed;
  },
  persistWeights(): void {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ version: 1, tabs: this.tabs }));
  },
});

// Other browser tabs of the same origin share configuration, never computed values.
if (typeof window !== "undefined")
  window.addEventListener("storage", (event) => {
    if (event.key !== STORAGE_KEY) return;
    const tabs = decode(event.newValue);
    if (tabs) detailLayoutStore.tabs = tabs;
  });
