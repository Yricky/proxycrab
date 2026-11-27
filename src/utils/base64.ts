export type Base64Mode = "standard" | "urlsafe";
export type Base64Prefill = { text: string; action: "encode" | "decode" };

export function encodeBase64(bytes: Uint8Array, mode: Base64Mode): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  const encoded = btoa(binary);
  return mode === "urlsafe"
    ? encoded.replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "")
    : encoded;
}

/** Decode one layer, accepting either alphabet, whitespace and omitted padding. */
export function decodeBase64(text: string): { bytes: Uint8Array; mode: Base64Mode } {
  const compact = text.replace(/\s/g, "");
  const mode = /[-_]/.test(compact) ? "urlsafe" : "standard";
  const normalized = compact.replace(/-/g, "+").replace(/_/g, "/");
  const binary = atob(normalized);
  return { bytes: Uint8Array.from(binary, (ch) => ch.charCodeAt(0)), mode };
}
