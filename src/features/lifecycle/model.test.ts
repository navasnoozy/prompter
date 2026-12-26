import { describe, expect, it } from "vitest";
import {
  AppLifecycleErrorSchema,
  AppLifecycleStatusSchema,
  MainWindowShownSchema,
} from "./model";

describe("application lifecycle native contracts", () => {
  it("parses lifecycle status and rejects unknown versions", () => {
    const status = {
      version: 2,
      launchAtLogin: "disabled",
      mainWindowShown: true,
    };

    expect(AppLifecycleStatusSchema.parse(status)).toEqual(status);
    expect(
      AppLifecycleStatusSchema.safeParse({ ...status, version: 1 }).success,
    ).toBe(false);
  });

  it("validates the event that the window was shown", () => {
    expect(MainWindowShownSchema.parse({ version: 2 })).toEqual({ version: 2 });
    expect(MainWindowShownSchema.safeParse({ version: 1 }).success).toBe(false);
  });

  it("accepts only the public lifecycle error contract", () => {
    expect(
      AppLifecycleErrorSchema.parse({
        version: 2,
        code: "launch_at_login_unavailable",
        message: "Please try again.",
      }),
    ).toEqual({
      version: 2,
      code: "launch_at_login_unavailable",
      message: "Please try again.",
    });
    expect(
      AppLifecycleErrorSchema.safeParse({
        version: 2,
        code: "native_details",
        message: "Sensitive",
      }).success,
    ).toBe(false);
  });
});
