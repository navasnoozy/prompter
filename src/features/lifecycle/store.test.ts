import { beforeEach, describe, expect, it, vi } from "vitest";
import { useNoticeStore } from "../../shared/notices";
import { appLifecycleGateway } from "./gateway";
import type { AppLifecycleStatus } from "./model";
import { useLifecycleStore } from "./store";

vi.mock("./gateway", async (importOriginal) => {
  const original = await importOriginal<typeof import("./gateway")>();
  return {
    ...original,
    appLifecycleGateway: {
      getStatus: vi.fn(),
      setLaunchAtLogin: vi.fn(),
      openTextCursorSettings: vi.fn(),
      onMainWindowShown: vi.fn(),
    },
  };
});

const lifecycleStatus = (
  launchAtLogin: "enabled" | "disabled",
  mainWindowShown = true,
): AppLifecycleStatus => ({
  version: 2,
  launchAtLogin,
  mainWindowShown,
});

describe("application lifecycle store", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useLifecycleStore.setState({
      status: lifecycleStatus("disabled"),
      mainWindowShown: false,
      isUpdatingLaunchAtLogin: false,
    });
    useNoticeStore.setState({
      notice: { id: 0, kind: "info", message: "Ready" },
    });
  });

  it("ignores a refresh that predates a Launch at Login update", async () => {
    let resolveRefresh: (value: AppLifecycleStatus) => void = () => {};
    vi.mocked(appLifecycleGateway.getStatus).mockReturnValueOnce(
      new Promise((resolve) => {
        resolveRefresh = resolve;
      }),
    );
    vi.mocked(appLifecycleGateway.setLaunchAtLogin).mockResolvedValueOnce(
      lifecycleStatus("enabled"),
    );

    const refresh = useLifecycleStore.getState().refreshStatus();
    await useLifecycleStore.getState().setLaunchAtLogin(true);
    resolveRefresh(lifecycleStatus("disabled"));
    await refresh;

    expect(useLifecycleStore.getState().status).toEqual(
      lifecycleStatus("enabled"),
    );
  });

  it("says so when System Settings cannot be opened", async () => {
    vi.mocked(appLifecycleGateway.openTextCursorSettings).mockRejectedValueOnce(
      "private native error",
    );

    await useLifecycleStore.getState().openTextCursorSettings();

    expect(useNoticeStore.getState().notice).toMatchObject({
      kind: "error",
      message:
        "Prompter could not open System Settings. Please open it yourself.",
    });
  });

  it("learns from the first answer that the window has been shown", async () => {
    useLifecycleStore.setState({ status: null });
    vi.mocked(appLifecycleGateway.getStatus)
      .mockResolvedValueOnce(lifecycleStatus("disabled", false))
      .mockResolvedValueOnce(lifecycleStatus("disabled", true));

    await useLifecycleStore.getState().refreshStatus();
    expect(useLifecycleStore.getState().mainWindowShown).toBe(false);
    await useLifecycleStore.getState().refreshStatus();
    expect(useLifecycleStore.getState().mainWindowShown).toBe(true);
  });

  it.each([
    ["getStatus", () => useLifecycleStore.getState().refreshStatus()],
    ["setLaunchAtLogin", () => useLifecycleStore.getState().setLaunchAtLogin(true)],
  ] as const)(
    "remembers that the window was shown when %s gives an older answer",
    async (command, ask) => {
      let answer: (status: AppLifecycleStatus) => void = () => {};
      vi.mocked(appLifecycleGateway[command]).mockReturnValueOnce(
        new Promise((resolve) => {
          answer = resolve;
        }),
      );

      const asking = ask();
      useLifecycleStore.setState({ mainWindowShown: true });
      answer(lifecycleStatus("enabled", false));
      await asking;

      const { status, mainWindowShown } = useLifecycleStore.getState();
      expect(status?.launchAtLogin).toBe("enabled");
      expect(mainWindowShown).toBe(true);
    },
  );
});
