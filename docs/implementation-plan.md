# Implementation plan

This plan carries out the decisions in [architecture-review.md](architecture-review.md). Someone who
has read neither the code nor the review can start here. IDs such as D3 or W1 point to the findings
in the review, where the evidence, the affected files and the severity are listed.

All twelve slices are done. The [progress table](#progress) says how each was checked. After it come the
[findings of independent reviewers](#independent-review), [what to try on a Mac](#to-try-on-a-mac) and
[what is left open](#left-open).

## Context

### What Prompter does

Prompter is a macOS app with a sidebar of instructions, a text box, and the real ChatGPT or Gemini
website in a pane beside them. The user picks an instruction and enters text. Prompter puts the
instruction and the text together and writes them into the website's own input box. It never presses
Send.

Quick Capture is the second half. A global shortcut (⇧ ⌘ P unless changed) takes the text selected in
any app and brings it into Prompter's text box.

### Stack

| Part | Version | Note |
|---|---|---|
| Tauri | 2.11.6 with `unstable` | **Do not upgrade.** Several webviews in one window is an unstable API. |
| wry, tao | 0.55.1, 0.35.3 | They come with Tauri. Check their behaviour in the installed source. |
| Rust | 1.88.0, edition 2021 | Pinned in `rust-toolchain.toml`. |
| objc2 crates | 0.6 and 0.3 | Typed AppKit and WebKit bindings. |
| React, Zustand, Zod | 19.2, 5.0, 4.6 | The React Compiler handles memoisation. |
| TypeScript, Vite, Vitest | 6.0.3, 7.3, 4.1 | |

### How it works today

- One permanent window named `main` holds the interface, which is itself a webview. Each provider is a
  second webview placed on top of it, in the same window. It is a native view, so it covers any HTML
  below it. Dialogs can only be seen when the pane is hidden.
- The frontend tells Rust how far the pane's place is from each edge of its page. Rust keeps these distances
  and works out the place from the window.
- Provider pages have no access to native commands. The script that fills in the prompt answers by
  navigating to a `prompter://` address, which Rust intercepts and checks.
- Closing the window hides the app. If it is in full screen, it leaves that first. The global shortcut keeps
  working.

### Placing a prompt

```mermaid
sequenceDiagram
    participant UI as placement.ts
    participant Rust as provider/commands.rs
    participant Panes as provider/panes.rs
    participant Page as Provider page
    UI->>Rust: place_prompt(request ID, text, instruction)
    Rust->>Rust: compose, check the host, build the script
    Rust->>Panes: register the request (refused while loading)
    Rust->>Page: focus, run the script
    Rust-->>UI: accepted
    Page->>Page: check the host again, fill the editor
    Page->>Rust: prompter://filled with the request ID
    Rust->>Panes: is this the request in progress?
    Rust-->>UI: event prompt-filled
```

### Native interface

Twenty commands, listed in `src-tauri/src/command_manifest.rs` and allowed one by one in
`capabilities/default.json`. Every reply and event carries a `version`. Errors are
`{version, code, message}`, and the frontend decides by `code`, never by text. `contracts/ipc.json` has
an example of the arguments of each command and of each payload.

| Event | From | Meaning |
|---|---|---|
| `prompter://provider-navigation-state` | Rust | Loading, back and forward state of a pane |
| `prompter://prompt-filled`, `prompter://provider-error` | Rust, after the page answered | Result of a placement |
| `prompter://quick-capture-ready` | Rust | A capture result waits to be fetched |
| `prompter://main-window-shown` | Rust | The window was shown |
| `prompter://app-shortcut` | Rust | A menu shortcut was pressed |

### Who owns which state

| State | Owner | Stored in |
|---|---|---|
| Instructions, selection, theme, provider, new-chat settings | Frontend stores | `settings.json`, keys in `SETTINGS_KEYS` |
| Quick Capture shortcut, window frame | Rust | `settings.json`, keys the frontend cannot write |
| Pane generation, loading state, pending request | Rust, `provider/panes.rs` | Memory |
| Captured text | Rust queue until confirmed, then the text box | Memory only, never on disk |
| Launch at login | macOS launch agent | macOS |
| Provider sessions | WebKit | WebKit's own storage. Prompter never touches it. |

### What macOS demands

- AppKit and WebKit objects are used on the main thread only. Tauri's readers (`url()`, `bounds()`,
  `add_child()`) wait for the main thread, so they must never run while holding a lock that main-thread
  code takes. Actions (`show()`, `eval()`) are only queued.
- Reading other apps needs the Accessibility permission, sending ⌘C a second one. Both can be missing.
- Permissions belong to the app's signature. A build signed differently has to ask again.
- `.agents/skills/prompter-tauri-macos/SKILL.md` lists the traps. Read it before changing `src-tauri/`.

## Problems

Evidence, files and today's behaviour are in the review. This adds the cause, what should happen, and
what it costs to leave things alone. Priority 1 means the user can lose data or a main feature fails.

| ID | Root cause | Expected behaviour | If it had stayed | Priority | Risk of the change |
|---|---|---|---|---|---|
| D1 | The list of keys to wait for was not extended when the shortcut became configurable | A capture waits for every key a shortcut can use | Captures fail or trigger commands in other apps | 1 | Low |
| D2 | An empty answer was taken as "nothing selected" | Continue with the copy method | Long selections in VS Code never work | 1 | Medium: more captures use the clipboard |
| D3 | Two stores each open their own dialog | One dialog at a time | Drafts are lost | 1 | Low |
| D4 | The decoder skips what it does not know and tells nobody | The original is kept, and the user is told | Instructions are lost, for example after going back to an older version | 1 | Medium: persistence |
| W3 | A file that cannot be parsed counts as an error or as absent, depending on the backup | It is kept under another name, and the app goes on | Nothing can be saved, or the damaged file is overwritten | 1 | Medium: persistence |
| W1 | Navigation state was added beside the older lifecycle state | One owner | Every change must keep two copies equal | 2 | Medium: central to placing prompts |
| W2 | The commands were written without `async` | Saving never blocks the window | Stutter with every selection | 2 | Medium: order of saves |
| D5 | A CSS class was added on top of system-driven colours | One source decides the appearance | Unreadable text for part of the users | 2 | Medium: every colour is touched |
| D6 | Cancelling only looks at the request that was sent | Cancelling works at every step | The pane covers a dialog, or a message stays forever | 2 | Medium |
| D7 | The code expects a clicked button to have focus | Recording ends when the user goes elsewhere | Typing is swallowed | 2 | Low |
| D8 | The message only checks one of two permissions | It names what is missing | The user is told a broken feature works | 2 | Low |
| D9 | Closing never looked at unsaved text | Ask once before losing edits or deleting | Lost edits | 2 | Low |
| D10 | The text was written before the shortcut could change | The menu shows the current shortcut | Wrong information | 2 | Low |
| D11 | The rule came later than the code | One rule everywhere | One crashed thread disables placement or saving | 2 | Low |
| W5 | The direction of dependencies was never written down | Lint refuses a wrong import | Features cannot be changed alone | 2 | Low: files move |
| W6 | Both sides describe the contract by hand | A one-sided change fails a test | The app rejects valid answers at run time | 2 | Low |
| W8 | Exceptions were added in case they were needed | Only what the app uses | A larger attack surface | 2 | Medium: only a signed build shows a mistake |
| R1 | No limit was set | Three seconds per call, then the capture ends | A frozen app delays capturing and quitting | 2 | Low |
| R2 | The panic hook logs whatever it is given | Only fixed texts reach the log | Private text could be logged | 2 | Low |
| R3 | CI only builds the app | CI also starts it | A build that cannot start is found by a user | 2 | Low |
| W4 | The check comes after the action | Refuse first, then act | The pane takes the focus although nothing is placed | 3 | Low |
| W7, W9 | Early code, older than the typed bindings and the comment rule | Typed calls, every `unsafe` explained | Mistakes the compiler could catch | 3 | Low |
| D12, D13 | Left behind by earlier changes | Gone, or true | Readers are misled | 3 | None |
| D14 | Never measured or tested | At least 4.5:1 contrast, labels that are read out | Harder to read and use | 3 | Low |

## Target architecture

```mermaid
flowchart TB
    subgraph Frontend
        app["app: composition, start-up, sidebar, shortcuts"]
        settings["features/settings"]
        providers["features/providers"]
        base["features/instructions, quickCapture, lifecycle"]
        shared["shared: UI parts, notices, dialog, native settings access"]
        app --> settings --> providers --> base --> shared
    end
    subgraph Rust
        lib["lib.rs: wiring only"]
        provider["provider: panes, placement, navigation, bridge"]
        capture["quick_capture"]
        lifecycle["app_lifecycle: window, tray, quit, appearance"]
        store["settings: keys and sessions, file"]
        platform["platform: AppKit and WebKit"]
        lib --> provider & capture & lifecycle & store
        provider & lifecycle --> platform
        capture & lifecycle --> store
    end
    Frontend <-->|"20 allowed commands, 6 events"| Rust
```

An arrow means "may use". Each frontend layer may also use every layer below it.

**Frontend.** `app` puts features together and starts the app. A feature owns its store, its access to
native commands, its schemas and its components. `shared` knows no feature. ESLint enforces this.

**Rust.** `lib.rs` only connects. Each module owns its commands, its state and its error type. Decisions
live in plain functions or behind a trait, so tests need no Mac. `platform` holds the AppKit and WebKit
calls, apart from those of Quick Capture, which stay in `quick_capture/macos.rs`.

**State.** Every fact has one owner. In Rust that is a small `Mutex` per module, never held across an
`await` or a call that waits for the main thread. A poisoned lock is recovered, as `AGENTS.md` requires.

**Errors.** Rust returns a typed error with a code. The frontend turns it into one message in the status
bar. What went wrong with the settings at the start is shown above it until the user closes it. Nothing
fails silently: what the user cannot act on goes to the log.

**Settings.** Loading and saving happen on a worker thread:

```mermaid
flowchart LR
    read["Read settings.json"] -->|valid| use["Use it"]
    read -->|missing| backup["Read settings.json.bak"]
    read -->|damaged| aside["Rename to settings.damaged-N.json"] --> backup
    read -->|cannot be opened| stop["Error. Nothing is written"]
    backup -->|valid| use
    backup -->|missing| defaults["Start with defaults"]
    backup -->|damaged| aside2["Rename as well"] --> defaults
    backup -->|cannot be opened| stop
```

**Security.** Unchanged in principle and stricter in detail: only the interface may call native
commands, provider pages may not, every value from the page or the frontend is checked again in Rust,
and the app holds no entitlement.

**Lifetime of a pane.** If a start shows the window, the pane of the saved provider is created at once, and
waits out of sight until the interface has a place for it. Every other pane is created when it is first
needed. Panes are hidden when another provider or a dialog is in front, and kept until the app quits.
Closing one keeps its order: retire the generation, remove the observer, close.

## How to check a slice

Run `nvm use` first.

- **Frontend:** `npm test`, `npm run lint`, `npm run build`
- **Rust, on Linux:** `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` and the macOS clippy
  command from `AGENTS.md`
- **Rust, on a Mac:** `npm run check`
- **CI:** a push to `main` runs all of it on macOS, builds the app, starts it and captures text with it

Tests run on Linux do not replace the macOS run. A slice counts as done when the local checks pass, and
as verified when CI has passed on macOS.

To undo a slice, revert its commit. Slices 3 and 9 also touch stored data. Their notes say why going back
is safe.

## Slices

### 1. Remove what is dead or untrue

1. **Objective:** the repository contains only what is used and says only what is true.
2. **Solves:** D12, D13.
3. **Read first:** `src-tauri/src/lib.rs` (permission test), `README.md`.
4. **New files:** none.
5. **Change or remove:** remove `src-tauri/permissions/autogenerated/probe_dom_metrics.toml` and the five
   `src/features/*/index.ts`. Change `src/shared/schemas.ts`, `src/shared/settingsGateway.ts`,
   `provider/commands.rs`, `README.md`.
6. **Do:** delete the six unused schemas. Replace the four `event=trace` lines with one
   `event=provider_pane_created`. Correct the README and the comment on unknown keys.
7. **Needs:** nothing.
8. **Contracts:** none change.
9. **macOS:** nothing.
10. **Tests:** a new Rust test compares the files in `permissions/autogenerated` with the command list.
11. **Check with:** Frontend, Rust.
12. **Done when:** no unused export or permission is left, and the new test fails if one is added.
13. **Risk and recovery:** none.

### 2. One registry for the provider panes

1. **Objective:** one object answers which page a pane shows, whether it is loading, and which prompt is
   waiting.
2. **Solves:** W1, W4, part of D11.
3. **Read first:** `provider/commands.rs`, `provider/navigation.rs`, `provider/bridge.rs`.
4. **New files:** `provider/panes.rs`.
5. **Change or remove:** `ProviderLifecycle` and `ProviderNavigationCoordinator` go. Change
   `provider/{commands,navigation,bridge,mod}.rs`, `lib.rs`, and the size limit on counters in the
   frontend's navigation schema.
6. **Do:** `ProviderPanes` holds the asynchronous lock for pane operations and one `Mutex`. Each entry has
   a generation, a revision, and an optional part for an open pane, with the navigation snapshot and the
   pending request. Closing a pane drops that part. `place_prompt` registers the request before it shows
   or focuses the pane, and withdraws it if any later step fails.
7. **Needs:** slice 1, because both change `commands.rs`.
8. **Contracts:** the payload keeps its shape. Generation and revision can exceed 32 bits.
9. **macOS:** the order for closing a pane stays. No lock is held while calling Tauri.
10. **Tests:** move the existing tests for both objects. Add: a closed pane reports nothing as loading
    or pending and accepts no request, and a panic while the lock is held does not disable the registry.
11. **Check with:** Frontend, Rust, CI.
12. **Done when:** a pane's state is stored in one place, and all earlier behaviour is still tested.
13. **Risk and recovery:** placing prompts depends on it. The tests of the old objects are the safety net.

### 3. Settings that cannot be lost

1. **Objective:** saving never blocks the window, and Prompter never overwrites what it could not read.
2. **Solves:** W2, W3, D4, part of D11.
3. **Read first:** `settings.rs`, `app_lifecycle/window_geometry.rs`, `src/shared/settingsGateway.ts`,
   `src/shared/bootstrap.ts`, `src/features/instructions/{storage,store}.ts`.
4. **New files:** `src-tauri/src/settings/mod.rs` (keys, sessions, commands) and
   `src-tauri/src/settings/file.rs` (reading, recovering, replacing), from `settings.rs`.
5. **Change or remove:** `lib.rs`, the callers of the string helpers, the four frontend files above,
   `README.md`, `PRIVACY.md`.
6. **Do:** make both commands asynchronous and do the work in `spawn_blocking`. Follow the diagram above
   for reading. Remember a recovery until the frontend loads, and show it as a message that names the
   file. On quit, take the settings lock once, so the saves in the queue finish. In the frontend,
   `decodeStoredInstructions` reports whether it understood everything. If not, the original goes into
   `unreadablePresets` with the next save of the library.
7. **Needs:** nothing.
8. **Contracts:** `load_settings` moves to version 2 and gains `recovery`, which is `null` or
   `{keptAs: string[], restoredFrom: "backup" | "defaults"}`. New frontend key `unreadablePresets`.
9. **macOS:** `sync_all` is a full flush and can take long on a slow disk. Quitting waits for it.
   The writer never needs the main thread, so the two cannot block each other.
10. **Tests:** one per row of the recovery table, including that no byte of a damaged file is lost, that a
    file that cannot be opened stays as it is, and that names never collide. A realistic document from
    the current version loads unchanged. In the frontend: an unknown version, a broken entry and a
    duplicate each keep the original.
11. **Check with:** Frontend, Rust, CI.
12. **Done when:** no path replaces a file or a list of instructions that was not understood.
13. **Risk and recovery:** see [Data safety](#data-safety).

### 4. Quick Capture that works with every shortcut and editor

1. **Objective:** captures work with any allowed shortcut and with long selections, and cannot hang.
2. **Solves:** D1, D2, D10, R1, part of D11.
3. **Read first:** `quick_capture/{mod,service,macos,shortcut}.rs`, `app_lifecycle/tray.rs`.
4. **New files:** none.
5. **Change or remove:** the files above, `SECURITY.md`, the project skill.
6. **Do:** wait for ⌘, ⇧, ⌥ and ⌃. Treat an empty selected text like a missing one. Set the time limit for
   Accessibility on the system-wide element, which applies it to the whole process, where every capture
   starts. Keep the tray's menu item and update its text after every registration change.
7. **Needs:** nothing.
8. **Contracts:** none change.
9. **macOS:** menu items may only change on the main thread. Tauri's `set_text` takes care of it, but waits,
   so no lock may be held.
10. **Tests:** an empty answer continues with the copy, spaces do not. Each of the four keys counts as held,
    caps lock does not. The tray text for a working and a refused shortcut.
11. **Check with:** Rust, CI.
12. **Done when:** the tests pass, and the list for the owner names what to try by hand.
13. **Risk and recovery:** more captures use the clipboard. The guarded order of steps is unchanged.

### 5. Typed native calls and least privilege

1. **Objective:** the compiler checks native calls, and the app asks for nothing it does not use.
2. **Solves:** W7, W8, W9, R2.
3. **Read first:** `platform/*.rs`, `quick_capture/macos.rs`, `lib.rs`, `tauri.conf.json`,
   `entitlements.mac.plist`.
4. **New files:** `quick_capture/accessibility.rs`, `panic_log.rs`, `src/shared/zod.ts`.
5. **Change or remove:** remove `entitlements.mac.plist`. Change the files above, `Cargo.toml`,
   `SECURITY.md`.
6. **Do:** one typed function prepares a pane (corners and resizing). The four observed keys become a list.
   Explain every `unsafe` block, and turn on the Clippy lint that requires it. Log a panic's message only
   if it is a fixed text. Allow only Prompter's own styles and add `form-action 'none'`. Set Zod to work
   without generated code. Test the clipboard round trip, which so far was always skipped.
7. **Needs:** nothing.
8. **Contracts:** none change.
9. **macOS:** the pane is only prepared on the main thread. Without the JIT entitlement, WebKit still
   compiles page scripts, because it does so in its own process.
10. **Tests:** which panic messages may be logged. The built interface runs in Chromium under the new
    policy without a violation.
11. **Check with:** Frontend, Rust, CI. Slice 6 is the real proof.
12. **Done when:** no `msg_send!` remains where a typed call exists, and no entitlement is left.
13. **Risk and recovery:** a missing entitlement only shows in a signed build. Push it together with
    slice 6. To go back, restore the file and its line in `tauri.conf.json`.

### 6. CI starts the packaged app

1. **Objective:** a build that cannot start never reaches `main` unnoticed.
2. **Solves:** R3.
3. **Read first:** `.github/workflows/ci.yml`, `RELEASING.md`.
4. **New files:** `scripts/check-app.sh`.
5. **Change or remove:** `ci.yml`, `settings/mod.rs` (one log line), `RELEASING.md`.
6. **Do:** sign ad hoc in CI, confirm that the hardened runtime is on, start the app with saved settings,
   and wait until its log shows that it used them and created a provider pane. Fail on a panic or after a
   time limit, and print the log. Added after the review: with `--hands-on`, the script goes on and
   captures text from other apps, as a person would.
7. **Needs:** slices 1 (pane log line) and 5.
8. **Contracts:** the script depends on some log lines. A comment at each says so.
9. **macOS:** CI machines have a logged-in desktop, as `tests/system_quit.rs` already relies on.
10. **Tests:** the step itself.
11. **Check with:** CI.
12. **Done when:** the step passes on `main`.
13. **Risk and recovery:** a slow machine could make it unreliable. The time limit is generous, and the check
    does not wait for the provider's website.

### 7. Frontend layers, one dialog, one contract file

1. **Objective:** modules depend in one direction, only one dialog can be open, and both sides of the
   native interface are tested against the same examples.
2. **Solves:** D3, D8, W5, W6.
3. **Read first:** `src/App.tsx`, `src/shared/*`, all stores, `InstructionSidebar.tsx`.
4. **New files:** `src/app/`, `src/shared/dialog.ts`, `contracts/ipc.json` with `src/app/contract.test.ts`
   on one side and the helper `src-tauri/src/contract.rs` on the other.
5. **Change or remove:** move `App.tsx`, `bootstrap.ts`, `useAppShortcuts.ts` and the sidebar to
   `src/app/`. Remove `src/shared/schemas.ts` and `src/shared/contracts.ts`. Change `eslint.config.js`.
6. **Do:** the dialog store holds nothing, the settings, or the editor with the ID of an instruction. A
   failed capture opens Settings only if nothing is open. The sidebar's message covers both permissions.
   Replace the hand-written parsers by Zod schemas in the `model.ts` of each feature.
7. **Needs:** slices 2, 3 and 4, so the contracts are final.
8. **Contracts:** none change shape. From here on, `contracts/ipc.json` describes them.
9. **macOS:** the pane is hidden whenever a dialog is open, now by asking one store.
10. **Tests:** the case that lost a draft. Every state of the sidebar's message. Rust produces, and the
    frontend accepts, each example. The lists of commands, keys and error codes are equal.
11. **Check with:** Frontend, Rust, CI.
12. **Done when:** ESLint rejects an import against the direction, and a changed field fails a test.
13. **Risk and recovery:** many files move without changing. Moves and changes go into separate commits.

### 8. Interaction faults

1. **Objective:** what the user does has the effect they expect, and nothing is lost by accident.
2. **Solves:** D6, D7, D9, part of D14.
3. **Read first:** `placement.ts`, `ShortcutRecorder.tsx`, `ModalBackdrop.tsx`,
   `InstructionEditorDialog.tsx`, `StatusBar.tsx`, `newChat.ts`.
4. **New files:** `src/shared/useFocusReturn.ts`.
5. **Change or remove:** the files above and their styles.
6. **Do:** cancelling a placement ends it at every step and clears its message. The recorder takes the focus
   when it starts. Escape is ignored during text composition. Closing the editor with unsaved changes asks
   once, in place. Confirming a deletion needs a second, separate click. Correct the status label and the
   check for `svg`.
7. **Needs:** slice 7.
8. **Contracts:** none change.
9. **macOS:** WebKit does not focus a clicked button. Every flow that relies on focus must set it.
10. **Tests:** one for each fault, written so that it fails on the old code.
11. **Check with:** Frontend, and by hand in Chromium.
12. **Done when:** each fault has a test.
13. **Risk and recovery:** placement is the main feature. Its existing tests must pass unchanged.

### 9. One source for the appearance

1. **Objective:** Prompter looks right in every combination of the macOS setting and its own.
2. **Solves:** D5, the contrast part of D14.
3. **Read first:** `src/styles/*.css`, the feature styles, `settings/store.ts`, `SettingsDialog.tsx`,
   `app_lifecycle/mod.rs`.
4. **New files:** `app_lifecycle/appearance.rs`, `src-tauri/tests/appearance.rs`.
5. **Change or remove:** remove `src/styles/theme.css`. Change the styles, the settings store and dialog,
   `capabilities/default.json`, `README.md`, `PRIVACY.md`.
6. **Do:** System, Light and Dark. Rust applies the stored choice before the window is shown, the frontend
   applies a new one through Tauri's `set_app_theme`. Colours that differ between light and dark become
   variables, defined once for each, chosen by `prefers-color-scheme`.
7. **Needs:** slices 3 and 7.
8. **Contracts:** the stored `theme` may also be `system`. New permission `core:app:allow-set-app-theme`,
   the only one this plan adds.
9. **macOS:** provider pages follow Prompter's choice if they are set to follow the system.
10. **Tests:** which stored values mean what. A real app on macOS: after each choice, a page sees the right
    `prefers-color-scheme`. Computed colours of every element before and after, in both appearances. Contrast
    of all text.
11. **Check with:** Frontend, Rust, CI.
12. **Done when:** light and dark look as before where they were right, mixed combinations are gone, and no
    text is below 4.5:1.
13. **Risk and recovery:** an older version ignores `system` and follows macOS, so going back is safe.

### 10. TypeScript 6 and stricter checks

1. **Objective:** the compiler and linter find mistakes that today only show at run time.
2. **Solves:** the toolchain policy (decision 11).
3. **Read first:** `tsconfig*.json`, `eslint.config.js`, `package.json`.
4. **New files:** `tsconfig.app.json`, `tsconfig.test.json`.
5. **Change or remove:** the files above, `package-lock.json`, `vite.config.ts`, and the places the
   stricter options point at. Remove `src/vite-env.d.ts`.
6. **Do:** TypeScript 6.0.3 with one configuration each for the app, the tests and the build tools, so the
   app cannot use what only Node has. `noUncheckedIndexedAccess`, `noImplicitOverride`,
   `verbatimModuleSyntax`, and type-aware ESLint rules. The app may only use functions that the oldest
   supported macOS has.
7. **Needs:** slice 8, so the code is final.
8. **Contracts:** none change. macOS 11 becomes the oldest supported version (decision 12).
9. **macOS:** nothing else.
10. **Tests:** the existing ones, and one planted mistake for each new check.
11. **Check with:** `npm ci`, Frontend, and a comparison of the built files.
12. **Done when:** all checks pass. One rule is off, and only in tests: `unbound-method` objects to
    `expect(gateway.show)`, and its authors advise to turn it off there.
13. **Risk and recovery:** build tools only. Restoring `package.json` and the lock file undoes it.

### 11. Smaller and quicker

1. **Objective:** Prompter takes no more disk space and time than its features need, and CI reports what it
   takes.
2. **Solves:** no finding. The owner asked for it, see decision 13.
3. **Read first:** `src-tauri/Cargo.toml`, `src/features/instructions/instructions.css`,
   `scripts/check-app.sh`.
4. **New files:** `scripts/measure-app.sh`, `src/features/providers/PromptDock.test.tsx`.
5. **Change or remove:** `src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}`, the frontend's Zod schemas,
   `instructions.css`, `Icon.tsx`, the provider symbols, `eslint.config.js`, `ci.yml`, `RELEASING.md`.
6. **Do:** measure the app on a Mac first, and record one start to see what takes the time. Change only what
   the recording points at. Compare each change with the version before it, in turns on the same Mac, and
   take out what shows no gain.
7. **Needs:** slice 10.
8. **Contracts:** none change.
9. **macOS:** nothing that a user would notice, except a faster start.
10. **Tests:** the existing ones, and one for the names of the provider buttons. The old and the new schemas
    agree on 500,000 generated messages. Pictures of the interface before and after.
11. **Check with:** Frontend, Rust, CI.
12. **Done when:** everything works as before, and each change shows its gain on a Mac.
13. **Risk and recovery:** build settings, styles and drawings. Nothing that is stored changes.

### 12. A page that opens sooner, and every time

1. **Objective:** after a start, the saved provider can be used as early as possible. After a quiet start at
   login it opens with the window, on any screen.
2. **Solves:** the owner asked for speed, see decision 14. The measurements and the reviews brought three
   faults to light, see decisions 15 to 17.
3. **Read first:** `src-tauri/src/provider/{commands,geometry,placement}.rs`,
   `src/features/providers/useEmbeddedProvider.ts`, `src-tauri/src/lib.rs`.
4. **New files:** `src-tauri/src/provider/{preload,webview}.rs`,
   `src-tauri/src/platform/{hidden_app,main_window}.rs`, `src-tauri/tests/hidden_app.rs`.
5. **Change or remove:** `provider/{commands,config,error,geometry,mod,navigation,panes,placement}.rs`,
   `platform/{macos,mod}.rs`, `lib.rs`, `settings/mod.rs`, `app_lifecycle/mod.rs`,
   `src-tauri/Cargo.{toml,lock}`, `src/app/bootstrap.ts`, `useEmbeddedProvider.ts`,
   `providers/{gateway,model,store}.ts`, `lifecycle/{gateway,model,store,useAppLifecycle}.ts`,
   `contracts/ipc.json`, `scripts/{check-app,measure-app}.sh`, `.github/workflows/ci.yml`, `README.md`,
   `RELEASING.md`, the project skill.
6. **Do:** measure where the time of a start goes, what a key press costs, and what Prompter does while
   nobody uses it. Try each idea on its own against the version before it, in turns on the same Mac, and
   take out what shows no gain. Move the creation of a pane out of the command, so that the start can use it
   too. Let the interface report distances instead of a place, through one command. Keep the window off the
   screen while macOS hides the app.
7. **Needs:** slices 2 and 11.
8. **Contracts:** `contracts/ipc.json` gets the default provider, which both sides now need. The layout is
   four distances instead of a place, and `show_provider_webview` no longer carries one. The lifecycle
   messages move to version 2: they say whether the window has been shown, and no longer that it was closed.
9. **macOS:** the page is there sooner. After a quiet start at login, it still loads only when the window is
   opened.
10. **Tests:** where a waiting pane is, which provider is the saved one, and that a pane keeps its distances
    in a window of another size. That the interface leaves the pane alone until the window has been shown,
    never leaves out a layout, has at most one request for the pane on its way, and gives the newest state
    the last word. On a Mac, that WebKit does not treat a page beside the window as hidden, and that a page
    rests while macOS hides the app and goes on where the user was. The start-up check tries a quiet start as
    well, and tells which side opened the page. It also checks that the page follows a new layout, makes way
    for a dialog and for the other provider, and comes back with the window.
11. **Check with:** Frontend, Rust, CI.
12. **Done when:** Prompter can be used earlier on every kind of Mac that was tried: the interface is there
    and the page takes text. After a quiet start the page opens every time, also if the window does not fit
    the screen. And it is there however the user comes back to a closed window, which costs next to nothing
    until then.
13. **Risk and recovery:** nothing that is stored changes. Without the call in `lib.rs`, the page loads as
    it did before.

## Data safety

**What is stored.** `~/Library/Application Support/app.prompter.desktop/settings.json` and its backup
`settings.json.bak`: one JSON object, at most 16 MiB, readable by the user only. WebKit keeps provider
sessions in its own folders. macOS keeps the launch agent and the permissions.

**Format and compatibility.** Unknown keys are preserved. Instructions exist in three shapes: a plain list,
version 1 and version 2. All three stay readable. The other keys keep their meaning. The version before this
work can read files written after it: it ignores `unreadablePresets` and `unreadableNewChatOverrides`,
preserves them, and treats the theme `system` as "not chosen".

**Is a migration needed?** No. Nothing that is stored changes its shape, so there is no migration code.

**Protection.** Writes go to a temporary file, are flushed, and replace the old file in one step, after the
old one was copied to the backup. That stays as it is. New is that content Prompter does not understand is
moved or kept, never replaced. If moving fails, saving fails too, and the user is told.

**Failure in the middle.** A power cut leaves either the old or the new file, and the backup. A crash between
moving a damaged file and the next save leaves no main file, which the next start handles by using the
backup.

**Going back.** `settings.damaged-N.json` and the two lists of unreadable data are ordinary JSON that can be
put back by hand. `README.md` says how.

## Testing

| Boundary | How |
|---|---|
| Decisions in Rust | Unit tests of plain functions, with fakes for the clipboard and the window |
| Files | Real files in a temporary folder, including damaged and unreadable ones |
| Native interface | The same examples on both sides, `contracts/ipc.json` |
| Permissions | Command list, capability and generated files must agree |
| Stores and components | Vitest with Testing Library, native calls mocked at `invoke` |
| Fill script | Runs the real script against a page in jsdom |
| AppKit and WebKit | Real apps on macOS CI: quitting, hiding, full screen, appearance, keyboard focus, new windows, start-up of the packaged app |
| Quick Capture | The packaged app captures from TextEdit, the Finder and itself on macOS CI |
| Size, start and memory | The packaged app is measured on macOS CI. Only the size has a limit, because the rest depends on the machine |
| Provider websites | By hand. They change without notice, and automated logins are not acceptable |

A test exists for behaviour that would hurt the user if it broke. There is no target for the number of
tests or for coverage.

## Handover

**Must not change:** the Tauri version and its `unstable` feature, the bundle identifier, the origin checks
in Rust and in the page, the order of steps in a capture and in closing a pane, and that Prompter never
presses Send.

**To continue:** read the entry of the slice that covers the code in question and the findings it solves, and
run the checks before changing anything.

## Progress

| Slice | State | Evidence |
|---|---|---|
| 1 | Done | New test `generated_permissions_match_the_native_manifest` fails with the old leftover file and passes without it. |
| 2 | Done | 106 Rust tests on Linux, among them nine for the registry. Clippy for macOS. |
| 3 | Done | 114 Rust tests on Linux, 191 frontend tests. The recovery table and a file from the version before are tested with real files. |
| 4 | Done | 117 Rust tests on Linux. macOS CI passed for slices 1 to 4: 123 Rust tests, a real quit, the universal app and the DMG. |
| 5 | Done | 118 Rust tests on Linux, 192 frontend tests. In Chromium, the built interface runs under the new policy without a violation, and a stricter policy as a control fails. The two clipboard tests passed on macOS in CI: every kind of content comes back, and a newer copy is not overwritten. |
| 6 | Done | The script tells apart an app that works, ends, panics, crashes late, stays silent or is not hardened (tried with a stand-in). In CI, on a Mac, the packaged and signed app started, loaded its settings and opened a provider pane. |
| 7 | Done | macOS CI passed for slices 5 to 7 (140 Rust tests, none skipped). 132 Rust tests on Linux, 251 frontend tests. The draft that was lost before survives a failed capture in Chromium. ESLint judges 36 trial imports correctly. Of 13 changes made on one side only, each failed a test or did not compile. The old parsers and the new schemas agree on 3,236 altered messages, except that unknown fields and fractions of a millisecond are now refused. |
| 8 | Done | macOS CI passed, including the start of the packaged app. 278 frontend tests. 15 of the new ones fail on the old code, at least one for each fault, and the placement tests that existed pass unchanged. In Chromium, a real double click on Delete deletes nothing, and the question takes the place of the buttons without moving the dialog. |
| 9 | Done | macOS CI passed (141 Rust tests). A real application there passed its appearance on to a visible page and to one that was hidden meanwhile, and on Linux the same test fails without the call. In all 17 states of the interface, the colours of every element were compared with the version before, in light and in dark. Measured against the pixels behind it, no text is below 4.5:1, except in disabled controls and in the ChatGPT and Gemini symbols. |
| 10 | Done | 292 frontend tests. Eight planted mistakes, such as a forgotten promise, a function that is too new, or a misspelled test option, are each found by the compiler or ESLint, and a correct line as a control is accepted. Built without shortening, the app differs from the one before only in the functions that were changed on purpose. ESLint still judges the 36 trial imports correctly. Limiting the functions showed that the app could never open on macOS 10.15, which led to decision 12. macOS CI passed (141 Rust tests). |
| 11 | Done | 320 frontend tests. The app takes 7.1 MB instead of 20.5 MB. On GitHub's Apple-silicon Macs, the interface is on the screen 0.3 seconds after its settings instead of 1.2, whichever way WebKit draws. The old and the new schemas agree on 500,000 generated messages. Two changes that showed no gain on a Mac were taken out again: asking for the state of the window before the settings are there, and a sidebar without a layer of its own. macOS CI passed (154 Rust tests), and it now reports the size, the time to start and the memory at every push. On GitHub's Intel Macs, tried once, the app opens ChatGPT on macOS 15 and 26. The Rust tests pass on macOS 26, and Quick Capture works on macOS 15. On 26 it could not be tried, because TextEdit opened no window there. |
| 12 | Done | 340 frontend tests. ChatGPT's text box can be used after 2.2 seconds instead of 2.7 on GitHub's Apple-silicon Macs, and after 1.9 instead of 2.1 on its Intel Macs, in 416 pairs of starts. The page opened in all 305 quiet starts. The check on a Mac finds the fault of decision 16, and three planted mistakes that no test notices: a page that does not follow the layout, one that stays over a dialog, and two pages at once. With its window closed, Prompter needs about 0.5 % of one core. Before, it could be 5 % for eight minutes. A new test hides a real app, and finds five planted mistakes. Ideas that showed no gain were taken out again, such as cheaper typing. macOS CI passed (155 Rust tests). |

**After the slices.** Closing the window in full screen was left open at first, and works now (decision 18). A
new test does it with a real window: again and again, on the way into full screen, and with a change of mind on
the way out. On macOS 15.8, it finds nine planted mistakes, such as hiding the app too soon. The check of the
packaged app closes and quits it in full screen, on macOS 15.8 and 26.7. The window comes back in its old
place, and its frame stays in the settings. This check then failed now and then on macOS 26, because macOS
sometimes loses the window on its way out of full screen. Prompter now puts it back. The test that hides a
real app brings about the same state, and finds the old mistake on both versions of macOS.

When the test for full screen was run hundreds of times, it once never ended. The change itself had brought in
a fault: if the window had something to draw at the moment of ⌘W, the app could stop for good. Nobody had seen
that in the packaged app. It is corrected, and the test now has something to draw at each ⌘W.

In thousands of further closings on macOS 15, the test itself also crashed 8 times. That is a fault of AppKit,
which can change its mind about full screen while it draws the title bar. Prompter now tells it beforehand
that its window can go there. The test sends the window into full screen at a moment when AppKit would refuse
otherwise. In an app bundle, as the packaged app has one, AppKit did not change its mind.

Before the first change, at `d523ca6`: 173 frontend tests, ESLint, build, version check, `cargo fmt` and
Clippy for macOS passed on Linux. The Rust tests, `cargo audit` and the universal build passed on macOS CI.

## Independent review

After slice 10, four reviewers who had not written the code read it against `d523ca6`, each one part of it,
and ran both versions as far as Linux allows. A fifth read the changes that followed. It found nothing
serious: gaps in the tests, two sentences, and the fault that is third from last below. The last two came to
light later, when CI captured text on a Mac for the first time, and in a look at Dependabot's proposals.
*Before* means that the original version had the same fault.

| Found | Origin | What was done |
|---|---|---|
| An app that was busy for longer than the time limit counted as one without a selection. It carried out ⌘C after Prompter had given up, and the clipboard was lost. | Slice 4 | The limit is three seconds instead of one. When it runs out, the capture ends before anything is copied, and the message says why. |
| Something copied while Prompter checked the focused control could be taken for the selection. | Before | The clipboard is compared last. |
| ⌘C itself could be the shortcut, although Quick Capture presses it. A selection of nothing but U+FEFF, an invisible character, blocked every later capture. | Before | Both sides refuse ⌘C. Only Rust decides what counts as blank. |
| A provider page could open windows without a click (source 18 in the review), and with them tabs in the browser, without end. | Before | It needs a click or a key press, as in Safari. |
| After Stop, the toolbar could go on showing a loading page. | Before | Only the observer reports the state of a page. |
| A request ID chosen by the page was written to the log. | Before | Only fixed texts are. |
| If the settings file was damaged while Prompter ran, the backup replaced it, and the last change was lost. | Before | What the running app knows comes first. |
| New chat settings that could not be read disappeared without a word. | Before | They are kept, as instructions are since slice 3. |
| A capture moved the cursor out of an open dialog. | Before | It stays there. |
| After a prompt was placed, typing went on in the provider page, although the text box looked focused. When the pane was hidden, typing did nothing. | Before | Prompter's page gets the keyboard after a capture, and when the pane that has it is hidden. |
| After a crash of the interface, the provider page covered the message with the button that reloads it. | Before | The pane is hidden. |
| A message about damaged settings disappeared with the next message, often before anyone had seen it. | Slice 3 | It stays until the user closes it. |
| Nothing noticed when a command's arguments differed between the two sides, and the lint rule for the layers had three gaps. | Slice 7 | Both are closed. |
| A new report about a dependency stopped the tests in CI. The certificate script failed on macOS and reported success. | Before | The audits are a job of their own. The script works with the tools of macOS. |
| Several sentences in the documents were not true. | Both | Corrected. |
| If the settings file was damaged while Prompter ran, and Prompter then crashed before it saved again, the next start used the older backup without a word. | A review fix | The damaged file stays until a save replaces it, so the next start finds it and says so. |
| Prompter never released ⌘ after it had pressed ⌘C. macOS went on to take ⌘ for held, and the next capture ended with "keys held" if its shortcut was simulated, as some mouse buttons do. | Before | It presses and releases ⌘ and C, as `CGEvent.h` asks (source 19 in the review). |
| Only the package called `tauri` was pinned. A plain `cargo update` would have moved the packages with the code for several webviews to 2.12. | Before | The version check covers them too, and Cargo respects the project's Rust version (decision 11). |

**Slice 11.** One more reviewer read its changes against `60f0b41`. In a very low window, the sidebar could
scroll out of view, because the slice had taken away its `position: sticky`. The measuring script counted
WebKit processes of other apps, and closed the window of another app if that was in front. One fault was
there before: after a quiet start at login, the provider page stayed closed if the user opened the window
before the interface had its first answer. All of this is fixed.

**Slice 12.** Two more reviewers read its changes, which begin after `cf1f48d`. The first one found that the
start-up check would have passed without the early start, and could have opened a second Prompter with the
user's own settings, had the first one ended. One fault was there before: when the first place of the pane
was refused, nothing asked again, and the page stayed away. Asking again did not always help, so the cause
was removed (decision 15). The second one checked the finished code, the measurements and these documents,
and found three rare faults. An older layout could arrive after a newer one, and the pane kept to it. A
layout that changed while the interface asked for the pane again was not reported. And the message that the
pane could not open stayed if a dialog, a closed window or another provider came in between. Some sentences
and numbers in the documents were not exact, and are corrected.

It then looked at each new version. The second time, it found that requests for a refused page piled up
while the window was dragged, that no test noticed when the page did not move to a new layout, that the
interface did not notice when a prompt had opened the page, and that a dialog could end up behind the page
if it opened just when the page was shown. The third time, it found the same for a dialog that opens just
when a prompt is placed, that no check noticed when the native side stopped hiding a page, and that three
texts named an option of the check that was gone. After that, it found that the page stayed away when a
closed window came back with ⌘Tab. This was so before the slice, but until then, placing a prompt had
brought the page back. The cause was removed (decision 16). It also found that the check on a Mac could end
without a word, would have missed a page that comes back over a dialog later, and could have taken a closed
window for one that was back. All of this is corrected. Last, it read the change for hidden apps
(decision 17). It found no fault in it, but named uses that nobody had tried, such as a display that goes
away while the window is closed, an open question, or an app that is hidden while its window is still being
minimised. The last one showed a fault, on a Mac where minimising often does not end. There, the app stands
still for six seconds when such a window is opened from the Dock. The change had spread this to every return,
so now it leaves such a window alone. It also asked for a window that comes out of the Dock. That was fine, but
trying the same with full screen showed another fault: if the app was hidden while its window was on the way
there, the page on the screen had lost the keyboard. So now the app takes only a window that macOS has taken
off the screen. The reviewer also found closings that had been counted although the window had stayed open, and
that the check for this fault could have passed by chance.

**Quick Capture on a Mac.** On macOS 26.7.3 in CI, in two runs, the packaged app read the selected text in
TextEdit within 26 ms, copied a file name from the Finder within 96 ms, and captured from its own window
within 102 ms. In the second run, Prompter's window was closed before the capture from the Finder, and it came
back with the text. With nothing selected the capture ended after the time limit for the copy, and with an app
that hung after the three seconds. The captured texts arrived in Prompter's text box, and the keyboard went
there. The clipboard stayed as it was, also after the app that hung went on, and no key counted as held.

## To try on a Mac

Nobody has used the app by hand on a Mac since this work began. CI proves on a Mac that the packaged app
starts and captures text from other apps, and that the provider's page follows the layout, makes way for a
dialog and for the other provider, and is back after the window was closed, also in full screen. It also
proves that a real app follows the chosen appearance, passes the keyboard on, rests while it is hidden,
lets a page open windows only after a click, and quits properly. The rest needs a person:

- **Panes:** drag an edge of the window, maximise it, move it to another display. Close it with the red
  button and come back with ⌘Tab, also in full screen. Is the text cursor in ChatGPT's text box still where it
  was? Is anything left on the desktop beside the window?
- **Desktops:** close the window, go to another desktop and open it again. It should appear there. On GitHub's
  Intel Mac with macOS 26, macOS went back to the first desktop instead, also without decision 17.
- **Processor time:** click into ChatGPT's text box, then close or minimise the window, and look at Prompter
  in Activity Monitor. After a few seconds, it should need next to nothing. On GitHub's Intel Macs with
  macOS 26, macOS often did not tell the app that its window was minimised, and the page went on drawing
  its text cursor. After ten minutes the pages have been put to sleep. Open the window again and type.
- **Signing in:** both providers, also with Google. Links that open a new window still work after a click.
- **Placing a prompt:** in both providers. Switch the provider, open Settings, press Stop or close the
  window while it runs.
- **Keyboard:** place a prompt, then capture a text in another app and type. The letters belong in Prompter's
  text box. Type in ChatGPT, press ⌘2 and go on typing.
- **Quick Capture:** a browser, more than 500 characters in VS Code, rich text or an image on the clipboard,
  the permission turned off, a quit during a capture. Then another shortcut, and a look at the menu-bar item
  after the change.
- **Dialogs:** click the shortcut recorder, then somewhere else, and type. Press Escape while composing
  Japanese or Chinese text in the instruction editor.
- **Appearance:** System, Light and Dark, with the provider pages set to follow the system.
- **Launch at Login:** turn it on, log out and in again. Open the window at once, and the provider page appears.
- **macOS 15, from 15.4 on:** does macOS ask before Prompter reads the clipboard (R4)? macOS 26.7 does not.
- **macOS 11:** does the app open, and do ChatGPT and Gemini work there (R5)?
- **Certificate:** `npm run macos:cert` on a Mac that does not have the certificate yet.

## Left open

Besides R4 to R6 in the review. All of it was so before this work.

- Quick Capture sends its copy with the key where C is on a US keyboard. On layouts such as Dvorak, that is not
  ⌘C, so only apps that publish the selected text work.
- ⌘Q discards an instruction that is being edited, without asking.
- If a prompt could not be placed, the keyboard stays in the provider page.
- If the page is replaced while a prompt is being placed, Prompter waits for its time limit, up to 22 seconds,
  before it says so.
- If Prompter is killed in the middle of a save, a small temporary file stays next to the settings. No settings
  are lost.
- Nothing checks the content policy in the packaged app (decision 10).
