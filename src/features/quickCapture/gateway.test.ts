import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  normalizeQuickCaptureError,
  QUICK_CAPTURE_COMMANDS,
  QUICK_CAPTURE_EVENTS,
  quickCaptureGateway,
  QuickCaptureProtocolError,
} from "./gateway";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const validStatus = {
  version: 3 as const,
  shortcut: {
    accelerator: "shift+super+KeyP",
    display: "⇧ ⌘ P",
  },
  registration: "registered" as const,
  permission: "granted" as const,
  accessibility: "granted" as const,
};

describe("Quick Capture gateway", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.mocked(listen).mockReset();
  });

  it("loads and validates backend-owned shortcut status", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(validStatus);

    await expect(quickCaptureGateway.getStatus()).resolves.toEqual(validStatus);
    expect(invoke).toHaveBeenCalledWith(
      QUICK_CAPTURE_COMMANDS.getStatus,
      undefined,
    );
  });

  it("rejects invalid native responses instead of trusting them", async () => {
    vi.mocked(invoke).mockResolvedValueOnce({ version: 99 });

    await expect(quickCaptureGateway.getStatus()).rejects.toBeInstanceOf(
      QuickCaptureProtocolError,
    );
  });

  it("lists every valid pending outcome without destructive acknowledgement", async () => {
    const outcome = {
      kind: "success",
      version: 3,
      requestId: "capture-4",
      text: "Captured",
      warnings: [],
      durationMs: 30,
    };
    vi.mocked(invoke).mockResolvedValueOnce([outcome]);

    await expect(quickCaptureGateway.listPendingOutcomes()).resolves.toEqual([
      outcome,
    ]);
    expect(invoke).toHaveBeenCalledWith(QUICK_CAPTURE_COMMANDS.listOutcomes);
  });

  it("sends the accelerator to the backend and validates the status it returns", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(validStatus);

    await expect(
      quickCaptureGateway.setShortcut("control+alt+KeyJ"),
    ).resolves.toEqual(validStatus);
    expect(invoke).toHaveBeenCalledWith(QUICK_CAPTURE_COMMANDS.setShortcut, {
      accelerator: "control+alt+KeyJ",
    });
  });

  it("rejects a shortcut change that answers with an unparseable status", async () => {
    vi.mocked(invoke).mockResolvedValueOnce({
      ...validStatus,
      shortcut: { accelerator: "", display: "" },
    });

    await expect(
      quickCaptureGateway.setShortcut("control+alt+KeyJ"),
    ).rejects.toBeInstanceOf(QuickCaptureProtocolError);
  });

  it("acknowledges only explicitly processed request ids", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(undefined);

    await quickCaptureGateway.acknowledgeOutcomes(["capture-4", "capture-5"]);

    expect(invoke).toHaveBeenCalledWith(
      QUICK_CAPTURE_COMMANDS.acknowledgeOutcomes,
      { requestIds: ["capture-4", "capture-5"] },
    );
  });

  it("subscribes to the exact event and ignores malformed notifications", async () => {
    let nativeHandler: ((event: { payload: unknown }) => void) | undefined;
    const unlisten = vi.fn();
    vi.mocked(listen).mockImplementationOnce((_event, handler) => {
      nativeHandler = handler as (event: { payload: unknown }) => void;
      return Promise.resolve(unlisten);
    });
    const handler = vi.fn();

    await expect(quickCaptureGateway.onReady(handler)).resolves.toBe(unlisten);
    expect(listen).toHaveBeenCalledWith(
      QUICK_CAPTURE_EVENTS.ready,
      expect.any(Function),
    );

    nativeHandler?.({ payload: { version: 1, requestId: "bad" } });
    nativeHandler?.({ payload: { version: 3, requestId: "capture-5" } });
    expect(handler).toHaveBeenCalledTimes(1);
  });

  it("shows only a stable safe message for unknown native errors", () => {
    expect(normalizeQuickCaptureError("sensitive internal details")).toEqual({
      version: 3,
      code: "internal",
      message: "Quick Capture could not finish. Please try again.",
    });
  });
});
