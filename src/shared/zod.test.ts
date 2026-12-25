import { afterEach, expect, it, vi } from "vitest";

afterEach(() => vi.unstubAllGlobals());

it("never builds code from text, which the content policy forbids", async () => {
  const createFunction = vi.fn();
  vi.stubGlobal("Function", createFunction);

  const { z } = await import("./zod");
  const schema = z.object({ name: z.string() });

  expect(schema.parse({ name: "Shorten" })).toEqual({ name: "Shorten" });
  expect(createFunction).not.toHaveBeenCalled();
});
