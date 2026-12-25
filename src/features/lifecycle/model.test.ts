import { describe, expect, it } from "vitest";
import {
  AppLifecycleErrorSchema,
  AppLifecycleStatusSchema,
  MainWindowVisibilitySchema,
} from "./model";

describe("application lifecycle native contracts", () => {
  it("parses lifecycle status and rejects unknown versions", () => {
    const status = {
      version: 1,
      launchAtLogin: "disabled",
      mainWindowVisible: true,
    };

    expect(AppLifecycleStatusSchema.parse(status)).toEqual(status);
    expect(
      AppLifecycleStatusSchema.safeParse({ ...status, version: 2 }).success,
    ).toBe(false);
  });

  it("validates window visibility events", () => {
    expect(
      MainWindowVisibilitySchema.parse({ version: 1, visible: false }),
    ).toEqual({
      version: 1,
      visible: false,
    });
    expect(
      MainWindowVisibilitySchema.safeParse({ version: 1, visible: "false" })
        .success,
    ).toBe(false);
  });

  it("accepts only the public lifecycle error contract", () => {
    expect(
      AppLifecycleErrorSchema.parse({
        version: 1,
        code: "launch_at_login_unavailable",
        message: "Please try again.",
      }),
    ).toEqual({
      version: 1,
      code: "launch_at_login_unavailable",
      message: "Please try again.",
    });
    expect(
      AppLifecycleErrorSchema.safeParse({
        version: 1,
        code: "native_details",
        message: "Sensitive",
      }).success,
    ).toBe(false);
  });
});
