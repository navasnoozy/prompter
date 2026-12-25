// Random identifier for presets and prompt requests. Falls back to
// getRandomValues because crypto.randomUUID needs a newer WebKit than the
// oldest macOS Prompter supports.
export function createId(): string {
  if (typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }

  const bytes = crypto.getRandomValues(new Uint8Array(16)).map((byte, index) => {
    if (index === 6) return (byte & 0x0f) | 0x40; // UUID version 4
    if (index === 8) return (byte & 0x3f) | 0x80; // the variant of RFC 4122
    return byte;
  });
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0"));
  return [
    hex.slice(0, 4).join(""),
    hex.slice(4, 6).join(""),
    hex.slice(6, 8).join(""),
    hex.slice(8, 10).join(""),
    hex.slice(10).join(""),
  ].join("-");
}
