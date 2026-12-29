// @vitest-environment jsdom
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { compileFunction } from "node:vm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { parseNewChatElement } from "./newChat";

const FILL_PROMPT_FILE = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../../src-tauri/src/provider/fill_prompt.js",
);
const FILL_PROMPT_SOURCE = readFileSync(FILL_PROMPT_FILE, "utf8");

type NewChatInput = {
  selectors: string[];
  labels: string[];
  freshPaths: string[];
  matcher?: { label?: string };
};

type FillInput = {
  provider: string;
  requestId: string;
  displayName: string;
  selectors: string[];
  expectedHost: string;
  prompt: string;
  newChat?: NewChatInput;
};

type Fill = (input: FillInput) => Promise<void>;

function createFill() {
  // The file name makes a failure point to the line in the real script.
  const factory = compileFunction(
    `return (${FILL_PROMPT_SOURCE});`,
    ["window", "document"],
    { filename: FILL_PROMPT_FILE },
  ) as (window: unknown, document: Document) => Fill;
  const fakeWindow = {
    location: {
      href: "",
      protocol: "https:",
      hostname: "chatgpt.com",
      pathname: "/",
      port: "",
    },
    getSelection: () => window.getSelection(),
  } as Record<string, unknown> & {
    location: {
      href: string;
      protocol: string;
      hostname: string;
      pathname: string;
      port: string;
    };
    getSelection: () => Selection | null;
  };
  return { fill: factory(fakeWindow, document), fakeWindow };
}

function fillInput(overrides: Partial<FillInput>): FillInput {
  return {
    provider: "chatgpt",
    requestId: "req-1",
    displayName: "ChatGPT",
    selectors: ["textarea"],
    expectedHost: "chatgpt.com",
    prompt: "Prompt",
    ...overrides,
  };
}

function isDisplayed(element: Element | null): boolean {
  return (
    element === null ||
    (getComputedStyle(element).display !== "none" &&
      isDisplayed(element.parentElement))
  );
}

