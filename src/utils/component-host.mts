// Minimal Vue host for mounted component tests without DOM/Monaco workers.
import { compile, createRenderer, h, nextTick, ssrContextKey, type Component } from "vue";
import { parse, compileScript } from "vue/compiler-sfc";
import { readFileSync } from "node:fs";

export interface HostNode {
  children: HostNode[];
  props: Record<string, any>;
  parent?: HostNode;
  text?: string;
  tag?: string;
  tagName?: string;
  addEventListener: (type: string, handler: unknown) => void;
  dispatchEvent: (event: Event) => boolean;
  getRootNode: () => object;
}
const node = (tag?: string): HostNode => {
  const props: Record<string, any> = {};
  return {
    children: [],
    props,
    tag,
    tagName: tag?.toUpperCase(),
    addEventListener: (type, handler) => {
      props[`event:${type}`] = handler;
    },
    dispatchEvent: () => true,
    getRootNode: () => ({}),
  };
};
const renderer = createRenderer<HostNode, HostNode>({
  createElement: node,
  createText: (text) => ({ ...node(), text }),
  createComment: () => node(),
  setText: (n, text) => {
    n.text = text;
  },
  setElementText: (n, text) => {
    n.text = text;
  },
  parentNode: (n) => n.parent ?? null,
  nextSibling: (n) => {
    const siblings = n.parent?.children ?? [];
    return siblings[siblings.indexOf(n) + 1] ?? null;
  },
  patchProp: (n, key, _old, value) => {
    n.props[key] = value;
  },
  insert: (n, parent, anchor) => {
    if (n.parent) n.parent.children.splice(n.parent.children.indexOf(n), 1);
    n.parent = parent;
    const index = anchor ? parent.children.indexOf(anchor) : -1;
    parent.children.splice(index < 0 ? parent.children.length : index, 0, n);
  },
  remove: (n) => {
    if (n.parent) n.parent.children.splice(n.parent.children.indexOf(n), 1);
  },
});
export function compileHostComponent(component: Component, url: URL): void {
  const { descriptor } = parse(readFileSync(url, "utf8"));
  const script = compileScript(descriptor, { id: url.pathname });
  (component as any).render = compile(descriptor.template!.content, {
    bindingMetadata: script.bindings,
    prefixIdentifiers: true,
  });
}
export async function flushHost(): Promise<void> {
  await nextTick();
  await Promise.resolve();
  await nextTick();
}
export async function mountHost(component: Component, props: Record<string, unknown> = {}) {
  let view: any;
  const app = renderer.createApp({ render: () => h(component, props) });
  app.provide(ssrContextKey, {});
  app.mixin({
    created() {
      if (this.$options === component || this.$options.__name === (component as any).__name)
        view = this.$.setupState;
    },
  });
  const root = node("root");
  app.mount(root);
  await flushHost();
  return { app, root, view };
}
export function hostNodes(root: HostNode): HostNode[] {
  return [root, ...root.children.flatMap(hostNodes)];
}
export function hostText(root: HostNode): string {
  return [root.text ?? "", ...root.children.map(hostText)].join("");
}
