// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { settingsGateway } from "../../shared/settingsGateway";
import { NewChatSettings } from "./NewChatSettings";
import { initializeProviderStore, useProviderStore } from "./store";

vi.mock("../../shared/settingsGateway", async (importOriginal) => {
  const original =
    await importOriginal<typeof import("../../shared/settingsGateway")>();
  return {
    ...original,
    settingsGateway: {
      load: vi.fn(),
      write: vi.fn().mockResolvedValue(true),
      writeMany: vi.fn().mockResolvedValue(true),
    },
  };
});

const CHATGPT_NEW_CHAT =
  '<a class="__menu-item" data-sidebar-item="true" data-testid="create-new-chat-button" href="/">' +
  "<div>New chat</div><kbd>⇧⌘O</kbd></a>";

/** The part of the settings that belongs to one provider. */
function settingsOf(provider: "ChatGPT" | "Gemini") {
  const region = within(
    screen.getByRole("region", { name: `${provider} new chat` }),
  );
  return {
    click: (name: string) =>
      fireEvent.click(region.getByRole("button", { name })),
    fill: (label: string, value: string) =>
      fireEvent.change(region.getByLabelText(label), { target: { value } }),
  };
}

function openAdvanced(): void {
  fireEvent.click(
    screen.getByText("Advanced — set the address and the button yourself"),
  );
}

describe("NewChatSettings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(settingsGateway.write).mockResolvedValue(true);
    initializeProviderStore("chatgpt", "auto", {});
  });

  afterEach(() => {
    cleanup();
  });

  it("saves the chosen mode durably", () => {
    render(<NewChatSettings />);

    fireEvent.change(screen.getByLabelText("How Prompter starts it"), {
      target: { value: "url" },
    });

    expect(useProviderStore.getState().newChatMode).toBe("url");
    expect(settingsGateway.write).toHaveBeenCalledWith("newChatMode", "url");
  });

  it("hides the per-provider fields when the reset is switched off", () => {
    render(<NewChatSettings />);

    fireEvent.change(screen.getByLabelText("How Prompter starts it"), {
      target: { value: "off" },
    });

    expect(screen.queryByText(/Advanced/)).toBeNull();
  });

  it("refuses an address that would leave the provider", () => {
    render(<NewChatSettings />);
    openAdvanced();

    const chatgpt = settingsOf("ChatGPT");
    chatgpt.fill("New chat address", "https://evil.invalid/new");
    chatgpt.click("Save address");

    expect(screen.getByRole("alert").textContent).toContain("chatgpt.com");
    expect(useProviderStore.getState().newChatOverrides.chatgpt).toBeUndefined();
    expect(settingsGateway.writeMany).not.toHaveBeenCalled();
  });

  it("saves a same-origin address", () => {
    render(<NewChatSettings />);
    openAdvanced();

    const chatgpt = settingsOf("ChatGPT");
    chatgpt.fill("New chat address", "https://chatgpt.com/new");
    chatgpt.click("Save address");

    expect(useProviderStore.getState().newChatOverrides.chatgpt).toEqual({
      url: "https://chatgpt.com/new",
    });
    expect(settingsGateway.writeMany).toHaveBeenCalledWith({
      newChatOverrides: { chatgpt: { url: "https://chatgpt.com/new" } },
    });
  });

  it("keeps what it could not read in every save", () => {
    const original = { gemini: "from a newer Prompter" };
    initializeProviderStore("chatgpt", "auto", {}, [original]);
    render(<NewChatSettings />);
    openAdvanced();

    const chatgpt = settingsOf("ChatGPT");
    chatgpt.fill("New chat address", "https://chatgpt.com/new");
    chatgpt.click("Save address");
    chatgpt.click("Use the built-in address");

    expect(vi.mocked(settingsGateway.writeMany).mock.calls).toEqual([
      [
        {
          newChatOverrides: { chatgpt: { url: "https://chatgpt.com/new" } },
          unreadableNewChatOverrides: [original],
        },
      ],
      [{ newChatOverrides: {}, unreadableNewChatOverrides: [original] }],
    ]);
  });

  it("turns a pasted element into signals and reports what it found", () => {
    render(<NewChatSettings />);
    openAdvanced();

    const chatgpt = settingsOf("ChatGPT");
    chatgpt.fill("New chat button", CHATGPT_NEW_CHAT);
    chatgpt.click("Save button");

    expect(useProviderStore.getState().newChatOverrides.chatgpt?.matcher)
      .toEqual({
        testId: "create-new-chat-button",
        label: "New chat",
        href: "/",
        attributes: [{ name: "data-sidebar-item", value: "true" }],
      });
    const status = screen.getByRole("status").textContent ?? "";
    expect(status).toContain("create-new-chat-button");
    expect(status).toContain("New chat");
  });

  it("explains a paste it cannot use and changes nothing", () => {
    render(<NewChatSettings />);
    openAdvanced();

    const chatgpt = settingsOf("ChatGPT");
    chatgpt.fill("New chat button", "New chat");
    chatgpt.click("Save button");

    expect(screen.getByRole("alert").textContent).toBeTruthy();
    expect(useProviderStore.getState().newChatOverrides.chatgpt).toBeUndefined();
  });

  it("keeps the address when only the button description is cleared", () => {
    initializeProviderStore("chatgpt", "auto", {
      chatgpt: {
        url: "https://chatgpt.com/new",
        matcher: { testId: "create-new-chat-button" },
      },
    });
    render(<NewChatSettings />);
    openAdvanced();

    settingsOf("ChatGPT").click("Use the built-in button");

    expect(useProviderStore.getState().newChatOverrides.chatgpt).toEqual({
      url: "https://chatgpt.com/new",
    });
  });

  it("drops the provider entirely once both overrides are cleared", () => {
    initializeProviderStore("chatgpt", "auto", {
      chatgpt: { url: "https://chatgpt.com/new" },
    });
    render(<NewChatSettings />);
    openAdvanced();

    settingsOf("ChatGPT").click("Use the built-in address");

    expect(useProviderStore.getState().newChatOverrides).toEqual({});
  });

  it("edits each provider independently", () => {
    render(<NewChatSettings />);
    openAdvanced();

    const gemini = settingsOf("Gemini");
    gemini.fill("New chat address", "https://gemini.google.com/u/1/app/new");
    gemini.click("Save address");

    expect(useProviderStore.getState().newChatOverrides).toEqual({
      gemini: { url: "https://gemini.google.com/u/1/app/new" },
    });
  });
});
