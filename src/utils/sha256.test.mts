import { expect, test } from "vitest";
import { sha256Hex } from "./sha256";

test("computes standard SHA-256 vectors", () => {
  expect(sha256Hex("")).toBe("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
  expect(sha256Hex("abc")).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  expect(sha256Hex("中文")).toBe(
    "72726d8818f693066ceb69afa364218b692e62ea92b385782363780f47529c21",
  );
});
