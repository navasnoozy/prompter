# Prompter

Prompter is a macOS-first Tauri 2 companion for rewriting selected text with a user's existing ChatGPT or Gemini account. It does not require an AI API key.

## How it works

- Instruction presets are editable and stored locally. Each preset has a required instruction before the user's text and an optional instruction after it.
- ChatGPT and Gemini run inside an embedded provider WebView.
- Buttons at the top of the sidebar control the page in the pane: Back, Forward, Reload (or Stop while loading), and New chat.
- Prompter sends exactly the before-text instruction, the user's text, and the optional after-text instruction in that order, then places the result into the provider's real input box.
- Prompter never presses Send. The user reviews and sends the prompt manually.
- Each placement can start a new provider chat first, so prompts do not pile up in one long conversation. Settings chooses how: **Automatic** clicks the provider's own New chat control and falls back to loading the new-chat address, **Button only** never loads it, **Address only** always does, and **Off** keeps the current conversation. Any route that fails still places the prompt into the open chat and says so, so a prompt is never lost.
- Placing text writes it into a third-party website; that website may autosave or process editor contents before Send. See [PRIVACY.md](PRIVACY.md).
- Responses and provider Copy buttons remain inside ChatGPT or Gemini.
- Before inserting user text, the native layer verifies the exact HTTPS provider origin immediately before dispatch, and the in-page fill routine revalidates it at every mutation checkpoint. Hiding or switching keeps the provider page loaded in the background. Every placement has its own request ID, and the native layer accepts only the answer to the placement in progress, so a stale fill cannot later report success.
- The embedded panes load pages as a browser tab does, so a link that opens in the same window can lead to any website. Links that open a new window stay in the pane only for the provider and its sign-in hosts; other web links open in the default browser. Prompts are placed only on the provider's own host. See [SECURITY.md](SECURITY.md).
- Quick Capture (`Shift + Command + P` by default, rebindable from Settings) first reads selected text directly through macOS Accessibility. For controls that do not expose selection text, it snapshots the clipboard, checks the focused control, frontmost process, and pasteboard change count, and attempts restoration only while the observed change count still matches its capture transaction. It never sends the text automatically.
- A menu-bar item keeps the background app discoverable: open the window, see the current Quick Capture shortcut, or quit from there at any time.
- Keyboard-first: `Command + Return` places the prompt, `Command + 1` / `Command + 2` switch between ChatGPT and Gemini, and a finished Quick Capture focuses the text box directly.
- Instructions, appearance, and selections persist in a settings file in Application Support instead of depending on purgeable WKWebView storage. Prompter never overwrites saved data that it cannot read; see [If saved settings are damaged](#if-saved-settings-are-damaged).

## Requirements

Prompter is macOS-only: Quick Capture, the window lifecycle, and the embedded provider panes all depend on AppKit, and the code makes no attempt to build elsewhere. It runs on macOS 11 or newer, because the interface cannot start with the WebKit of older versions. ChatGPT and Gemini may need a newer macOS than Prompter does.

To build it, you need:

- macOS with Xcode Command Line Tools
- Node.js 22.23.1 with npm 10.9.8 (pinned by `.nvmrc` and `packageManager`)
- Rust 1.88.0 (pinned by `rust-toolchain.toml`)

Tauri is pinned to a tested minor release because the embedded multi-webview API requires its `unstable` feature, which has no stability guarantee across releases. `npm run check:versions` fails if one of the packages behind that API leaves this release. Re-verify both providers manually after bumping it.

Quick Capture requires Prompter to be allowed under **System Settings → Privacy & Security → Accessibility**. Prompter uses that permission to read selected text exposed by the focused control and, when needed, press Copy for the user. Permission is requested from Settings, never silently at startup.

Closing the main window keeps Prompter running so the shortcut remains available. A window in full screen leaves it first. `Command + H` does nothing in full screen, as in other Mac apps. Use `Command + Q` to quit completely.

The Quick Capture shortcut is recorded in Settings and stored by the native layer, so it is registered at startup without waiting for the webview. Every accelerator — recorded or read back from disk — is re-parsed and must include `Command`, `Option`, or `Control`; Shift alone would intercept ordinary typing system-wide. `Command + C` is refused as well, because Quick Capture presses it itself. If macOS does not accept a combination, the previous shortcut is restored, so a failed change never leaves Prompter without a working one. macOS does not tell whether another application uses the same combination: both then react to it.

Providers reshape their sidebars without notice, so the New chat target is user-correctable from **Settings → New chat → Advanced** without waiting for a release. The address field accepts any HTTPS URL on that provider's own host — a different host, port, scheme, or embedded credentials are refused in both the frontend and the native layer. The button field takes a DevTools **Copy element** paste: it is parsed into an inert document, never injected as markup, and reduced to a few durable signals (test id, accessible name, path, and whitelisted `data-`/`aria-` attributes). Styling, live state, framework bookkeeping, build-generated ids, and single-conversation permalinks are all discarded, because recording them would either break on the next deploy or teach Prompter to reopen an old thread. In the page, candidates are scored across those signals and clicked only above a threshold that a lone generic attribute cannot reach.

**Launch at Login** is optional and disabled by default. When enabled from Prompter Settings, the app starts with its main window hidden, registers Quick Capture, and waits for the user. Provider WebViews are loaded only after the window is shown. For a stable login-item path, move `Prompter.app` to Applications before enabling it.

**To save energy**, turn on **Prefer non-blinking cursor** in **System Settings → Accessibility**, under **Motion** on macOS 26 and under **Display** on macOS 15. **Settings → Appearance** in Prompter has a button that opens this page. Then start Prompter again. While Prompter is open and nobody types, the blinking text cursor is all that takes noticeable processor time. This is a setting of macOS for all apps, so Prompter does not change it.

## Run locally

```bash
nvm use
npm ci
npm run tauri dev
```

If you use another Node version manager, install the exact version in `.nvmrc` before running `npm ci`.

## Build a local app bundle

```bash
npm run macos:cert   # once per machine
npm run macos:build  # arguments are forwarded to `tauri build`
```

An ad-hoc signed bundle carries a designated requirement of `cdhash H"…"`, which is the compiled binary's own hash. Every rebuild therefore looks like a different application to macOS, which silently drops the Accessibility and keystroke grants Quick Capture depends on while System Settings still shows Prompter as enabled.

`npm run macos:cert` creates a self-signed local identity named `Prompter Dev` and trusts it for code signing, which changes the requirement to `identifier "app.prompter.desktop" and certificate root H"…"`. Both terms survive a rebuild, so the grants persist. Grant Accessibility once to the first signed build; later rebuilds keep it.

The identity is local only — no other Mac trusts it, and nothing about it is committed. It is passed through `APPLE_SIGNING_IDENTITY`, so CI and releases are unaffected and continue to use the Developer ID identity described in `RELEASING.md`. Setting `APPLE_SIGNING_IDENTITY` yourself overrides the default.

## Architecture

The code is organized by responsibility. Frontend state lives in per-feature zustand stores; components subscribe with narrow selectors, hooks only bind native events to stores, and `App.tsx` is a composition root whose only prop is what went wrong at the start. The React Compiler handles memoization at build time.

Frontend modules depend in one direction, and ESLint enforces it. `app` may import everything. Among the features, `settings` may import all others, `providers` may import `instructions`, `lifecycle` and `quickCapture`, and those three import no other feature. `shared` imports neither `app` nor a feature.

- `src/app` puts the features together: `App.tsx` mounts the binder hooks and lays out the shell, `bootstrap.ts` fills the stores with the saved settings before the first render, and the sidebar and the menu shortcuts live here because they concern several features.
- `src/features/instructions` owns instruction models, the tolerant payload decoder, collection rules, the instruction store, and instruction UI.
- `src/features/lifecycle` owns the Zod schemas of the lifecycle messages, the lifecycle store, and the hook that keeps it up to date.
- `src/features/providers` owns provider metadata, the typed Tauri gateway with structured `{version, code, message}` errors, the provider store, the placement request machine (`placement.ts`), and WebView lifecycle.
- `src/features/quickCapture` owns the Zod schemas of the capture messages, the shortcut recorder, the capture store with durable event draining, and permission actions.
- `src/features/settings` owns the Settings dialog and the choice of appearance.
- `src/shared` contains UI primitives, the notice store (severity + auto-expiry), the one dialog that can be open (`dialog.ts`), and the fixed-path native settings gateway.
- `contracts/ipc.json` holds the names, codes, and limits that both sides use, and one example of each command's arguments and of each message. It is not part of the app: the tests of both sides compare themselves with it, so a change on one side alone fails a test. It does not say which reply belongs to which command; the frontend checks each reply with a schema when it arrives.
- `src-tauri/src/prompt.rs` owns prompt validation and composition; `place_prompt` composes and fills in a single IPC round trip.
- `src-tauri/src/app_lifecycle` owns the single permanent native window, close-to-background behavior, activation serialization, Dock/second-launch/tray handling, the saved appearance, and Launch at Login integration.
- `src-tauri/src/provider` is split by concern: `config` (providers + the hosts whose new windows stay in the pane), `geometry` (the reported distances from the window's edges and the surface measured from the window), `placement` (the only code that sets a pane's frame), `panes` (the state of each pane behind one lock: generation, loading, history, and the placement in progress), `webview` (creates and closes a pane, and sends its external links to the browser), `preload` (loads the page of the saved provider while the interface is still starting), `bridge` (`prompter://` response correlation), `commands` (webview commands), `new_chat` (matcher and new-chat-URL validation), `error` (the typed command error contract).
- `src-tauri/src/provider/navigation.rs` owns the browser-control commands and tells the frontend about changes, as versioned states ordered by generation and revision. They hold capability/loading booleans only—never provider URLs or titles.
- `src-tauri/src/platform` isolates native window, hidden-application, full-screen, application-menu, system-quit, keyboard-focus, and provider WebView behavior, including typed WKWebView navigation and KVO observation of loading/back/forward state so SPA history, failures, and stopped loads remain authoritative.
- `src-tauri/src/quick_capture` separates shortcut coordination, accelerator parsing and rendering, typed outcomes, direct Accessibility selection reads, guarded pasteboard fallback transactions, and macOS permission APIs.
- `src-tauri/src/settings` owns the settings file. `mod` has the fixed path, the key allowlist, the lock that puts reads and writes in order, and the commands, which work on a worker thread; `file` has the size limit, the recovery of damaged files, and atomic sync-and-rename writes. The frontend has no generic filesystem-store capability.

Quick Capture logs registration state, outcome codes, and timings to the standard Tauri application log directory. Selected text and clipboard contents are never logged.

The configured `main` window is created once and never reconstructed during normal operation. Red-close hides the application. If the window is in full screen, `app_lifecycle/closing.rs` lets it leave that first and hides the application when macOS says that the window is back and can be seen. Until macOS shows the application again, `platform/hidden_app.rs` keeps the window off the screen so that no page goes on blinking its text cursor. Dock reopen, Quick Capture, and a second launch all activate the same native window on the user's currently active macOS Desktop/Space. `Command + Q`, Quit in the Dock, Quit in the menu-bar item, and a logout all exit; if a clipboard capture is active, exit waits for the transaction to finish so Prompter never intentionally terminates halfway through restoration. A logout that arrives during a capture is cancelled, Prompter quits when the capture ends, and the logout has to be started again.

Prompter is light or dark like macOS, unless Settings says otherwise. The choice applies to the whole application through Tauri's `set_theme`, so the title bar, the menus, and pages that follow the system change with it. `app_lifecycle/appearance.rs` applies the saved choice before the window is shown. Styles only ask for `prefers-color-scheme`, and every color that differs between the two is a variable in `src/styles/foundation.css`.

Provider websites can change their editor DOM. Update each provider's selector list in `src-tauri/src/provider/config.rs`, then run the adapter tests and manually verify both providers. The same file holds the built-in new-chat selectors, labels, and addresses; the split of responsibility is that Rust enforces the safety boundary (shape, bounds, allowed attribute families, same-origin URLs) while `src/features/providers/newChat.ts` applies the quality filter that decides which pasted signals are durable enough to keep.

## If saved settings are damaged

Settings are in `~/Library/Application Support/app.prompter.desktop/settings.json`, next to `settings.json.bak`, the version before the last change.

- If the file is damaged when Prompter starts, Prompter renames it to `settings.damaged-1.json` or the next free number. It continues with the backup, or with the defaults if there is no usable backup. A message at the bottom of the window says so until you close it.
- If the file is damaged while Prompter runs, no settings are lost. The next save renames the file in the same way and writes all current settings again. If Prompter crashes before that, the next start finds the damaged file and continues with the backup as above.
- If only some instructions cannot be read, Prompter shows the others. The original list stays in the file, and the next change to an instruction moves it to `unreadablePresets`.
- If only some New chat settings cannot be read, Prompter uses its built-in address or button instead. The original settings stay in the file, and the next change to one of them moves them to `unreadableNewChatOverrides`.

To get something back, quit Prompter first. Then correct the JSON with a text editor and copy the instructions into `presets` and the New chat settings into `newChatOverrides`, or rename the corrected file to `settings.json`.

## Verify

```bash
npm run check
```

This single gate verifies application and toolchain version alignment, then runs the frontend tests, ESLint, the TypeScript build, and the Rust checks (`cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`). The GitHub Actions workflow in `.github/workflows/ci.yml` runs these gates for pushes to `main`, every pull request, and manual dispatches; it also builds a universal macOS app and DMG, starts that app, captures text with it and reports what it needs, and audits the dependencies, which it repeats every week.

That report, on the page of each run, holds the size of the app, the time to start, and the memory and processor time of its processes. To get one on your Mac, build the app and run `scripts/measure-app.sh` with its path. The terminal needs the Accessibility permission, because the script closes the window. Only the size has a limit, because the rest depends on the machine.
