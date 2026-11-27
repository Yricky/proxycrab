import { expect, test } from "vitest";
import { decodeBase64, encodeBase64 } from "./base64";

const encoder = new TextEncoder();

test("UTF-8 text round trips in standard Base64", () => {
  const bytes = encoder.encode("你好，ProxyCrab 👋");
  const encoded = encodeBase64(bytes, "standard");
  expect(decodeBase64(encoded)).toEqual({ bytes, mode: "standard" });
});

test.each(["SGVsbG8", " SGVs\nbG8=\t", "SGVsbG8="])(
  "decodes standard Base64 with optional padding and whitespace: %j",
  (input) => {
    expect(decodeBase64(input)).toEqual({ bytes: encoder.encode("Hello"), mode: "standard" });
  },
);

test.each(["-_8", "- _8=\n"])("detects URL-safe binary input: %j", (input) => {
  expect(decodeBase64(input)).toEqual({ bytes: new Uint8Array([251, 255]), mode: "urlsafe" });
});

test("binary bytes round trip without UTF-8 conversion in both modes", () => {
  const bytes = Uint8Array.from({ length: 256 }, (_, i) => i);
  for (const mode of ["standard", "urlsafe"] as const) {
    expect(decodeBase64(encodeBase64(bytes, mode)).bytes).toEqual(bytes);
  }
  expect(encodeBase64(new Uint8Array([251, 255]), "standard")).toBe("+/8=");
  expect(encodeBase64(new Uint8Array([251, 255]), "urlsafe")).toBe("-_8");
});

test.each(["a", "a===", "SGVsbG8==", "a=b=", "%%%", "SGVsbG8!", "你好"])(
  "rejects malformed Base64: %j",
  (input) => expect(() => decodeBase64(input)).toThrow(),
);

test("empty input decodes to empty bytes and decoding is not recursive", () => {
  expect(decodeBase64(" \n").bytes).toEqual(new Uint8Array());
  expect(new TextDecoder().decode(decodeBase64("U0dWc2JHOD0=").bytes)).toBe("SGVsbG8=");
});