describe("fill_prompt script", () => {
  beforeEach(() => {
    // jsdom lays nothing out. As in a browser, only an element that is
    // displayed, with all its ancestors, has boxes.
    vi.spyOn(HTMLElement.prototype, "getClientRects").mockImplementation(
      function (this: HTMLElement) {
        const boxes = isDisplayed(this) ? [{ width: 320, height: 80 }] : [];
        return boxes as unknown as DOMRectList;
      },
    );
  });

  afterEach(() => {
    document.body.innerHTML = "";
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("sets a textarea value exactly and signals filled", async () => {
    const textarea = document.createElement("textarea");
    document.body.appendChild(textarea);
    const events: string[] = [];
    textarea.addEventListener("input", () => events.push("input"));
    const { fill, fakeWindow } = createFill();

    await fill(
      fillInput({ prompt: "Rewrite clearly\n\nOriginal text \"quoted\"" }),
    );

    expect(textarea.value).toBe("Rewrite clearly\n\nOriginal text \"quoted\"");
    expect(events).toContain("input");
    expect(fakeWindow.location.href).toContain("prompter://filled");
    expect(fakeWindow.location.href).toContain("requestId=req-1");
  });

  it("builds one paragraph per line for contenteditable editors", async () => {
    document.body.innerHTML = '<div id="editor" contenteditable="true"></div>';
    const editor = document.getElementById("editor") as HTMLElement;
    const { fill, fakeWindow } = createFill();

    await fill(
      fillInput({
        selectors: ["#editor"],
        prompt: "Rewrite clearly\n\nOriginal text",
      }),
    );

    const paragraphs = Array.from(editor.querySelectorAll("p"));
    expect(paragraphs.map((paragraph) => paragraph.innerHTML)).toEqual([
      "Rewrite clearly",
      "<br>",
      "Original text",
    ]);
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  it("replaces rich-editor insertion when it drops a blank line", async () => {
    document.body.innerHTML = '<div id="editor" contenteditable="true"></div>';
    const editor = document.getElementById("editor") as HTMLElement;
    // Simulate a rich editor: insertText succeeds but stores the paragraphs
    // as block nodes whose concatenated textContent has no newlines.
    const documentWithExec = document as Document & {
      execCommand: (command: string, ui: boolean, value: string) => boolean;
    };
    documentWithExec.execCommand = () => {
      editor.innerHTML = "<p>Rewrite clearly</p><p>Original text</p>";
      return true;
    };
    const { fill, fakeWindow } = createFill();

    try {
      await fill(
        fillInput({
          selectors: ["#editor"],
          prompt: "Rewrite clearly\n\nOriginal text",
        }),
      );
    } finally {
      delete (documentWithExec as { execCommand?: unknown }).execCommand;
    }

    expect(editor.querySelectorAll("p")).toHaveLength(3);
    expect(editor.querySelectorAll("p")[1]?.querySelector("br")).not.toBeNull();
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  it("signals an error when no editor appears before the deadline", async () => {
    vi.useFakeTimers();
    const { fill, fakeWindow } = createFill();

    const pending = fill(fillInput({ selectors: ["#missing"] }));
    await vi.advanceTimersByTimeAsync(9_000);
    await pending;

    expect(fakeWindow.location.href).toContain("prompter://error");
    expect(fakeWindow.location.href).toContain("requestId=req-1");
  });

  it("refuses to mutate an editor after navigation to another host", async () => {
    const textarea = document.createElement("textarea");
    document.body.appendChild(textarea);
    const { fill, fakeWindow } = createFill();
    fakeWindow.location.hostname = "evil.example";

    await fill(fillInput({ prompt: "Sensitive prompt" }));

    expect(textarea.value).toBe("");
    expect(fakeWindow.location.href).toContain("prompter://error");
    expect(fakeWindow.location.href).toContain("trusted+chat+page");
  });

  it("skips hidden, disabled, and read-only editor decoys", async () => {
    const hidden = document.createElement("textarea");
    hidden.style.display = "none";
    const disabled = document.createElement("textarea");
    disabled.disabled = true;
    const readOnly = document.createElement("textarea");
    readOnly.readOnly = true;
    const usable = document.createElement("textarea");
    document.body.append(hidden, disabled, readOnly, usable);
    const { fill, fakeWindow } = createFill();

    await fill(fillInput({ prompt: "Only the usable editor" }));

    expect(hidden.value).toBe("");
    expect(disabled.value).toBe("");
    expect(readOnly.value).toBe("");
    expect(usable.value).toBe("Only the usable editor");
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  it("fills an editor that takes clicks inside a container that does not", async () => {
    document.body.innerHTML = `
      <div style="pointer-events: none; visibility: hidden">
        <textarea id="decoy"></textarea>
        <div style="pointer-events: auto; visibility: visible">
          <textarea id="usable"></textarea>
        </div>
      </div>`;
    const { fill, fakeWindow } = createFill();

    await fill(fillInput({ prompt: "Prompt" }));

    const valueOf = (id: string) =>
      (document.getElementById(id) as HTMLTextAreaElement).value;
    expect(valueOf("decoy")).toBe("");
    expect(valueOf("usable")).toBe("Prompt");
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  it("writes into Quill's elements instead of the slow insertText", async () => {
    document.body.innerHTML =
      '<div class="ql-editor" contenteditable="true"><p>Old text</p></div>';
    const editor = document.querySelector<HTMLElement>(".ql-editor");
    const insertText = vi.fn(() => true);
    Object.assign(document, { execCommand: insertText });
    // Quill compares the text it knew with the text it sees, and that takes too
    // long unless one of them is empty.
    const seen = ["Old text"];
    const quill = new MutationObserver(() => {
      seen.push(editor?.textContent ?? "");
    });
    if (editor) quill.observe(editor, { childList: true });
    const { fill, fakeWindow } = createFill();

    try {
      await fill(
        fillInput({ selectors: [".ql-editor"], prompt: "Rewrite\r\n\r\nOriginal" }),
      );
    } finally {
      delete (document as { execCommand?: unknown }).execCommand;
      quill.disconnect();
    }

    expect(seen).toEqual(["Old text", "", "RewriteOriginal"]);
    expect(insertText).not.toHaveBeenCalled();
    expect(editor?.innerHTML).toBe("<p>Rewrite</p><p><br></p><p>Original</p>");
    const caret = window.getSelection();
    expect(caret?.isCollapsed && caret.anchorNode === editor).toBe(true);
    expect(caret?.anchorOffset).toBe(3);
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  describe("in a Lexical editor", () => {
    // What matters of Lexical 0.54: it learns of a new selection from an event,
    // takes a paste into its own model, writes that into the page later, and
    // undoes every other change to its elements.
    function lexicalEditor(oldText: string, accepts = (text: string) => text) {
      document.body.innerHTML =
        '<div id="editor" contenteditable="true" data-lexical-editor="true"></div>';
      const editor = document.getElementById("editor") as HTMLElement;
      let model = oldText;
      let everythingSelected = false;
      const render = () => {
        editor.innerHTML = "";
        for (const line of model.split("\n")) {
          const paragraph = document.createElement("p");
          if (line) paragraph.textContent = line;
          else {
            paragraph.innerHTML =
              '<br data-lexical-managed-linebreak="true">';
          }
          editor.append(paragraph);
        }
        observer.takeRecords();
      };
      const observer = new MutationObserver(render);
      observer.observe(editor, { childList: true, subtree: true });
      render();
      const onSelection = () => {
        everythingSelected =
          window.getSelection()?.toString().length === editor.textContent?.length;
      };
      document.addEventListener("selectionchange", onSelection);
      editor.addEventListener("paste", (event) => {
        const text = event.clipboardData?.getData(
          "text/plain",
        );
        model = accepts((everythingSelected ? "" : model) + text);
        setTimeout(render, 5);
      });
      return {
        editor,
        stop: () => {
          observer.disconnect();
          document.removeEventListener("selectionchange", onSelection);
        },
      };
    }

    beforeEach(() => {
      // jsdom has neither.
      vi.stubGlobal(
        "DataTransfer",
        class {
          private data = new Map<string, string>();
          setData = (type: string, value: string) => this.data.set(type, value);
          getData = (type: string) => this.data.get(type) ?? "";
        },
      );
      vi.stubGlobal(
        "ClipboardEvent",
        class extends Event {
          readonly clipboardData: unknown;
          constructor(type: string, init: ClipboardEventInit) {
            super(type, init);
            this.clipboardData = init.clipboardData;
          }
        },
      );
    });

    afterEach(() => vi.unstubAllGlobals());

    it("replaces the old text and keeps every line", async () => {
      const { editor, stop } = lexicalEditor("Old text");
      const { fill, fakeWindow } = createFill();

      await fill(
        fillInput({ selectors: ["#editor"], prompt: "Rewrite\n\nOriginal\n" }),
      );
      stop();

      expect(
        Array.from(editor.children, (line) => line.textContent),
      ).toEqual(["Rewrite", "", "Original", ""]);
      expect(fakeWindow.location.href).toContain("prompter://filled");
    });

    it("reports text that the editor changes, and leaves it alone", async () => {
      const { editor, stop } = lexicalEditor("", (text) => text.slice(0, 3));
      const { fill, fakeWindow } = createFill();

      await fill(fillInput({ selectors: ["#editor"], prompt: "Prompt" }));
      stop();

      expect(editor.textContent).toBe("Pro");
      expect(fakeWindow.location.href).toContain("editor_update_failed");
    });
  });

  it("replaces rich-editor content when insertion leaves extra text", async () => {
    document.body.innerHTML = '<div id="editor" contenteditable="true"></div>';
    const editor = document.getElementById("editor") as HTMLElement;
    const documentWithExec = document as Document & {
      execCommand: (command: string, ui: boolean, value: string) => boolean;
    };
    documentWithExec.execCommand = () => {
      editor.innerHTML = "<p>Prompt</p><p>Unwanted old text</p>";
      return true;
    };
    const { fill, fakeWindow } = createFill();

    try {
      await fill(fillInput({ selectors: ["#editor"], prompt: "Prompt" }));
    } finally {
      delete (documentWithExec as { execCommand?: unknown }).execCommand;
    }

    expect(editor.textContent).toBe("Prompt");
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  it("does not treat a deleted space as equivalent rich-editor content", async () => {
    document.body.innerHTML = '<div id="editor" contenteditable="true"></div>';
    const editor = document.getElementById("editor") as HTMLElement;
    const documentWithExec = document as Document & {
      execCommand: (command: string, ui: boolean, value: string) => boolean;
    };
    documentWithExec.execCommand = () => {
      editor.innerHTML = "<p>NewYork</p>";
      return true;
    };
    const { fill, fakeWindow } = createFill();

    try {
      await fill(fillInput({ selectors: ["#editor"], prompt: "New York" }));
    } finally {
      delete (documentWithExec as { execCommand?: unknown }).execCommand;
    }

    expect(editor.textContent).toBe("New York");
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  it("does not treat collapsed repeated spaces as equivalent rich-editor content", async () => {
    document.body.innerHTML = '<div id="editor" contenteditable="true"></div>';
    const editor = document.getElementById("editor") as HTMLElement;
    const documentWithExec = document as Document & {
      execCommand: (command: string, ui: boolean, value: string) => boolean;
    };
    documentWithExec.execCommand = () => {
      editor.innerHTML = "<p>New York</p>";
      return true;
    };
    const { fill, fakeWindow } = createFill();

    try {
      await fill(fillInput({ selectors: ["#editor"], prompt: "New  York" }));
    } finally {
      delete (documentWithExec as { execCommand?: unknown }).execCommand;
    }

    expect(editor.textContent).toBe("New  York");
    expect(fakeWindow.location.href).toContain("prompter://filled");
  });

  it("reports an error when a change handler mutates a textarea in place", async () => {
    const textarea = document.createElement("textarea");
    textarea.addEventListener("change", () => {
      textarea.value = "site-normalized";
    });
    document.body.appendChild(textarea);
    const { fill, fakeWindow } = createFill();

    await fill(fillInput({ prompt: "Exact prompt" }));

    expect(textarea.value).toBe("site-normalized");
    expect(fakeWindow.location.href).toContain("prompter://error");
    expect(fakeWindow.location.href).toContain("editor_update_failed");
  });

  it("reports an error when final focus mutates a rich editor in place", async () => {
    document.body.innerHTML = '<div id="editor" contenteditable="true"></div>';
    const editor = document.getElementById("editor") as HTMLElement;
    let focusCount = 0;
    editor.addEventListener("focus", () => {
      focusCount += 1;
      if (focusCount > 1) editor.textContent = "site-normalized";
    });
    editor.addEventListener("change", () => editor.blur());
    const { fill, fakeWindow } = createFill();

    await fill(fillInput({ selectors: ["#editor"], prompt: "Exact prompt" }));

    expect(editor.textContent).toBe("site-normalized");
    expect(fakeWindow.location.href).toContain("prompter://error");
    expect(fakeWindow.location.href).toContain("editor_update_failed");
  });

  it("fails instead of mutating an editor detached by its click handler", async () => {
    const original = document.createElement("textarea");
    document.body.appendChild(original);
    original.addEventListener("click", () => {
      original.replaceWith(document.createElement("textarea"));
    });
    const { fill, fakeWindow } = createFill();

    await fill(fillInput({ prompt: "Sensitive prompt" }));

    expect(original.value).toBe("");
    expect(document.querySelector("textarea")?.value).toBe("");
    expect(fakeWindow.location.href).toContain("prompter://error");
    expect(fakeWindow.location.href).toContain("editor_update_failed");
  });

  it("stops a polling request when its page generation is cancelled", async () => {
    vi.useFakeTimers();
    const { fill, fakeWindow } = createFill();

    const pending = fill(fillInput({ selectors: ["#missing"] }));
    fakeWindow.__PROMPTER_FILL_GENERATION__ = 2;
    await vi.advanceTimersByTimeAsync(500);
    await pending;

    expect(fakeWindow.location.href).toBe("");
  });

  describe("starting a new chat first", () => {
    const NEW_CHAT: NewChatInput = {
      selectors: ["[data-testid='create-new-chat-button']"],
      labels: ["new chat"],
      freshPaths: ["/"],
    };

    /** A page that shows an earlier conversation next to the given sidebar. */
    async function placeNextTo(sidebar: string, newChat = NEW_CHAT) {
      document.body.innerHTML = `<nav>${sidebar}</nav><textarea></textarea>`;
      const { fill, fakeWindow } = createFill();
      fakeWindow.location.pathname = "/c/earlier";
      const pressed: string[] = [];
      document.querySelector("nav")?.addEventListener("click", (event) => {
        const control = (event.target as Element).closest("a, button");
        pressed.push(control?.id ?? "");
        if (control?.id === "new") fakeWindow.location.pathname = "/";
      });

      await fill(fillInput({ newChat }));

      const answer = new URL(fakeWindow.location.href);
      return {
        pressed,
        event: answer.host,
        code: answer.searchParams.get("code"),
        text: document.querySelector("textarea")?.value,
      };
    }

    it("presses the page's control and fills the new conversation", async () => {
      const result = await placeNextTo(`
        <a id="old" href="/c/other">Some other chat</a>
        <a id="new" href="/" data-testid="create-new-chat-button">New chat</a>`);

      expect(result).toMatchObject({
        pressed: ["new"],
        event: "filled",
        text: "Prompt",
      });
    });

    it("never reopens an old conversation that is only called New chat", async () => {
      const result = await placeNextTo(
        `<a id="old" href="/c/other" data-discover="true">New chat</a>`,
      );

      expect(result).toMatchObject({
        pressed: [],
        event: "error",
        code: "new_chat_unavailable",
        text: "",
      });
    });

    it("reads a name without the icon's title and the keyboard hint", async () => {
      const control = `
        <button id="new" data-testid="create-new-chat-button">
          <svg><title>Pencil</title></svg>Neuer Chat<kbd>⇧⌘O</kbd>
        </button>`;
      const pasted = parseNewChatElement(control);
      if (!pasted.ok) throw new Error(pasted.message);
      expect(pasted.matcher.label).toBe("Neuer Chat");

      const result = await placeNextTo(control, {
        ...NEW_CHAT,
        matcher: { label: pasted.matcher.label },
      });

      expect(result).toMatchObject({ pressed: ["new"], event: "filled" });
    });

    it("presses nothing when no conversation is open", async () => {
      document.body.innerHTML =
        '<button id="new">New chat</button><textarea>Old draft</textarea>';
      const pressed = vi.fn();
      document.getElementById("new")?.addEventListener("click", pressed);
      const { fill, fakeWindow } = createFill();

      await fill(fillInput({ newChat: NEW_CHAT }));

      expect(pressed).not.toHaveBeenCalled();
      expect(document.querySelector("textarea")?.value).toBe("Prompt");
      expect(fakeWindow.location.href).toContain("prompter://filled");
    });
  });
});
