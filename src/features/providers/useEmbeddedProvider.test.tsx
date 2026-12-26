// @vitest-environment jsdom
import { act, cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { closeDialog, openDialog, type Dialog } from "../../shared/dialog";
import { publishNotice, useNoticeStore } from "../../shared/notices";
import { useLifecycleStore } from "../lifecycle/store";
import { providerGateway } from "./gateway";
import type { Provider } from "./model";
import { placePrompt } from "./placement";
import { initializeProviderStore, useProviderStore } from "./store";
import { useEmbeddedProvider } from "./useEmbeddedProvider";

vi.mock("./gateway", async (importOriginal) => {
  const original = await importOriginal<typeof import("./gateway")>();
  return {
    ...original,
    providerGateway: {
      ...original.providerGateway,
      show: vi.fn(),
      resize: vi.fn(),
      setVisibility: vi.fn(),
      placePrompt: vi.fn(),
    },
  };
});

function Harness() {
  const { hostRef } = useEmbeddedProvider();
  return <div ref={hostRef} />;
}

/** jsdom has no layout, so a test says when an element changed its size. */
class FakeResizeObserver {
  static readonly active = new Set<FakeResizeObserver>();
  private readonly observed = new Set<Element>();

  constructor(private readonly report: () => void) {}

  observe(element: Element) {
    this.observed.add(element);
    FakeResizeObserver.active.add(this);
  }

  disconnect() {
    FakeResizeObserver.active.delete(this);
  }

  static changeSizeOf(element: Element | null) {
    for (const observer of this.active) {
      if (element && observer.observed.has(element)) observer.report();
    }
  }
}

/** The room for the pane that every element claims to be. */
function setRoom(left: number, top: number, width: number, height: number) {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
    new DOMRect(left, top, width, height),
  );
}

function setPageSize(width: number, height: number) {
  vi.stubGlobal("innerWidth", width);
  vi.stubGlobal("innerHeight", height);
}

function setProvider(provider: Provider) {
  useProviderStore.setState({ provider, panelOpen: false });
}

function setWindowVisible(mainWindowVisible: boolean) {
  useLifecycleStore.setState({
    status: { version: 1, launchAtLogin: "disabled", mainWindowVisible },
  });
}

/** Makes the pane take its time. Returns what opens it, or refuses it. */
function delayPane() {
  let finish: (refusal?: Error) => void = () => {};
  vi.mocked(providerGateway.show).mockReturnValue(
    new Promise((resolve, reject) => {
      finish = (refusal) => (refusal ? reject(refusal) : resolve());
    }),
  );
  return (refusal?: Error) =>
    act(async () => {
      finish(refusal);
      await Promise.resolve();
    });
}

/** Holds back the answer to the next call that shows or hides the pane. */
function delayVisibility() {
  let answer = () => {};
  vi.mocked(providerGateway.setVisibility).mockReturnValueOnce(
    new Promise((resolve) => {
      answer = resolve;
    }),
  );
  return () =>
    act(async () => {
      answer();
      await Promise.resolve();
    });
}

/** What can come between a request for the pane and the next one. */
const DETOURS: [string, () => void, () => void][] = [
  ["a dialog", () => openDialog({ kind: "settings" }), closeDialog],
  [
    "closing the window",
    () => setWindowVisible(false),
    () => setWindowVisible(true),
  ],
  [
    "another provider",
    () => setProvider("gemini"),
    () => setProvider("chatgpt"),
  ],
];

function paneIsOpen() {
  return useProviderStore.getState().panelOpen;
}

function message() {
  return useNoticeStore.getState().notice.message;
}

