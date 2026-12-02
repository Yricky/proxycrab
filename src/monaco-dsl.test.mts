import { expect, test, vi } from "vitest";
import { registerFilterDsl } from "./monaco-dsl";
import type * as Monaco from "monaco-editor/editor/editor.api";

test("filter paths are highlighted as references, not comments", () => {
  const setMonarchTokensProvider = vi.fn();
  registerFilterDsl({
    languages: { register: vi.fn(), setMonarchTokensProvider },
  } as unknown as typeof Monaco);
  const language = setMonarchTokensProvider.mock.calls[0][1];
  expect(language.unicode).toBe(true);
  const rules = language.tokenizer.root;
  const rule = rules.find(([pattern]: [RegExp]) => pattern.test("#业务/check-id"));
  expect(rule[0].exec("#业务/check-id('arg')")?.[0]).toBe("#业务/check-id");
  expect(rule[1]).toBe("type.identifier");
  expect(rules.find(([pattern]: [RegExp]) => pattern.test("timestamp'"))[1]).toBe("keyword");
  expect(rules.find(([pattern]: [RegExp]) => pattern.test(">="))[1]).toBe("operator");
  expect(rules.find(([pattern]: [RegExp]) => pattern.test("20"))[1]).toBe("number");
});
