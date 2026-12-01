import { createSSRApp } from "vue";
import { renderToString } from "vue/server-renderer";
import { afterEach, expect, test } from "vitest";
import { contextMenuState } from "../stores/dialog";
import ContextMenu from "./ContextMenu.vue";
import ContextMenuList from "./ContextMenuList.vue";

afterEach(() => {
  contextMenuState.visible = false;
});

test("menu hint is non-interactive escaped text above the actions", async () => {
  const html = await renderToString(
    createSSRApp(ContextMenuList, {
      items: [{ label: "Copy" }],
      x: 10,
      y: 20,
      hint: "#42 · <script>long content</script>",
    }),
  );
  expect(html).toContain("ctx-hint");
  expect(html).toContain("#42 · &lt;script&gt;long content&lt;/script&gt;");
  expect(html.indexOf("ctx-hint")).toBeLessThan(html.indexOf("<button"));
  expect(html.match(/role="menuitem"/g)).toHaveLength(1);
  expect(html).not.toContain("title=");
});

test("menus without a hint keep the original action-only layout", async () => {
  const html = await renderToString(
    createSSRApp(ContextMenuList, {
      items: [{ label: "Copy" }],
      x: 10,
      y: 20,
    }),
  );
  expect(html).not.toContain("ctx-hint");
  expect(html.match(/role="menuitem"/g)).toHaveLength(1);
});

test("the global context menu forwards its hint to the root menu list", async () => {
  Object.assign(contextMenuState, { visible: true, items: [{ label: "Copy" }], hint: "#42 · GET" });
  const context: { teleports?: Record<string, string> } = {};
  await renderToString(createSSRApp(ContextMenu), context);
  expect(context.teleports?.body).toContain("#42 · GET");
});