describe("useEmbeddedProvider", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(providerGateway.show).mockResolvedValue(undefined);
    vi.mocked(providerGateway.resize).mockResolvedValue(undefined);
    vi.mocked(providerGateway.setVisibility).mockResolvedValue(undefined);
    vi.mocked(providerGateway.placePrompt).mockResolvedValue(undefined);
    setPageSize(1380, 850);
    setRoom(283, 13, 1084, 673);
    FakeResizeObserver.active.clear();
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    // An occluded or tray-hidden window stops being served animation frames.
    // Every test here runs under that condition, because placement must not
    // depend on a callback the platform is free to withhold.
    vi.stubGlobal(
      "requestAnimationFrame",
      vi.fn(() => 1),
    );
    vi.stubGlobal("cancelAnimationFrame", vi.fn());
    setWindowVisible(true);
    closeDialog();
    useNoticeStore.setState({
      notice: { id: 0, kind: "info", message: "Ready" },
    });
    initializeProviderStore("chatgpt", "off", {});
    useProviderStore.setState({ panelOpen: false, placementBridgeReady: true });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("leaves the pane alone until it knows whether the window is shown", async () => {
    useLifecycleStore.setState({ status: null });
    render(<Harness />);
    expect(providerGateway.show).not.toHaveBeenCalled();
    expect(providerGateway.setVisibility).not.toHaveBeenCalled();

    act(() => setWindowVisible(true));
    await waitFor(() => expect(paneIsOpen()).toBe(true));
  });

  it.each<Dialog>([
    { kind: "settings" },
    { kind: "instructionEditor", instructionId: null },
  ])("hides the pane while the dialog $kind is open", async (dialog) => {
    render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));

    act(() => openDialog(dialog));
    expect(providerGateway.setVisibility).toHaveBeenLastCalledWith(
      "chatgpt",
      false,
    );
    expect(paneIsOpen()).toBe(false);

    act(closeDialog);
    await waitFor(() =>
      expect(providerGateway.setVisibility).toHaveBeenLastCalledWith(
        "chatgpt",
        true,
      ),
    );
  });

  it("shows no pane while the window is hidden", async () => {
    setWindowVisible(false);
    render(<Harness />);
    expect(providerGateway.show).not.toHaveBeenCalled();

    act(() => setWindowVisible(true));
    await waitFor(() => expect(paneIsOpen()).toBe(true));

    act(() => setWindowVisible(false));
    expect(providerGateway.setVisibility).toHaveBeenLastCalledWith(
      "chatgpt",
      false,
    );
  });

  it("keeps the pane hidden when a dialog opens while it is being created", async () => {
    const finishPane = delayPane();
    render(<Harness />);

    act(() => openDialog({ kind: "settings" }));
    await finishPane();

    expect(providerGateway.setVisibility).not.toHaveBeenCalledWith(
      "chatgpt",
      true,
    );
    expect(paneIsOpen()).toBe(false);
  });

  it("does not bring back a provider that was left while its pane was being created", async () => {
    const finishChatGpt = delayPane();
    render(<Harness />);
    const finishGemini = delayPane();
    act(() => setProvider("gemini"));

    await finishChatGpt();

    expect(providerGateway.setVisibility).not.toHaveBeenCalledWith(
      "chatgpt",
      true,
    );
    expect(paneIsOpen()).toBe(false);
    await finishGemini();
    expect(paneIsOpen()).toBe(true);
  });

  it("hides the pane again when a dialog opens while it is being shown", async () => {
    const finishShowing = delayVisibility();
    render(<Harness />);
    await waitFor(() =>
      expect(providerGateway.setVisibility).toHaveBeenCalledWith(
        "chatgpt",
        true,
      ),
    );

    act(() => openDialog({ kind: "settings" }));
    await finishShowing();

    // Natively, the call that shows the pane may have run after the other one.
    expect(providerGateway.setVisibility).toHaveBeenLastCalledWith(
      "chatgpt",
      false,
    );
    expect(paneIsOpen()).toBe(false);
  });

  it.each(DETOURS)("shows the pane again when the call for %s ends last", async (_, away, back) => {
    render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    vi.mocked(providerGateway.setVisibility).mockClear();
    const finishAway = delayVisibility();
    act(away);
    await waitFor(() =>
      expect(providerGateway.setVisibility).toHaveBeenCalled(),
    );
    act(back);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    vi.mocked(providerGateway.setVisibility).mockClear();

    await finishAway();

    expect(providerGateway.setVisibility).toHaveBeenLastCalledWith(
      "chatgpt",
      true,
    );
  });

  it("says when the pane could not be hidden", async () => {
    render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    vi.mocked(providerGateway.setVisibility).mockRejectedValueOnce(
      new Error("Could not hide the browser."),
    );

    act(() => openDialog({ kind: "settings" }));

    await waitFor(() => expect(message()).toBe("Could not hide the browser."));
  });

  it("ends a placement when a dialog hides the pane", async () => {
    render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    const placed = placePrompt({ beforeText: "", text: "Text", afterText: "" });
    await waitFor(() =>
      expect(providerGateway.placePrompt).toHaveBeenCalledOnce(),
    );

    act(() => openDialog({ kind: "settings" }));
    await placed;

    expect(useProviderStore.getState().isPlacing).toBe(false);
  });

  it("hides the pane when the interface breaks", async () => {
    const view = render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));

    // React takes everything down that is inside the error boundary.
    view.unmount();

    expect(providerGateway.setVisibility).toHaveBeenLastCalledWith(
      "chatgpt",
      false,
    );
  });

  it("keeps the pane hidden when the interface breaks while it is being created", async () => {
    const finishPane = delayPane();
    const view = render(<Harness />);

    view.unmount();
    await finishPane();

    expect(providerGateway.setVisibility).not.toHaveBeenCalledWith(
      "chatgpt",
      true,
    );
  });

  it("reports how far the room for the pane is from the edges of the page", async () => {
    const view = render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    expect(providerGateway.show).toHaveBeenCalledWith("chatgpt");
    expect(providerGateway.resize).toHaveBeenCalledBefore(
      vi.mocked(providerGateway.show),
    );
    expect(providerGateway.resize).toHaveBeenLastCalledWith("chatgpt", {
      left: 283,
      top: 13,
      right: 13,
      bottom: 164,
    });

    setRoom(283, 75, 1084, 611);
    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);

    await waitFor(() =>
      expect(providerGateway.resize).toHaveBeenCalledWith("chatgpt", {
        left: 283,
        top: 75,
        right: 13,
        bottom: 164,
      }),
    );
    view.unmount();
    expect(FakeResizeObserver.active.size).toBe(0);
  });

  it("reports a layout that changes while the pane is being created", async () => {
    const finishPane = delayPane();
    const view = render(<Harness />);

    setRoom(283, 75, 1084, 611);
    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);

    await waitFor(() =>
      expect(providerGateway.resize).toHaveBeenCalledWith("chatgpt", {
        left: 283,
        top: 75,
        right: 13,
        bottom: 164,
      }),
    );
    await finishPane();
    expect(paneIsOpen()).toBe(true);
  });

  it("asks again with the next layout after one was refused", async () => {
    vi.mocked(providerGateway.show).mockRejectedValueOnce(
      new Error("Not ready yet."),
    );
    const view = render(<Harness />);
    await waitFor(() => expect(message()).toBe("Not ready yet."));
    expect(paneIsOpen()).toBe(false);

    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);

    await waitFor(() => expect(paneIsOpen()).toBe(true));
    expect(message()).toBe("Ready");
  });

  it("reports a layout that changes while it asks again, and asks only once", async () => {
    vi.mocked(providerGateway.show).mockRejectedValueOnce(
      new Error("Not ready yet."),
    );
    const view = render(<Harness />);
    await waitFor(() => expect(message()).toBe("Not ready yet."));
    const finishPane = delayPane();
    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);
    await waitFor(() => expect(providerGateway.show).toHaveBeenCalledTimes(2));

    setRoom(283, 75, 1084, 611);
    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);

    await waitFor(() =>
      expect(providerGateway.resize).toHaveBeenLastCalledWith("chatgpt", {
        left: 283,
        top: 75,
        right: 13,
        bottom: 164,
      }),
    );
    expect(providerGateway.show).toHaveBeenCalledTimes(2);
    await finishPane();
    await waitFor(() => expect(paneIsOpen()).toBe(true));
  });

  it("does not ask again for the pane while a dialog is open", async () => {
    vi.mocked(providerGateway.show).mockRejectedValueOnce(
      new Error("Not ready yet."),
    );
    const view = render(<Harness />);
    await waitFor(() => expect(message()).toBe("Not ready yet."));
    vi.useFakeTimers();

    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);
    act(() => openDialog({ kind: "settings" }));
    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);
    window.dispatchEvent(new Event("resize"));
    vi.runAllTimers();

    expect(providerGateway.show).toHaveBeenCalledTimes(1);
  });

  it("notices that a prompt has opened the pane after it was refused", async () => {
    vi.mocked(providerGateway.show).mockRejectedValueOnce(
      new Error("Not ready yet."),
    );
    render(<Harness />);
    await waitFor(() => expect(message()).toBe("Not ready yet."));

    void placePrompt({ beforeText: "", text: "Text", afterText: "" });

    await waitFor(() => expect(paneIsOpen()).toBe(true));
    expect(message()).not.toBe("Not ready yet.");
  });

  it("leaves a newer message alone when the pane opens after a refusal", async () => {
    vi.mocked(providerGateway.show).mockRejectedValueOnce(
      new Error("Not ready yet."),
    );
    const view = render(<Harness />);
    await waitFor(() => expect(message()).toBe("Not ready yet."));
    act(() => void publishNotice("error", "The capture failed."));

    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);

    await waitFor(() => expect(paneIsOpen()).toBe(true));
    expect(message()).toBe("The capture failed.");
  });

  it.each(DETOURS)("takes its message back once the pane opens after %s", async (_, away, back) => {
    vi.mocked(providerGateway.show).mockRejectedValueOnce(
      new Error("Not ready yet."),
    );
    render(<Harness />);
    await waitFor(() => expect(message()).toBe("Not ready yet."));

    act(away);
    act(back);

    await waitFor(() => expect(paneIsOpen()).toBe(true));
    expect(message()).toBe("Ready");
  });

  it.each(DETOURS)("notices when a request from before %s opens the pane after all", async (_, away, back) => {
    const finishPane = delayPane();
    render(<Harness />);
    act(away);
    vi.mocked(providerGateway.show).mockRejectedValueOnce(
      new Error("Not ready yet."),
    );
    act(back);
    await waitFor(() => expect(message()).toBe("Not ready yet."));

    await finishPane();

    await waitFor(() => expect(paneIsOpen()).toBe(true));
    expect(message()).toBe("Ready");
  });

  it("says nothing when a pane that is no longer wanted is refused", async () => {
    const finishPane = delayPane();
    render(<Harness />);
    vi.mocked(providerGateway.show).mockResolvedValue(undefined);
    act(() => setProvider("gemini"));
    await waitFor(() => expect(paneIsOpen()).toBe(true));

    await finishPane(new Error("Not ready yet."));

    expect(message()).toBe("Ready");
  });

  it("takes the message about a refused layout back with the next one", async () => {
    const view = render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    vi.mocked(providerGateway.resize).mockRejectedValueOnce(
      new Error("Refused."),
    );
    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);
    await waitFor(() => expect(message()).toBe("Refused."));

    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);

    await waitFor(() => expect(message()).toBe("Ready"));
  });

  it("opens the pane as soon as there is room for it", async () => {
    setRoom(283, 13, 1084, 200);
    const view = render(<Harness />);

    setRoom(283, 13, 1084, 673);
    expect(providerGateway.show).not.toHaveBeenCalled();
    FakeResizeObserver.changeSizeOf(view.container.firstElementChild);

    await waitFor(() => expect(paneIsOpen()).toBe(true));
  });

  it("does not place a prompt while there is no room for the pane", async () => {
    setRoom(283, 13, 1084, 200);
    render(<Harness />);

    await placePrompt({ beforeText: "", text: "Text", afterText: "" });

    expect(message()).toBe("The embedded browser area is not ready yet.");
    expect(providerGateway.placePrompt).not.toHaveBeenCalled();
  });

  it("reports layout changes even when animation frames are never served", async () => {
    render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    vi.mocked(providerGateway.resize).mockClear();

    setPageSize(1024, 673);
    setRoom(283, 13, 728, 496);
    window.dispatchEvent(new Event("resize"));

    await waitFor(() =>
      expect(providerGateway.resize).toHaveBeenCalledWith("chatgpt", {
        left: 283,
        top: 13,
        right: 13,
        bottom: 164,
      }),
    );
    expect(window.requestAnimationFrame).not.toHaveBeenCalled();
  });

  it("collapses a burst of layout notifications into one report, which comes soon", async () => {
    render(<Harness />);
    await waitFor(() => expect(paneIsOpen()).toBe(true));
    vi.mocked(providerGateway.resize).mockClear();
    vi.useFakeTimers();

    for (let frame = 0; frame < 20; frame += 1) {
      window.dispatchEvent(new Event("resize"));
    }
    vi.advanceTimersByTime(50);

    expect(providerGateway.resize).toHaveBeenCalledTimes(1);
  });
});
