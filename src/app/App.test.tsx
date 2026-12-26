// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import contract from "../../contracts/ipc.json";
import { useLifecycleStore } from "../features/lifecycle/store";
import { useCaptureStore } from "../features/quickCapture/store";
import { closeDialog } from "../shared/dialog";
import { ErrorBoundary } from "../shared/ErrorBoundary";
import { publishNotice } from "../shared/notices";
import App from "./App";
import { bootstrapStores } from "./bootstrap";

type NativeEvent = keyof typeof contract.events;
type NativeCommand = keyof typeof contract.commands;
type Listener = (event: { payload: unknown }) => void;

type NativeSide = {
  calls: [command: string, args: unknown][];
  listeners: Map<string, Listener>;
  replies: Record<string, unknown>;
};

const native = vi.hoisted(
  (): NativeSide => ({ calls: [], listeners: new Map(), replies: {} }),
);

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args: unknown) => {
    native.calls.push([command, args]);
    return Promise.resolve(native.replies[command] ?? null);
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, listener: Listener) => {
    native.listeners.set(event, listener);
    return Promise.resolve(() => native.listeners.delete(event));
  },
}));

function reply(replies: Partial<Record<NativeCommand, unknown>>) {
  Object.assign(native.replies, replies);
}

function send(event: NativeEvent, payload: unknown = contract.events[event]) {
  return act(async () => {
    native.listeners.get(event)?.({ payload });
    await Promise.resolve();
  });
}

function argumentsOf(command: NativeCommand): unknown[] {
  return native.calls
    .filter(([called]) => called === command)
    .map(([, args]) => args);
}

async function start(startProblems: string[] = []) {
  render(
    <ErrorBoundary>
      <App startProblems={startProblems} />
    </ErrorBoundary>,
  );
  await vi.waitFor(() =>
    expect(argumentsOf("list_quick_capture_outcomes").length).toBeGreaterThan(1),
  );
}

const textBox = () => screen.getByLabelText<HTMLTextAreaElement>("Text to rewrite");
const statusBar = () => screen.getByRole("contentinfo").textContent;

// Answers and events are the examples that the native tests check as well.
describe("App", () => {
  beforeEach(() => {
    native.calls = [];
    native.listeners.clear();
    native.replies = {};
    reply({
      get_app_lifecycle_status: contract.replies.appLifecycleStatus,
      get_quick_capture_status: contract.replies.quickCaptureStatus,
      get_provider_navigation_state:
        contract.events["prompter://provider-navigation-state"],
      list_quick_capture_outcomes: [],
    });
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        disconnect() {}
      },
    );
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
      DOMRect.fromRect(contract.commands.show_provider_webview.bounds),
    );
    useCaptureStore.setState({ sourceText: "" });
    useLifecycleStore.setState({ status: null });
    closeDialog();
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("opens the provider page with the first render", async () => {
    await bootstrapStores();

    render(<App startProblems={[]} />);

    // Without waiting for an answer or for the first picture.
    expect(argumentsOf("show_provider_webview")).toEqual([
      contract.commands.show_provider_webview,
    ]);
    await vi.waitFor(() =>
      expect(argumentsOf("set_provider_visibility")).toEqual([
        contract.commands.set_provider_visibility,
      ]),
    );
  });

  it("opens the provider page only when the window appears", async () => {
    reply({
      get_app_lifecycle_status: {
        ...contract.replies.appLifecycleStatus,
        mainWindowVisible: false,
      },
    });
    await start();
    expect(argumentsOf("show_provider_webview")).toEqual([]);

    await send("prompter://main-window-visibility", {
      version: 1,
      visible: true,
    });

    expect(argumentsOf("show_provider_webview")).toEqual([
      contract.commands.show_provider_webview,
    ]);
  });

  it("puts a captured text into the text box and places it", async () => {
    const { captureSuccess } = contract.replies;
    await start();

    reply({ list_quick_capture_outcomes: [captureSuccess] });
    await send("prompter://quick-capture-ready");
    expect(textBox().value).toBe(captureSuccess.text);
    expect(argumentsOf("acknowledge_quick_capture_outcomes")).toEqual([
      contract.commands.acknowledge_quick_capture_outcomes,
    ]);

    await send("prompter://app-shortcut");
    const [request] = argumentsOf("place_prompt");
    expect(request).toMatchObject({
      provider: "chatgpt",
      composition: { text: captureSuccess.text },
    });

    const { requestId } = request as { requestId: string };
    await send("prompter://prompt-filled", {
      ...contract.events["prompter://prompt-filled"],
      requestId,
    });
    expect(statusBar()).toContain("Prompt ready in ChatGPT");
  });

  it("follows the provider page with its browser buttons", async () => {
    await start();
    expect(screen.queryByRole("button", { name: "Reload page" })).not.toBeNull();

    const navigation = contract.events["prompter://provider-navigation-state"];
    await send("prompter://provider-navigation-state", {
      ...navigation,
      revision: navigation.revision + 1,
      isLoading: true,
    });

    fireEvent.click(screen.getByRole("button", { name: "Stop loading page" }));
    expect(argumentsOf("control_provider_navigation")).toEqual([
      { ...contract.commands.control_provider_navigation, action: "stop" },
    ]);
  });

  it("shows problems of the start until they are closed", async () => {
    await start(["Your settings file was damaged."]);

    act(() => void publishNotice("success", "Text captured"));
    expect(statusBar()).toContain("Text captured");
    expect(screen.getByRole("alert").textContent).toBe(
      "Your settings file was damaged.",
    );

    fireEvent.click(screen.getByRole("button", { name: "Close message" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("takes the provider page off its message when the interface breaks", async () => {
    await start();
    await vi.waitFor(() =>
      expect(argumentsOf("set_provider_visibility").at(-1)).toEqual({
        provider: "chatgpt",
        visible: true,
      }),
    );

    // React reports the error, and the text box counts its characters.
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.spyOn(Number.prototype, "toLocaleString").mockImplementation(() => {
      throw new Error("Made up for this test");
    });
    fireEvent.change(textBox(), { target: { value: "Text" } });

    expect(screen.getByRole("alert").textContent).toContain(
      "Made up for this test",
    );
    expect(argumentsOf("set_provider_visibility").at(-1)).toEqual({
      provider: "chatgpt",
      visible: false,
    });
  });
});
